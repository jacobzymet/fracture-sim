//! Dense lattice for the anchored structure. A cell is one visible masonry unit;
//! it is *not* a rigid body. The physics engine sees a union of disjoint boxes.
use glam::{ivec3, vec3, IVec3, Vec3};
use rayon::prelude::*;
use std::collections::VecDeque;

mod balance;
mod presets;
mod updates;
pub use presets::Scene;

#[derive(Clone, Copy, Debug)]
pub struct BlockBox {
    pub min: IVec3,
    pub size: IVec3,
    pub material: u8,
}

impl BlockBox {
    pub fn count(self) -> usize {
        (self.size.x * self.size.y * self.size.z) as usize
    }
    pub fn center(self, origin: Vec3) -> Vec3 {
        origin + self.min.as_vec3() + self.size.as_vec3() * 0.5
    }
    pub fn local_center(self) -> Vec3 {
        self.min.as_vec3() + self.size.as_vec3() * 0.5
    }
}

#[derive(Clone)]
pub struct Grid {
    pub dim: IVec3,
    pub origin: Vec3,
    cells: Vec<u8>,
    lots: Vec<Lot>,
    courses: Vec<balance::Course>,
    zones: Vec<[usize; 4]>,
    cache: Option<Box<updates::Cache>>,
    // Maximum number of sideways bond transfers on a path to the base.
    span: u8,
}

#[derive(Default)]
pub struct Fracture {
    pub hit: Vec<BlockBox>,
    pub dropped: Vec<BlockBox>,
    pub(crate) changed: Vec<usize>,
    pub(crate) lean: Vec3,
    pub(crate) pivot: Option<Vec3>,
}

// Separate grids are valid only across a permanent gap, never through a
// continuous structure. Keep a compact local copy per lot for support walks
// and one global occupancy array for fast cross-lot contact queries.
#[derive(Clone)]
struct Lot {
    base: IVec3,
    grid: Grid,
    collision: Vec<BlockBox>,
    drawing: Vec<BlockBox>,
}

fn panel_size(n: usize) -> i32 {
    ((n as f32 / 128.).cbrt().ceil() as i32).clamp(3, 44)
}

fn shift(mut blocks: Vec<BlockBox>, base: IVec3) -> Vec<BlockBox> {
    for b in &mut blocks {
        b.min += base;
    }
    blocks
}

impl Lot {
    fn rebuild(&mut self) {
        let (collision, drawing) = self.grid.surfaces();
        self.collision = shift(collision, self.base);
        self.drawing = shift(drawing, self.base);
    }
}

impl Grid {
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// Start with the same geometry, but give every half-width cell its own
    /// occupancy and bonds. This is not surface tiling: a new cut can remove
    /// some children of a cell and leave the others in place.
    pub(crate) fn refined(self) -> Self {
        let dim = self.dim;
        let mut fine = Self::new(dim * 2, self.span.saturating_mul(2).saturating_add(1));
        fine.zones = self
            .zones
            .iter()
            .map(|&[x0, x1, z0, z1]| [x0 * 2, x1 * 2, z0 * 2, z1 * 2])
            .collect();
        // Refining a district twice used to expand all the empty streets
        // as well as its individual lots. Refine the occupied subgrids only
        // and mirror their results in their original, stable order.
        if !self.lots.is_empty() {
            let expand = |mut boxes: Vec<BlockBox>| {
                for b in &mut boxes {
                    b.min *= 2;
                    b.size *= 2;
                }
                boxes
            };
            let lots: Vec<Lot> = self
                .lots
                .into_par_iter()
                .map(|lot| {
                    let base = lot.base * 2;
                    let mut grid = lot.grid.refined();
                    grid.origin = fine.origin + base.as_vec3();
                    Lot {
                        base,
                        grid,
                        collision: expand(lot.collision),
                        drawing: expand(lot.drawing),
                    }
                })
                .collect();
            for lot in &lots {
                fine.copy_lot(lot.base, &lot.grid);
            }
            fine.lots = lots;
            return fine;
        }
        let width = dim.x as usize;
        let next = width * 2;
        let level = next * (dim.z * 2) as usize;
        for (y, slab) in self.cells.chunks_exact(width * dim.z as usize).enumerate() {
            let start = 2 * y * level;
            for (z, row) in slab.chunks_exact(width).enumerate() {
                let dst = start + 2 * z * next;
                if row.iter().all(|&cell| cell == 0) {
                    continue;
                }
                for (&cell, pair) in row
                    .iter()
                    .zip(fine.cells[dst..dst + next].as_chunks_mut::<2>().0)
                {
                    pair.copy_from_slice(&[cell, cell]);
                }
                fine.cells.copy_within(dst..dst + next, dst + next);
            }
            fine.cells.copy_within(start..start + level, start + level);
        }
        fine
    }

    fn add_lot(&mut self, base: IVec3, mut grid: Grid) {
        let end = base + grid.dim;
        assert!(base.y == 0 && base.cmpge(IVec3::ZERO).all() && end.cmple(self.dim).all());
        assert!(
            grid.lots.is_empty()
                && self.lots.iter().all(|other| end.cmplt(other.base).any()
                    || (other.base + other.grid.dim).cmplt(base).any()),
            "lots must be separated by an air gap"
        );
        if self.lots.is_empty() {
            self.zones.clear();
        }
        let (bx, bz) = (base.x as usize, base.z as usize);
        for &[x0, x1, z0, z1] in &grid.zones {
            self.zones.push([x0 + bx, x1 + bx, z0 + bz, z1 + bz]);
        }
        grid.origin = self.origin + base.as_vec3();
        self.copy_lot(base, &grid);
        let mut lot = Lot {
            base,
            grid,
            collision: vec![],
            drawing: vec![],
        };
        lot.rebuild();
        self.lots.push(lot);
    }

    fn copy_lot(&mut self, base: IVec3, grid: &Grid) {
        let width = grid.dim.x as usize;
        for y in 0..grid.dim.y {
            for z in 0..grid.dim.z {
                let row = ivec3(0, y, z);
                let start = self.index(base + row);
                let src = grid.index(row);
                self.cells[start..start + width].copy_from_slice(&grid.cells[src..src + width]);
            }
        }
    }

    fn surfaces(&self) -> (Vec<BlockBox>, Vec<BlockBox>) {
        if self.cells.len() < 190_000 {
            (self.anchored_boxes(), self.render_boxes())
        } else {
            rayon::join(|| self.anchored_boxes(), || self.render_boxes())
        }
    }

    pub(crate) fn initial_count(&self) -> usize {
        if let Some(cache) = &self.cache {
            cache.collision.iter().map(|b| b.count()).sum()
        } else if !self.lots.is_empty() {
            self.lots
                .iter()
                .flat_map(|lot| &lot.collision)
                .map(|b| b.count())
                .sum()
        } else {
            self.count()
        }
    }

    pub(crate) fn group_count(&self) -> usize {
        self.lots.len().max(1)
    }

    pub(crate) fn collision_group(&mut self, index: usize) -> Vec<BlockBox> {
        if self.lots.is_empty() {
            let blocks = self.anchored_boxes();
            self.remember_courses(&blocks, IVec3::ZERO);
            blocks
        } else {
            let lot = &mut self.lots[index];
            lot.grid.remember_courses(&lot.collision, lot.base);
            lot.collision.clone()
        }
    }

    fn new(dim: IVec3, span: u8) -> Self {
        let v = dim.as_vec3();
        Self {
            dim,
            origin: vec3(-v.x * 0.5, 0., -v.z * 0.5),
            cells: vec![0; (dim.x * dim.y * dim.z) as usize],
            span,
            lots: Vec::new(),
            courses: Vec::new(),
            zones: vec![[0, dim.x as usize, 0, dim.z as usize]],
            cache: None,
        }
    }

    fn fill(&mut self, p: [i32; 3], size: [i32; 3], kind: u8) {
        self.cache = None;
        let p = IVec3::from_array(p);
        let end = p + IVec3::from_array(size);
        assert!(p.cmpge(IVec3::ZERO).all() && end.cmple(self.dim).all());
        for y in p.y..end.y {
            for z in p.z..end.z {
                let start = self.index(ivec3(p.x, y, z));
                self.cells[start..start + size[0] as usize].fill(kind);
            }
        }
    }

    #[inline]
    fn index(&self, p: IVec3) -> usize {
        (p.x + self.dim.x * (p.z + self.dim.z * p.y)) as usize
    }

    pub fn get(&self, p: IVec3) -> u8 {
        if p.cmpge(IVec3::ZERO).all() && p.cmplt(self.dim).all() {
            self.cells[self.index(p)]
        } else {
            0
        }
    }

    pub fn count(&self) -> usize {
        self.cells.iter().filter(|&&v| v != 0).count()
    }

    // Merge only like materials for drawing. The shader still evaluates
    // every visible joint and every cell's tint in the original grid space.
    pub fn render_boxes(&self) -> Vec<BlockBox> {
        if let Some(cache) = &self.cache {
            return cache.drawing.clone();
        }
        if !self.lots.is_empty() {
            return self
                .lots
                .iter()
                .flat_map(|lot| lot.drawing.iter().copied())
                .collect();
        }
        self.partition(self.cells.clone(), self.dim.max_element(), true)
    }

    // All zero-cost edges point up. Each complete layer is therefore an
    // exact starting solution for the one above. If that layer only loses
    // occupied cells, none of the surviving costs can improve. An improvement
    // must first cross into a *new* cell, so seed just those transitions.
    fn support_field(&self) -> Vec<u8> {
        let mut cost = vec![u8::MAX; self.cells.len()];
        self.refresh_support_field(&mut cost, 0);
        cost
    }

    fn refresh_support_field(&self, cost: &mut [u8], first_layer: usize) {
        let plane = (self.dim.x * self.dim.z) as usize;
        let mut queue = VecDeque::new();
        if first_layer == 0 {
            for (d, &cell) in cost.iter_mut().take(plane).zip(&self.cells) {
                *d = if cell != 0 { 0 } else { u8::MAX };
            }
        }
        for start in (first_layer.max(1) * plane..self.cells.len()).step_by(plane) {
            let below = start - plane..start;
            if self.cells[below.clone()] == self.cells[start..start + plane] {
                cost.copy_within(below, start);
                continue;
            }
            for i in start..start + plane {
                if self.cells[i] == 0 {
                    cost[i] = u8::MAX;
                } else if self.cells[i - plane] != 0 {
                    cost[i] = cost[i - plane];
                } else {
                    let mut best = u8::MAX;
                    self.sides(i, |j| {
                        if self.cells[j] != 0 {
                            best = best.min(cost[j - plane]);
                        }
                    });
                    if best < self.span {
                        cost[i] = best + 1;
                        queue.push_back(i);
                    } else {
                        cost[i] = u8::MAX;
                    }
                }
            }
            while let Some(i) = queue.pop_front() {
                let d = cost[i];
                if d < self.span {
                    self.sides(i, |j| {
                        if self.cells[j] != 0 && cost[j] > d + 1 {
                            cost[j] = d + 1;
                            queue.push_back(j);
                        }
                    });
                }
            }
        }
    }

    // Full 0/1 graph walk retained as an independent test oracle.
    #[cfg(test)]
    fn reference_support_field(&self) -> Vec<u8> {
        let w = self.dim.x as usize;
        let plane = (self.dim.x * self.dim.z) as usize;
        let mut dist = vec![u8::MAX; self.cells.len()];
        let mut queue = VecDeque::with_capacity(plane * 2);
        for (i, cost) in dist.iter_mut().take(plane).enumerate() {
            if self.cells[i] != 0 {
                *cost = 0;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            let d = dist[i];
            let above = i + plane;
            if above < dist.len() && self.cells[above] != 0 && dist[above] > d {
                dist[above] = d;
                queue.push_front(above);
            }
            if d >= self.span {
                continue;
            }
            let row = i % plane;
            let x = i % w;
            let mut side = |j: usize| {
                if self.cells[j] != 0 && dist[j] > d + 1 {
                    dist[j] = d + 1;
                    queue.push_back(j);
                }
            };
            if x > 0 {
                side(i - 1);
            }
            if x + 1 < w {
                side(i + 1);
            }
            if row >= w {
                side(i - w);
            }
            if row + w < plane {
                side(i + w);
            }
        }
        dist
    }
    // This full support pass already owns one byte per cell. Reuse it
    // directly as a material mask, avoiding a (usize, u8) per detached
    // cell followed by a second dense allocation to partition those cells.
    fn detach_unsupported(&mut self) -> Vec<u8> {
        let mut dist = self.support_field();
        for (cost, kind) in dist.iter_mut().zip(&mut self.cells) {
            *cost = if *cost == u8::MAX {
                std::mem::take(kind)
            } else {
                0
            };
        }
        dist
    }

    fn pack_detached(&self, detached: Vec<u8>) -> Vec<BlockBox> {
        let count = detached.iter().filter(|&&kind| kind != 0).count();
        if count == 0 {
            Vec::new()
        } else {
            self.partition(detached, panel_size(count), false)
        }
    }

    // Sweep in intervals smaller than half a block. Check sphere to closest
    // box point, not distance to a cell center, including at corners.
    pub fn contact(&self, from: Vec3, to: Vec3, radius: f32) -> Option<Vec3> {
        let steps = (from.distance(to) / 0.4).ceil().max(1.) as u32;
        for s in 0..=steps {
            let center = from.lerp(to, s as f32 / steps as f32) - self.origin;
            let min = (center - radius).floor().as_ivec3().max(IVec3::ZERO);
            let end = ((center + radius).floor().as_ivec3() + IVec3::ONE).min(self.dim);
            for y in min.y..end.y {
                for z in min.z..end.z {
                    for x in min.x..end.x {
                        let p = ivec3(x, y, z);
                        if self.cells[self.index(p)] == 0 {
                            continue;
                        }
                        let lo = p.as_vec3();
                        if center.distance_squared(center.clamp(lo, lo + 1.)) <= radius * radius {
                            return Some(center + self.origin);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn fracture(&mut self, center: Vec3, radius: f32) -> Fracture {
        if self.lots.is_empty() {
            return self.fracture_local(center, radius, IVec3::ZERO, self.dim);
        }
        let mut out = Fracture::default();
        for (i, lot) in self.lots.iter_mut().enumerate() {
            let lo = lot.grid.origin;
            let hi = lo + lot.grid.dim.as_vec3();
            if center.distance_squared(center.clamp(lo, hi)) > (radius + 1.).powi(2) {
                continue;
            }
            let cut = lot.grid.fracture_local(center, radius, lot.base, self.dim);
            if cut.hit.is_empty() {
                continue;
            }
            lot.rebuild();
            out.changed.push(i);
            out.lean += cut.lean;
            if let Some(p) = cut.pivot {
                out.pivot = Some(p + lot.base.as_vec3());
            }
            out.hit.extend(shift(cut.hit, lot.base));
            out.dropped.extend(shift(cut.dropped, lot.base));
        }
        // Mirror actual removals, never re-scan or re-mesh adjacent buildings.
        for block in out.hit.iter().chain(&out.dropped) {
            self.fill(block.min.to_array(), block.size.to_array(), 0);
        }
        out
    }

    fn fracture_local(&mut self, center: Vec3, radius: f32, base: IVec3, world: IVec3) -> Fracture {
        if self.courses.is_empty() {
            self.remember_courses(&self.anchored_boxes(), IVec3::ZERO);
        }
        let mut cut = Vec::new();
        let local = center - self.origin;
        let min = (local - radius - 1.).floor().as_ivec3().max(IVec3::ZERO);
        let end = (local + radius + 1.).ceil().as_ivec3().min(self.dim);
        for y in min.y..end.y {
            for z in min.z..end.z {
                for x in min.x..end.x {
                    let p = ivec3(x, y, z);
                    let i = self.index(p);
                    let d = (p.as_vec3() + 0.5).distance_squared(local);
                    let q = p + base;
                    let seed = q.x + world.x * (q.z + world.z * q.y);
                    // Correlated irregularity keeps neighboring chips together, with
                    // subcell variation at the edge instead of a perfect round stamp.
                    let patch = q / 3;
                    let band = patch.x + world.x * (patch.z + world.z * patch.y);
                    let r = radius
                        + (noise(seed as u32) - 0.5) * 0.52
                        + (noise(band as u32 ^ 0x57fe3af1) - 0.5) * (radius * 0.23).min(1.4);
                    if d <= r * r && self.cells[i] != 0 {
                        cut.push((i, std::mem::take(&mut self.cells[i])));
                    }
                }
            }
        }
        if cut.is_empty() {
            return Fracture::default();
        }
        let edge = ((cut.len() as f32 / 108.).cbrt().ceil() as i32).clamp(1, 10);
        let (dropped, lean, pivot) = if let Some(mut cache) = self.cache.take() {
            // Small edits still benefit from the sparse, incremental cache.
            let mut lost = cache.repair(self, &cut);
            let extra_y = lost.y_range(self);
            let mut extra = Vec::new();
            let (lean, pivot) =
                self.release_overhangs(&cut, extra_y, |i, kind| extra.push((i, kind)));
            if !extra.is_empty() {
                if self.zones.len() > 1 {
                    lost.append(cache.repair(self, &extra), self);
                } else {
                    // No remaining path runs downward through the removed top.
                    for &(i, _) in &extra {
                        cache.cost[i] = u8::MAX;
                    }
                }
                lost.append(updates::Detached::Sparse(extra), self);
            }
            cache.update_mesh(self, &cut, &lost);
            self.cache = Some(cache);
            (lost.pack(self), lean, pivot)
        } else {
            let mut detached = self.detach_unsupported();
            let plane = (self.dim.x * self.dim.z) as usize;
            let mut d_first = usize::MAX;
            let mut d_last = 0;
            for (i, &k) in detached.iter().enumerate() {
                if k != 0 {
                    let y = i / plane;
                    d_first = d_first.min(y);
                    d_last = d_last.max(y);
                }
            }
            let extra_y = (d_first <= d_last).then_some((d_first, d_last));
            let mut released = false;
            let (lean, pivot) = self.release_overhangs(&cut, extra_y, |i, kind| {
                detached[i] = kind;
                released = true;
            });
            if released && self.zones.len() > 1 {
                // A gallery crossing zones may have lost an incoming
                // path. The second mask is disjoint from the first one.
                for (tile, next) in detached.iter_mut().zip(self.detach_unsupported()) {
                    *tile |= next;
                }
            }
            (self.pack_detached(detached), lean, pivot)
        };
        Fracture {
            hit: self.fragments(&cut, edge, true),
            dropped,
            lean,
            pivot,
            changed: vec![0],
        }
    }

    pub fn anchored_boxes(&self) -> Vec<BlockBox> {
        if let Some(cache) = &self.cache {
            return cache.collision.clone();
        }
        if !self.lots.is_empty() {
            return self
                .lots
                .iter()
                .flat_map(|lot| lot.collision.iter().copied())
                .collect();
        }
        self.partition(self.cells.clone(), self.dim.max_element(), false)
    }

    // Maximal occupied runs, grown along the horizontal plane first. The cap
    // controls fracture granularity, never the number of visible masonry units.
    fn partition(&self, mut cells: Vec<u8>, cap: i32, by_kind: bool) -> Vec<BlockBox> {
        let mut boxes = Vec::new();
        let width = self.dim.x;
        let plane = width * self.dim.z;
        let mut i = 0;
        while i < cells.len() {
            // Horizontal runs behind the cursor have already been removed.
            // Skip long stretches of air with a fixed-size comparison.
            if cells[i] == 0 {
                while cells[i..].starts_with(&[0; 32]) {
                    i += 32;
                }
                if i == cells.len() || cells[i] == 0 {
                    i += 1;
                    continue;
                }
            }
            let k = i as i32;
            let p = ivec3(k % width, k / plane, k % plane / width);
            let mut size = IVec3::ONE;
            let max = (self.dim - p).min(IVec3::splat(cap));
            let material = cells[i];
            let matches = |value| value != 0 && (!by_kind || value == material);
            let solid = |row: &[u8]| {
                if by_kind {
                    row.iter().all(|&v| v == material)
                } else {
                    !row.contains(&0)
                }
            };
            while size.x < max.x && matches(cells[i + size.x as usize]) {
                size.x += 1;
            }
            let row = |y: i32, z: i32| {
                let start = i + (y * plane + z * width) as usize;
                start..start + size.x as usize
            };
            while size.z < max.z && solid(&cells[row(0, size.z)]) {
                size.z += 1;
            }
            while size.y < max.y && (0..size.z).all(|z| solid(&cells[row(size.y, z)])) {
                size.y += 1;
            }
            for y in 0..size.y {
                for z in 0..size.z {
                    cells[row(y, z)].fill(0);
                }
            }
            i += size.x as usize;
            boxes.push(BlockBox {
                min: p,
                size,
                material,
            });
        }
        boxes
    }
}

pub fn noise(seed: u32) -> f32 {
    let mut x = seed;
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    (x ^ (x >> 16)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_drop_preserves_sparse_partition_order_and_materials() {
        for seed in 0..24 {
            let mut g = Grid::new(ivec3(19, 31, 17), 1);
            if seed != 0 {
                g.fill([2, 0, 1], [6, 2, 10], 1);
                g.fill([3, 4, 1], [12, 21, 13], 2);
                g.fill([7, 8, 4], [8, 10, 8], 5);
                for (i, kind) in g.cells.iter_mut().enumerate() {
                    if noise(i as u32 + seed * 71) < seed as f32 / 50. {
                        *kind = 0;
                    }
                }
            }
            let before = g.count();
            let mask = g.detach_unsupported();
            let sparse: Vec<_> = mask
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, v)| v != 0)
                .collect();
            let expected = g.fragments(&sparse, panel_size(sparse.len()), false);
            let actual = g.pack_detached(mask);
            assert_eq!(actual.len(), expected.len());
            assert_eq!(
                g.count() + actual.iter().map(|b| b.count()).sum::<usize>(),
                before
            );
            for (a, b) in actual.iter().zip(&expected) {
                assert_eq!((a.min, a.size, a.material), (b.min, b.size, b.material));
            }
        }
    }

    #[test]
    fn layered_walk_matches_full_search_on_discontinuous_and_repeated_masks() {
        for seed in 0..96u32 {
            let mut g = Grid::new(
                ivec3(1 + (seed % 17) as i32, 17, 1 + (seed * 7 % 11) as i32),
                (seed % 12) as u8,
            );
            let n = (g.dim.x * g.dim.z) as usize;
            for i in 0..g.cells.len() {
                g.cells[i] = if i >= n && (i / n).is_multiple_of(4) {
                    g.cells[i - n]
                } else if noise(seed * 7919 + i as u32) < (seed % 13) as f32 / 13. {
                    1 + (i % 4) as u8
                } else {
                    0
                };
            }
            assert_eq!(
                g.support_field(),
                g.reference_support_field(),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn finer_blocks_keep_the_shape_but_can_separate_individually() {
        let mut g = Grid::new(ivec3(3, 3, 2), 4);
        g.fill([0, 0, 0], [2, 3, 2], 2);
        let mut refined = g.clone().refined();
        assert_eq!(refined.count(), g.count() * 8);
        assert_eq!(refined.origin, g.origin * 2.);
        assert_eq!(refined.dim, g.dim * 2);
        let corner = ivec3(0, 5, 0);
        let tip = refined.origin + corner.as_vec3() + 0.5;
        let cut = refined.fracture(tip, 0.5);
        assert_eq!(cut.hit.iter().map(|b| b.count()).sum::<usize>(), 1);
        assert_eq!(refined.get(corner), 0);
        assert_eq!(refined.get(corner + IVec3::X), 2);
        assert_eq!(refined.get(corner - IVec3::Y), 2);
    }
    #[test]
    fn each_preset_is_stable_and_collider_volume_matches() {
        for scene in Scene::ALL {
            let mut g = scene.build();
            let total = g.count();
            let mut seen = vec![false; g.cells.len()];
            let mut volume = 0;
            for b in g.anchored_boxes() {
                volume += b.count();
                for y in 0..b.size.y {
                    for z in 0..b.size.z {
                        for x in 0..b.size.x {
                            let ix = g.index(b.min + ivec3(x, y, z));
                            assert_ne!(g.cells[ix], 0);
                            assert!(!std::mem::replace(&mut seen[ix], true));
                        }
                    }
                }
            }
            assert_eq!(volume, total);
            let loose = g
                .detach_unsupported()
                .into_iter()
                .filter(|&k| k != 0)
                .count();
            eprintln!("{scene:?}: {total} blocks; {loose} unstable");
            assert_eq!(loose, 0);
        }
        assert!(Scene::District.build().count() >= 100_000);
    }

    #[test]
    fn skyline_updates_only_changed_lots_and_matches_full_support_walk() {
        let mut split = Scene::Skyline.build();
        assert_eq!(split.group_count(), 9);
        assert!(split.count() > 1_000_000);
        let mut reference = split.clone();
        reference.lots.clear();
        for i in 0..split.group_count() {
            let boxes = &split.lots[i].collision;
            let p = boxes[boxes.len() / 2].center(split.origin);
            let change = split.fracture(p, 7.);
            assert_eq!(change.changed, vec![i]);
            reference.fracture(p, 7.);
            assert!(
                split.cells == reference.cells,
                "different occupancy in lot {i}"
            );
            let volume = |boxes: Vec<BlockBox>| boxes.into_iter().map(|b| b.count()).sum::<usize>();
            assert_eq!(volume(split.render_boxes()), split.count());
            assert_eq!(volume(split.anchored_boxes()), split.count());
        }
    }

    #[test]
    fn sparse_lot_refinement_matches_dense_occupancy_and_order() {
        let mut grid = Grid::new(ivec3(37, 16, 27), 5);
        for (index, (x, z)) in [(22, 2), (5, 3), (4, 15), (21, 14)].into_iter().enumerate() {
            let mut lot = Grid::new(ivec3(10, 15, 9), 5);
            lot.fill([0, 0, 0], [10, 3 + index as i32, 9], 1 + index as u8);
            lot.fill([1, 0, 2], [3, 9 + index as i32, 6], 5);
            grid.add_lot(ivec3(x, 0, z), lot);
        }
        let originals: Vec<_> = grid.lots.iter().map(|lot| lot.base * 2).collect();
        let mut direct = grid.clone();
        direct.lots.clear();
        let fine = grid.refined();
        assert_eq!(fine.cells, direct.refined().cells);
        assert_eq!(fine.initial_count(), fine.count());
        assert_eq!(
            fine.lots.iter().map(|lot| lot.base).collect::<Vec<_>>(),
            originals
        );
        assert_eq!(
            fine.render_boxes()
                .into_iter()
                .map(|b| b.count())
                .sum::<usize>(),
            fine.count()
        );
    }

    #[test]
    fn one_cut_can_cross_a_lot_boundary() {
        let mut g = Grid::new(ivec3(9, 6, 4), 4);
        for x in [0, 5] {
            let mut piece = Grid::new(ivec3(4, 6, 4), 4);
            piece.fill([0, 0, 0], [4, 6, 4], 1);
            g.add_lot(ivec3(x, 0, 0), piece);
        }
        let mut reference = g.clone();
        reference.lots.clear();
        let p = vec3(0., 1., 0.);
        assert_eq!(g.fracture(p, 2.).changed, vec![0, 1]);
        reference.fracture(p, 2.);
        assert_eq!(g.cells, reference.cells);
    }

    #[test]
    fn separating_a_support_drops_the_disconnected_panels() {
        let mut g = Grid::new(ivec3(9, 7, 1), 4);
        g.fill([4, 0, 0], [1, 6, 1], 1);
        g.fill([0, 6, 0], [9, 1, 1], 1);
        let before = g.count();
        let pieces = g.fracture(vec3(0., 2.5, 0.), 1.1);
        let hit: usize = pieces.hit.iter().map(|b| b.count()).sum();
        let lost: usize = pieces.dropped.iter().map(|b| b.count()).sum();
        assert!(hit > 0 && lost >= 9);
        assert_eq!(g.count() + hit + lost, before);
    }

    #[test]
    fn merged_render_boxes_are_an_exact_partition_before_and_after_damage() {
        for scene in Scene::ALL {
            let mut grid = scene.build();
            for phase in 0..2 {
                let mut coverage = vec![0; grid.cells.len()];
                let boxes = grid.render_boxes();
                if phase == 0 {
                    assert!(boxes.len() * 30 < grid.count());
                }
                for b in boxes {
                    let kind = grid.get(b.min);
                    assert_ne!(kind, 0);
                    for y in 0..b.size.y {
                        for z in 0..b.size.z {
                            for x in 0..b.size.x {
                                let i = grid.index(b.min + ivec3(x, y, z));
                                assert_eq!(coverage[i], 0);
                                coverage[i] = kind;
                            }
                        }
                    }
                }
                assert_eq!(coverage, grid.cells);
                let p = grid.origin + vec3(4., 4., 4.);
                grid.fracture(p, 7.);
            }
        }
    }

    #[test]
    fn no_wrapping_across_grid_rows_or_levels() {
        let mut g = Grid::new(ivec3(4, 2, 2), 10);
        g.fill([3, 0, 0], [1, 2, 1], 1);
        g.fill([0, 1, 1], [1, 1, 1], 1);
        assert_eq!(g.detach_unsupported().iter().sum::<u8>(), 1);
    }

    #[test]
    fn sweep_detects_thin_surfaces_but_a_miss_changes_nothing() {
        let mut g = Grid::new(ivec3(4, 4, 1), 4);
        g.fill([0, 0, 0], [4, 4, 1], 1);
        assert!(g
            .contact(vec3(0., 2., 20.), vec3(0., 2., -20.), 0.4)
            .is_some());
        assert!(g
            .contact(vec3(3., 2., 20.), vec3(3., 2., -20.), 0.4)
            .is_none());
        assert!(g.fracture(Vec3::splat(100.), 2.).hit.is_empty());
        assert_eq!(g.count(), 16);
    }
}
