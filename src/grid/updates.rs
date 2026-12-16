//! Incremental support repair for the larger fine lattices. The complete
//! layered search in grid.rs is the source of truth and the fallback for big cuts.
use super::*;

const INF: u8 = u8::MAX;

#[derive(Clone)]
pub(super) struct Cache {
    pub(super) cost: Vec<u8>,
    pub(super) collision: Vec<BlockBox>,
    pub(super) drawing: Vec<BlockBox>,
    base_boxes: usize,
}

/// Keep ordinary local edits sparse. When the work list has already
/// switched to a full support pass, a one-byte material mask replaces
/// millions of padded indices and a second repacking pass.
pub(super) enum Detached {
    Sparse(Vec<(usize, u8)>),
    Dense {
        material: Vec<u8>,
        count: usize,
        lo: IVec3,
        hi: IVec3,
    },
}

impl Detached {
    pub(super) fn append(&mut self, mut other: Self, grid: &Grid) {
        match (&mut *self, &mut other) {
            (Self::Sparse(to), Self::Sparse(from)) => to.append(from),
            (Self::Sparse(_), Self::Dense { .. }) => {
                std::mem::swap(self, &mut other);
                self.append(other, grid);
            }
            (
                Self::Dense {
                    material,
                    count,
                    lo,
                    hi,
                },
                Self::Sparse(from),
            ) => {
                for &(i, kind) in from.iter() {
                    debug_assert_eq!(material[i], 0);
                    material[i] = kind;
                    let p = grid.coords(i);
                    *lo = lo.min(p);
                    *hi = hi.max(p + 1);
                }
                *count += from.len();
            }
            (
                Self::Dense {
                    material,
                    count,
                    lo,
                    hi,
                },
                Self::Dense {
                    material: from,
                    count: added,
                    lo: a,
                    hi: b,
                },
            ) => {
                for (dst, &src) in material.iter_mut().zip(from.iter()) {
                    debug_assert!(*dst == 0 || src == 0);
                    *dst |= src;
                }
                *count += *added;
                *lo = lo.min(*a);
                *hi = hi.max(*b);
            }
        }
    }

    pub(super) fn y_range(&self, grid: &Grid) -> Option<(usize, usize)> {
        match self {
            Self::Sparse(cells) if cells.is_empty() => None,
            Self::Sparse(cells) => {
                let plane = (grid.dim.x * grid.dim.z) as usize;
                let (mut lo, mut hi) = (usize::MAX, 0);
                for &(i, _) in cells {
                    let y = i / plane;
                    lo = lo.min(y);
                    hi = hi.max(y);
                }
                Some((lo, hi))
            }
            Self::Dense { count: 0, .. } => None,
            Self::Dense { lo, hi, .. } => Some((lo.y as usize, (hi.y - 1).max(lo.y) as usize)),
        }
    }

    fn bounds(&self, grid: &Grid) -> (IVec3, IVec3) {
        match self {
            Self::Sparse(cells) => grid.bounds(cells.iter().map(|&(i, _)| i)),
            Self::Dense { lo, hi, .. } => (*lo, *hi),
        }
    }

    pub(super) fn pack(self, grid: &Grid) -> Vec<BlockBox> {
        match self {
            Self::Sparse(cells) => grid.fragments(&cells, panel_size(cells.len()), false),
            Self::Dense { count: 0, .. } => Vec::new(),
            Self::Dense {
                material, count, ..
            } => grid.partition(material, panel_size(count), false),
        }
    }
}

impl Grid {
    pub(crate) fn precompute(&mut self) {
        if !self.lots.is_empty() || self.cells.len() < 190_000 {
            return;
        }
        let (cost, (collision, drawing)) = rayon::join(|| self.support_field(), || self.surfaces());
        // The incremental update assumes the starting scene is stable.
        if cost
            .iter()
            .zip(&self.cells)
            .any(|(&d, &k)| d == INF && k != 0)
        {
            return;
        }
        let base_boxes = collision.len() + drawing.len();
        self.cache = Some(Box::new(Cache {
            cost,
            collision,
            drawing,
            base_boxes,
        }));
    }

    #[inline]
    pub(super) fn sides(&self, i: usize, mut visit: impl FnMut(usize)) {
        let w = self.dim.x as usize;
        let plane = w * self.dim.z as usize;
        let row = i % plane;
        let x = row % w;
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < w {
            visit(i + 1);
        }
        if row >= w {
            visit(i - w);
        }
        if row + w < plane {
            visit(i + w);
        }
    }

    #[inline]
    fn successors(&self, i: usize, d: u8, mut visit: impl FnMut(usize, u8)) {
        let up = i + (self.dim.x * self.dim.z) as usize;
        if up < self.cells.len() {
            visit(up, d);
        }
        if d < self.span {
            self.sides(i, |j| visit(j, d + 1));
        }
    }
    fn coords(&self, i: usize) -> IVec3 {
        let n = i as i32;
        ivec3(
            n % self.dim.x,
            n / (self.dim.x * self.dim.z),
            (n / self.dim.x) % self.dim.z,
        )
    }

    // Find the smallest global box containing both removed and loose cells.
    fn bounds(&self, ids: impl Iterator<Item = usize>) -> (IVec3, IVec3) {
        let mut min = self.dim;
        let mut max = IVec3::ZERO;
        for i in ids {
            let p = self.coords(i);
            min = min.min(p);
            max = max.max(p + 1);
        }
        (min, max)
    }

    pub(super) fn fragments(
        &self,
        sparse: &[(usize, u8)],
        cap: i32,
        material: bool,
    ) -> Vec<BlockBox> {
        if sparse.is_empty() {
            return Vec::new();
        }
        let (lo, hi) = self.bounds(sparse.iter().map(|&(i, _)| i));
        let mut patch = Grid::new(hi - lo, 0);
        for &(i, k) in sparse {
            let j = patch.index(self.coords(i) - lo);
            patch.cells[j] = k;
        }
        let cells = std::mem::take(&mut patch.cells);
        shift(patch.partition(cells, cap, material), lo)
    }
}

impl Cache {
    pub(super) fn repair(&mut self, g: &mut Grid, cut: &[(usize, u8)]) -> Detached {
        let dist = &mut self.cost;
        // Removing a block can only raise surviving path costs. Invalidate
        // its old shortest-path descendants, retaining the exact costs of all
        // unaffected neighbors. A large collapse is cheaper to rebuild once.
        // Indices and their previous one-byte costs fit in one word.
        // Keep the hot work queue half the size of a padded pair.
        let encode = |cell: usize, cost: u8| ((cell as u64) << 8) | u64::from(cost);
        let decode = |node: u64| ((node >> 8) as usize, node as u8);
        let plane = (g.dim.x * g.dim.z) as usize;
        let mut work = Vec::with_capacity(cut.len() * 2);
        let mut first = usize::MAX;
        let mut last = 0;
        for &(i, _) in cut {
            first = first.min(i);
            last = last.max(i);
            work.push(encode(i, std::mem::replace(&mut dist[i], INF)));
        }
        let regular_limit = g.cells.len() / 10;
        let mut limit = regular_limit;
        let proven_depth = (last / plane + 10) * plane;
        if !cut.is_empty() {
            let layers = last / plane - first / plane + 1;
            let changed_per_layer = cut.len() / layers;
            // A broad sheet of edits creates a wide upward frontier.
            // After several such frontiers a linear rescan is cheaper.
            // Local changes continue using the original sparse threshold.
            if changed_per_layer >= plane / 8 {
                limit = limit.min(changed_per_layer.saturating_mul(4).max(65_536));
            }
        }
        let mut next = 0;
        while next < work.len() {
            if work.len() > limit {
                // A wide but shallow tray can still finish locally. Only
                // switch early after observing an advancing deep frontier.
                if work.len() <= regular_limit
                    && !work
                        .iter()
                        .rev()
                        .take(4096)
                        .any(|&node| decode(node).0 >= proven_depth)
                {
                    limit = (limit + 32_768).min(regular_limit);
                    continue;
                }
                // Unchanged lower layers cannot have a path through a
                // higher one. Keep their costs and reuse this buffer.
                drop(work);
                let first_layer = first / plane;
                let offset = first_layer * plane;
                g.refresh_support_field(dist, first_layer);
                let mut material = vec![0; g.cells.len()];
                let mut count = 0;
                let mut lo = g.dim;
                let mut hi = IVec3::ZERO;
                let width = g.dim.x as usize;
                let depth = g.dim.z as usize;
                for (row, ((cost, cells), dst)) in dist[offset..]
                    .chunks_exact(width)
                    .zip(g.cells[offset..].chunks_exact_mut(width))
                    .zip(material[offset..].chunks_exact_mut(width))
                    .enumerate()
                {
                    let mut left = width;
                    let mut right = 0;
                    for (x, ((&d, kind), out)) in cost.iter().zip(cells).zip(dst).enumerate() {
                        if d == INF && *kind != 0 {
                            *out = std::mem::take(kind);
                            count += 1;
                            left = left.min(x);
                            right = x + 1;
                        }
                    }
                    if left < right {
                        let y = (first_layer + row / depth) as i32;
                        let z = (row % depth) as i32;
                        lo = lo.min(ivec3(left as i32, y, z));
                        hi = hi.max(ivec3(right as i32, y + 1, z + 1));
                    }
                }
                return Detached::Dense {
                    material,
                    count,
                    lo,
                    hi,
                };
            }
            let (i, d) = decode(work[next]);
            next += 1;
            g.successors(i, d, |j, expected| {
                if dist[j] == expected {
                    dist[j] = INF;
                    work.push(encode(j, expected));
                }
            });
        }
        // Reseed from the retained boundary and relax in increasing cost
        // order. Every edge costs either zero (up) or one (sideways).
        let changed = &work[cut.len()..];
        let plane = (g.dim.x * g.dim.z) as usize;
        let mut buckets = vec![Vec::new(); g.span as usize + 1];
        for &node in changed {
            let (i, _) = decode(node);
            let mut d = if i < plane { 0 } else { dist[i - plane] };
            g.sides(i, |j| d = d.min(dist[j].saturating_add(1)));
            if d <= g.span {
                dist[i] = d;
                buckets[d as usize].push(i);
            }
        }
        for d in 0..=g.span {
            while let Some(i) = buckets[d as usize].pop() {
                if dist[i] != d {
                    continue;
                }
                g.successors(i, d, |j, new_cost| {
                    if g.cells[j] != 0 && dist[j] > new_cost {
                        dist[j] = new_cost;
                        buckets[new_cost as usize].push(j);
                    }
                });
            }
        }
        Detached::Sparse(
            changed
                .iter()
                .map(|&node| decode(node))
                .filter(|&(i, _)| dist[i] == INF)
                .map(|(i, _)| (i, std::mem::take(&mut g.cells[i])))
                .collect(),
        )
    }

    pub(super) fn update_mesh(&mut self, g: &Grid, cut: &[(usize, u8)], lost: &Detached) {
        let (a, b) = g.bounds(cut.iter().map(|&(i, _)| i));
        let (c, d) = lost.bounds(g);
        let (lo, hi) = (a.min(c), b.max(d));
        let size = hi - lo;
        if self.collision.len() + self.drawing.len() > self.base_boxes * 2 + 512
            || size.element_product() as usize > g.cells.len() / 2
        {
            (self.collision, self.drawing) = g.surfaces();
            self.base_boxes = self.collision.len() + self.drawing.len();
            return;
        }
        let mut patch = Grid::new(size, 0);
        for y in 0..size.y {
            for z in 0..size.z {
                let p = ivec3(0, y, z);
                let a = g.index(lo + p);
                let b = patch.index(p);
                let len = size.x as usize;
                patch.cells[b..b + len].copy_from_slice(&g.cells[a..a + len]);
            }
        }
        // Recover only the affected cuboid. Around the new patch each old
        // merged box contributes up to six non-overlapping outside slabs.
        let splice = |boxes: &mut Vec<BlockBox>, replacement: Vec<BlockBox>| {
            let mut result = shift(replacement, lo);
            result.reserve(boxes.len());
            for b in boxes.drain(..) {
                let mut min = b.min;
                let mut max = min + b.size;
                if min.cmpge(hi).any() || max.cmple(lo).any() {
                    result.push(b);
                    continue;
                }
                for axis in 0..3 {
                    if min[axis] < lo[axis] {
                        let mut edge = max;
                        edge[axis] = lo[axis];
                        result.push(BlockBox {
                            min,
                            size: edge - min,
                            ..b
                        });
                        min[axis] = lo[axis];
                    }
                    if max[axis] > hi[axis] {
                        let mut edge = min;
                        edge[axis] = hi[axis];
                        result.push(BlockBox {
                            min: edge,
                            size: max - edge,
                            ..b
                        });
                        max[axis] = hi[axis];
                    }
                }
            }
            *boxes = result;
        };
        splice(&mut self.collision, patch.anchored_boxes());
        splice(&mut self.drawing, patch.render_boxes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_preserves_all_costs_and_materials_below_and_above_a_high_edit() {
        let mut world = Grid::new(ivec3(76, 143, 54), 5);
        world.fill([2, 0, 2], [50, 143, 48], 1);
        world.fill([61, 0, 2], [11, 143, 48], 2);
        for y in (9..143).step_by(13) {
            world.fill([15, y, 6], [30, 1, 40], 3);
        }
        world.precompute();
        let mut cache = *world.cache.take().expect("stable support cache");
        let old_cost = cache.cost.clone();
        let mut cut = Vec::new();
        for z in 2..50 {
            for x in 2..52 {
                let i = world.index(ivec3(x, 37, z));
                cut.push((i, std::mem::take(&mut world.cells[i])));
            }
        }
        let mut reference = world.clone();
        let expected_cost = reference.reference_support_field();
        let expected = reference.pack_detached(reference.clone().detach_unsupported());
        for (i, &cost) in expected_cost.iter().enumerate() {
            if cost == INF {
                reference.cells[i] = 0;
            }
        }
        let actual = cache.repair(&mut world, &cut);
        assert!(matches!(actual, Detached::Dense { .. }));
        let prefix = 37 * world.dim.x as usize * world.dim.z as usize;
        assert_eq!(&cache.cost[..prefix], &old_cost[..prefix]);
        assert_eq!(cache.cost, expected_cost);
        assert_eq!(world.cells, reference.cells);
        let shape = |pieces: Vec<BlockBox>| -> Vec<_> {
            pieces
                .into_iter()
                .map(|b| (b.min, b.size, b.material))
                .collect()
        };
        assert_eq!(shape(actual.pack(&world)), shape(expected));
    }

    #[test]
    fn a_wide_shallow_edit_finishes_locally() {
        let mut world = Grid::new(ivec3(300, 120, 300), 4);
        world.fill([20, 0, 11], [120, 7, 100], 2);
        world.fill([200, 0, 155], [24, 110, 15], 1);
        world.precompute();
        let mut cache = *world.cache.take().expect("stable support cache");
        let mut cut = Vec::with_capacity(12_000);
        for z in 11..111 {
            for x in 20..140 {
                let i = world.index(ivec3(x, 0, z));
                cut.push((i, std::mem::take(&mut world.cells[i])));
            }
        }
        let expected = world.reference_support_field();
        let removed = cache.repair(&mut world, &cut);
        assert!(matches!(removed, Detached::Sparse(_)));
        assert_eq!(cache.cost, expected);
        assert_eq!(
            removed
                .pack(&world)
                .into_iter()
                .map(BlockBox::count)
                .sum::<usize>(),
            72_000
        );
    }

    #[test]
    fn successive_local_edits_match_full_support_after_large_updates() {
        let mut world = Grid::new(ivec3(72, 116, 52), 4);
        world.fill([4, 0, 4], [61, 116, 44], 1);
        world.fill([26, 20, 18], [22, 85, 25], 2);
        world.precompute();
        let mut cache = *world.cache.take().expect("stable support cache");
        for pass in 0..12 {
            let y = 8 + pass * 7;
            let mut cut = Vec::new();
            let width = if pass % 3 == 0 { 48 } else { 4 + pass };
            let depth = if pass % 3 == 0 { 40 } else { 3 + pass };
            for z in 6..6 + depth {
                for x in 6..6 + width {
                    let i = world.index(ivec3(x, y, z));
                    let tile = std::mem::take(&mut world.cells[i]);
                    if tile != 0 {
                        cut.push((i, tile));
                    }
                }
            }
            let expected = world.reference_support_field();
            let mut reference = world.clone();
            let all_loose = reference.detach_unsupported();
            let initial_count = world.cells.iter().filter(|&&cell| cell != 0).count();
            let removed = cache.repair(&mut world, &cut);
            assert_eq!(cache.cost, expected);
            assert_eq!(world.cells, reference.cells);
            assert_eq!(
                removed
                    .pack(&world)
                    .into_iter()
                    .map(BlockBox::count)
                    .sum::<usize>(),
                all_loose.iter().filter(|&&cell| cell != 0).count()
            );
            assert_eq!(
                initial_count,
                world.cells.iter().filter(|&&cell| cell != 0).count()
                    + all_loose.iter().filter(|&&cell| cell != 0).count()
            );
        }
    }

    #[test]
    fn large_tray_release_matches_uncached_materials_and_fixed_surfaces() {
        let mut grid = Grid::new(ivec3(82, 108, 58), 3);
        grid.fill([3, 0, 3], [56, 100, 51], 2);
        grid.fill([64, 0, 2], [16, 105, 32], 1);
        grid.fill([66, 90, 4], [10, 6, 15], 3);
        grid.precompute();
        let mut cache = *grid.cache.take().expect("a stable, indexed tray");
        let mut cut = Vec::new();
        for z in 3..54 {
            for x in 3..59 {
                let i = grid.index(ivec3(x, 0, z));
                cut.push((i, std::mem::take(&mut grid.cells[i])));
            }
        }
        let mut reference = grid.clone();
        let mut sparse = Vec::new();
        let dist = reference.support_field();
        for (i, (&d, cell)) in dist.iter().zip(&mut reference.cells).enumerate() {
            if d == INF && *cell != 0 {
                sparse.push((i, std::mem::take(cell)));
            }
        }
        let expected = reference.fragments(&sparse, panel_size(sparse.len()), false);
        let released = cache.repair(&mut grid, &cut);
        assert!(matches!(released, Detached::Dense { .. }));
        let (lo, hi) = released.bounds(&grid);
        assert_eq!((lo, hi), (ivec3(3, 1, 3), ivec3(59, 100, 54)));
        assert_eq!(grid.cells, reference.cells);
        cache.update_mesh(&grid, &cut, &released);
        let fields = |boxes: Vec<BlockBox>| -> Vec<_> {
            boxes
                .into_iter()
                .map(|b| (b.min, b.size, b.material))
                .collect()
        };
        assert_eq!(fields(released.pack(&grid)), fields(expected));
        assert_eq!(fields(cache.drawing), fields(reference.render_boxes()));
        assert_eq!(fields(cache.collision), fields(reference.anchored_boxes()));
    }

    #[test]
    fn dense_and_sparse_passes_join_without_losing_or_reordering_tiles() {
        let grid = Grid::new(ivec3(9, 7, 6), 1);
        let mut mask = vec![0; grid.cells.len()];
        let a = ivec3(1, 1, 1);
        let b = ivec3(4, 4, 4);
        let c = ivec3(3, 2, 1);
        mask[grid.index(a)] = 1;
        let mut joined = Detached::Sparse(vec![(grid.index(b), 3)]);
        joined.append(
            Detached::Dense {
                material: mask.clone(),
                count: 1,
                lo: a,
                hi: a + 1,
            },
            &grid,
        );
        mask[grid.index(a)] = 0;
        mask[grid.index(c)] = 2;
        joined.append(
            Detached::Dense {
                material: mask,
                count: 1,
                lo: c,
                hi: c + 1,
            },
            &grid,
        );
        assert_eq!(joined.bounds(&grid), (a, b + 1));
        let actual: Vec<_> = joined
            .pack(&grid)
            .into_iter()
            .map(|b| (b.min, b.material))
            .collect();
        assert_eq!(actual, vec![(a, 1), (c, 2), (b, 3)]);
    }

    #[test]
    fn repeated_and_boundary_cuts_match_the_uncached_lattice() {
        let mut fast = Grid::new(ivec3(59, 91, 42), 7);
        fast.fill([0, 0, 0], [59, 91, 42], 1);
        fast.fill([14, 14, 3], [22, 49, 23], 2);
        let mut reference = fast.clone();
        fast.precompute();
        for step in 0..50 {
            let origin = fast.origin;
            let p = if step < 3 {
                origin + vec3(0.5, 0.5, 0.5)
            } else {
                origin
                    + fast.dim.as_vec3()
                        * vec3(noise(step + 1), noise(step + 1500), noise(step + 3100))
            };
            let radius = 1.8 + noise(step + 111) * 8.;
            let a = fast.fracture(p, radius);
            let b = reference.fracture(p, radius);
            assert_eq!(
                a.hit.iter().map(|v| v.count()).sum::<usize>(),
                b.hit.iter().map(|v| v.count()).sum::<usize>()
            );
            assert_eq!(
                a.dropped.iter().map(|v| v.count()).sum::<usize>(),
                b.dropped.iter().map(|v| v.count()).sum::<usize>()
            );
            assert!(
                fast.cells == reference.cells,
                "state difference at cut {step}"
            );
        }
        assert!(fast.cache.as_ref().unwrap().cost == reference.support_field());
    }
    #[test]
    fn local_updates_match_full_support_and_both_exact_partitions() {
        for scene in [Scene::Atrium, Scene::Span, Scene::Balance] {
            let mut fast = scene.build().refined();
            let mut reference = fast.clone();
            fast.precompute();
            assert!(fast.cache.is_some(), "{scene:?}");
            for step in 0..10 {
                let mut boxes = reference.render_boxes();
                if boxes.is_empty() {
                    break;
                }
                let i = (step * 37 + 3) % boxes.len();
                let p = boxes.swap_remove(i).center(reference.origin);
                let radius = 1.8 + noise(step as u32) * 10.;
                fast.fracture(p, radius);
                reference.fracture(p, radius);
                assert!(
                    fast.cells == reference.cells,
                    "{scene:?} cut {step}: occupancy"
                );
                assert!(
                    fast.cache.as_ref().unwrap().cost == reference.support_field(),
                    "{scene:?} cut {step}: support"
                );
                for by_kind in [false, true] {
                    let boxes = if by_kind {
                        fast.render_boxes()
                    } else {
                        fast.anchored_boxes()
                    };
                    let mut cells = vec![0u8; fast.cells.len()];
                    for b in boxes {
                        assert!(b.size.cmpgt(IVec3::ZERO).all());
                        for y in 0..b.size.y {
                            for z in 0..b.size.z {
                                let start = fast.index(b.min + ivec3(0, y, z));
                                let end = start + b.size.x as usize;
                                assert!(cells[start..end].iter().all(|&v| v == 0));
                                cells[start..end].fill(if by_kind { b.material } else { 1 });
                            }
                        }
                    }
                    assert!(
                        cells
                            .iter()
                            .zip(&reference.cells)
                            .all(|(&a, &b)| a == if by_kind { b } else { b.min(1) }),
                        "{scene:?} cut {step}: cached partition"
                    );
                }
            }
        }
    }
}
