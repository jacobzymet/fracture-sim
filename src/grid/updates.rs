//! Incremental support repair for the larger fine lattices. The complete
//! 0/1 search in grid.rs is the source of truth and the fallback for big cuts.
use super::*;

const INF: u8 = u8::MAX;

#[derive(Clone)]
pub(super) struct Cache {
    pub(super) cost: Vec<u8>,
    pub(super) collision: Vec<BlockBox>,
    pub(super) drawing: Vec<BlockBox>,
    base_boxes: usize,
}

impl Grid {
    pub(crate) fn precompute(&mut self) {
        if !self.lots.is_empty() || self.cells.len() < 190_000 {
            return;
        }
        let cost = self.support_field();
        // The incremental update assumes the starting scene is stable.
        if cost
            .iter()
            .zip(&self.cells)
            .any(|(&d, &k)| d == INF && k != 0)
        {
            return;
        }
        let collision = self.anchored_boxes();
        let drawing = self.render_boxes();
        let base_boxes = collision.len() + drawing.len();
        self.cache = Some(Box::new(Cache {
            cost,
            collision,
            drawing,
            base_boxes,
        }));
    }

    #[inline]
    fn sides(&self, i: usize, mut visit: impl FnMut(usize)) {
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
    pub(super) fn repair(&mut self, g: &mut Grid, cut: &[(usize, u8)]) -> Vec<(usize, u8)> {
        let dist = &mut self.cost;
        // Removing a block can only raise surviving path costs. Invalidate
        // its old shortest-path descendants, retaining the exact costs of all
        // unaffected neighbors. A large collapse is cheaper to rebuild once.
        let mut work = Vec::with_capacity(cut.len() * 2);
        for &(i, _) in cut {
            work.push((i, std::mem::replace(&mut dist[i], INF)));
        }
        let mut next = 0;
        while next < work.len() {
            if work.len() > g.cells.len() / 10 {
                *dist = g.support_field();
                let mut lost = Vec::new();
                for (i, (&d, kind)) in dist.iter().zip(&mut g.cells).enumerate() {
                    if d == INF && *kind != 0 {
                        lost.push((i, std::mem::take(kind)));
                    }
                }
                return lost;
            }
            let (i, d) = work[next];
            next += 1;
            g.successors(i, d, |j, expected| {
                if dist[j] == expected {
                    dist[j] = INF;
                    work.push((j, expected));
                }
            });
        }
        // Reseed from the retained boundary and relax in increasing cost
        // order. Every edge costs either zero (up) or one (sideways).
        let changed = &work[cut.len()..];
        let plane = (g.dim.x * g.dim.z) as usize;
        let mut buckets = vec![Vec::new(); g.span as usize + 1];
        for &(i, _) in changed {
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
        changed
            .iter()
            .filter(|&&(i, _)| dist[i] == INF)
            .map(|&(i, _)| (i, std::mem::take(&mut g.cells[i])))
            .collect()
    }

    pub(super) fn update_mesh(&mut self, g: &Grid, cut: &[(usize, u8)], lost: &[(usize, u8)]) {
        let (lo, hi) = g.bounds(cut.iter().chain(lost).map(|&(i, _)| i));
        let size = hi - lo;
        if self.collision.len() + self.drawing.len() > self.base_boxes * 2 + 512
            || size.element_product() as usize > g.cells.len() / 2
        {
            self.collision = g.anchored_boxes();
            self.drawing = g.render_boxes();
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
