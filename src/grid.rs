//! Dense lattice for the anchored structure. A cell is one visible masonry unit;
//! it is *not* a rigid body. The physics engine sees a union of disjoint boxes.
use glam::{ivec3, vec3, IVec3, Vec3};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Atrium,
    Span,
    Wall,
    District,
}

impl Scene {
    pub const ALL: [Self; 4] = [Self::Atrium, Self::Span, Self::Wall, Self::District];

    pub fn name(self) -> &'static str {
        match self {
            Self::Atrium => "Atrium",
            Self::Span => "Viaduct",
            Self::Wall => "Screen wall",
            Self::District => "Terraces",
        }
    }

    pub fn build(self) -> Grid {
        match self {
            Self::Atrium => frame(5, 3, 4, false),
            Self::District => frame(9, 6, 8, true),
            Self::Span => {
                let mut g = Grid::new(ivec3(116, 29, 17), 12);
                for x in (3..=108).step_by(21) {
                    g.fill([x, 0, 2], [5, 3, 13], 2);
                    for z in [3, 10] {
                        g.fill([x, 3, z], [5, 17, 4], 1);
                    }
                    g.fill([x - 1, 17, 2], [7, 3, 13], 1);
                    g.fill([x - 3, 20, 1], [11, 2, 15], 2);
                }
                g.fill([0, 22, 0], [116, 3, 17], 1);
                g.fill([0, 25, 0], [116, 1, 17], 2);
                for z in [0, 16] {
                    for x in (0..116).step_by(5) {
                        g.fill([x, 26, z], [1, 2, 1], 1);
                    }
                    g.fill([0, 28, z], [116, 1, 1], 1);
                }
                g
            }
            Self::Wall => {
                let mut g = Grid::new(ivec3(59, 30, 11), 8);
                g.fill([0, 0, 3], [59, 29, 4], 1);
                for x in (0..=56).step_by(14) {
                    g.fill([x, 0, 0], [3, 5, 11], 2);
                    g.fill([x, 5, 1], [3, 23, 9], 1);
                }
                g.fill([0, 28, 2], [59, 2, 6], 2);
                g
            }
        }
    }
}

// Each storey has open bays, corner piers and a recessed edge beam.
fn frame(bays: i32, depth: i32, floors: i32, stepped: bool) -> Grid {
    let width = 13 * bays + 6;
    let length = 13 * depth + 6;
    let mut g = Grid::new(ivec3(width, floors * 11 + 2, length), 11);
    for floor in 0..floors {
        let y = floor * 11;
        let cut = if stepped { floor / 2 } else { 0 };
        let front = if stepped { floor / 3 } else { 0 };
        let left = cut * 13;
        let run = width - left;
        let reach = length - front * 13;
        for i in cut..=bays {
            for j in 0..=depth - front {
                g.fill([i * 13 + 1, y, j * 13 + 1], [4, 9, 4], 1);
            }
        }
        for z in [1, reach - 4] {
            g.fill([left + 1, y + 8, z], [run - 2, 1, 3], 2);
        }
        for x in [left + 1, width - 4] {
            g.fill([x, y + 8, 1], [3, 1, reach - 2], 2);
        }
        g.fill([left, y + 9, 0], [run, 2, reach], 1);
        if floor == floors - 1 {
            for z in [0, reach - 1] {
                g.fill([left, y + 11, z], [run, 2, 1], 1);
            }
            for x in [left, width - 1] {
                g.fill([x, y + 11, 0], [1, 2, reach], 1);
            }
        }
    }
    g
}

#[derive(Clone, Copy, Debug)]
pub struct BlockBox {
    pub min: IVec3,
    pub size: IVec3,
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
    pub cells: Vec<u8>,
    // Maximum number of sideways bond transfers on a path to the base.
    span: u8,
}

#[derive(Default)]
pub struct Fracture {
    pub hit: Vec<BlockBox>,
    pub dropped: Vec<BlockBox>,
}

impl Grid {
    fn new(dim: IVec3, span: u8) -> Self {
        let v = dim.as_vec3();
        Self {
            dim,
            origin: vec3(-v.x * 0.5, 0., -v.z * 0.5),
            cells: vec![0; (dim.x * dim.y * dim.z) as usize],
            span,
        }
    }

    fn fill(&mut self, p: [i32; 3], size: [i32; 3], kind: u8) {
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
        let mut result = Vec::new();
        for kind in [1, 2] {
            let cells = self
                .cells
                .iter()
                .map(|&value| if value == kind { kind } else { 0 })
                .collect();
            result.extend(self.partition(cells, self.dim.max_element()));
        }
        result
    }

    // A 0/1 breadth-first search: upward loads cost nothing, each sideways
    // transfer costs one. Disallowing downward transfer prevents hanging columns.
    // No per-frame lattice scan: recalculate only when some cells were removed.
    fn detach_unsupported(&mut self) -> Vec<u8> {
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
        for (cost, kind) in dist.iter_mut().zip(&mut self.cells) {
            *cost = if *cost == u8::MAX {
                std::mem::take(kind)
            } else {
                0
            };
        }
        dist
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
        let mut cut = vec![0; self.cells.len()];
        let local = center - self.origin;
        let min = (local - radius - 1.).floor().as_ivec3().max(IVec3::ZERO);
        let end = (local + radius + 1.).ceil().as_ivec3().min(self.dim);
        let mut n = 0;
        for y in min.y..end.y {
            for z in min.z..end.z {
                for x in min.x..end.x {
                    let p = ivec3(x, y, z);
                    let i = self.index(p);
                    let d = (p.as_vec3() + 0.5).distance_squared(local);
                    let r = radius + (noise(i as u32) - 0.5) * 0.66;
                    if d <= r * r && self.cells[i] != 0 {
                        cut[i] = std::mem::take(&mut self.cells[i]);
                        n += 1;
                    }
                }
            }
        }
        if n == 0 {
            return Fracture::default();
        }
        let lost = self.detach_unsupported();
        let unsupported = lost.iter().filter(|&&v| v != 0).count();
        let edge = ((n as f32 / 80.).cbrt().ceil() as i32).clamp(1, 5);
        let panel = ((unsupported as f32 / 120.).cbrt().ceil() as i32).clamp(3, 22);
        Fracture {
            hit: self.partition(cut, edge),
            dropped: self.partition(lost, panel),
        }
    }

    pub fn anchored_boxes(&self) -> Vec<BlockBox> {
        self.partition(self.cells.clone(), self.dim.max_element())
    }

    // Maximal occupied runs, grown along the horizontal plane first. The cap
    // controls fracture granularity, never the number of visible masonry units.
    fn partition(&self, mut cells: Vec<u8>, cap: i32) -> Vec<BlockBox> {
        let mut boxes = Vec::new();
        let width = self.dim.x;
        let plane = width * self.dim.z;
        for i in 0..cells.len() {
            if cells[i] == 0 {
                continue;
            }
            let k = i as i32;
            let p = ivec3(k % width, k / plane, k % plane / width);
            let mut size = IVec3::ONE;
            let max = (self.dim - p).min(IVec3::splat(cap));
            while size.x < max.x && cells[i + size.x as usize] != 0 {
                size.x += 1;
            }
            let row = |y: i32, z: i32| {
                let start = i + (y * plane + z * width) as usize;
                start..start + size.x as usize
            };
            while size.z < max.z && !cells[row(0, size.z)].contains(&0) {
                size.z += 1;
            }
            while size.y < max.y && (0..size.z).all(|z| !cells[row(size.y, z)].contains(&0)) {
                size.y += 1;
            }
            for y in 0..size.y {
                for z in 0..size.z {
                    cells[row(y, z)].fill(0);
                }
            }
            boxes.push(BlockBox { min: p, size });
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
