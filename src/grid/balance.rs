//! Structural stability check for damaged courses. Each independent building
//! footprint (`zone`) is checked on its own so an intact neighbor never masks
//! a failed support. Compare a damaged layer against both its undamaged layout
//! and the actual surviving mass above it: an intentionally narrow intact stem
//! or a solidly grounded remnant stays standing, while an overhanging top,
//! pinched hourglass neck or thin sliver topples in the direction of the gap.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Course {
    cells: usize,
    x: usize,
    z: usize,
    min_x: u16,
    max_x: u16,
    min_z: u16,
    max_z: u16,
}

impl Default for Course {
    fn default() -> Self {
        Self {
            cells: 0,
            x: 0,
            z: 0,
            min_x: u16::MAX,
            max_x: 0,
            min_z: u16::MAX,
            max_z: 0,
        }
    }
}

impl Course {
    fn add(&mut self, x: usize, z: usize, w: usize, d: usize) {
        let area = w * d;
        if area == 0 {
            return;
        }
        self.cells += area;
        // Doubled coordinates keep even-sized groups exact.
        self.x += (2 * x + w) * area;
        self.z += (2 * z + d) * area;
        self.min_x = self.min_x.min(x as u16);
        self.max_x = self.max_x.max((x + w - 1) as u16);
        self.min_z = self.min_z.min(z as u16);
        self.max_z = self.max_z.max((z + d - 1) as u16);
    }

    fn center(self) -> Vec3 {
        vec3(self.x as f32, 0., self.z as f32) / (2. * self.cells as f32)
    }

    fn span_x(self) -> f32 {
        if self.cells == 0 {
            0.
        } else {
            (self.max_x - self.min_x + 1) as f32
        }
    }

    fn span_z(self) -> f32 {
        if self.cells == 0 {
            0.
        } else {
            (self.max_z - self.min_z + 1) as f32
        }
    }
}

impl Grid {
    pub(super) fn remember_courses(&mut self, boxes: &[BlockBox], offset: IVec3) {
        if !self.courses.is_empty() {
            return;
        }
        let height = self.dim.y as usize;
        let zone_count = self.zones.len();
        self.courses = vec![Course::default(); height * zone_count];
        for b in boxes {
            let p = b.min - offset;
            let bx0 = p.x as usize;
            let bx1 = (p.x + b.size.x) as usize;
            let bz0 = p.z as usize;
            let bz1 = (p.z + b.size.z) as usize;
            for (s, &[zx0, zx1, zz0, zz1]) in self.zones.iter().enumerate() {
                let x = bx0.max(zx0);
                let end_x = bx1.min(zx1);
                let z = bz0.max(zz0);
                let end_z = bz1.min(zz1);
                if x < end_x && z < end_z {
                    for y in p.y..p.y + b.size.y {
                        self.courses[s * height + y as usize].add(x, z, end_x - x, end_z - z);
                    }
                }
            }
        }
    }

    fn sample_above(&self, y_start: usize, zone: [usize; 4]) -> (Course, usize) {
        let w = self.dim.x as usize;
        let h = self.dim.y as usize;
        let plane = w * self.dim.z as usize;
        let [x0, x1, z0, z1] = zone;
        let mut above = Course::default();
        let mut layers = 0usize;
        if y_start >= h {
            return (above, layers);
        }
        let step = ((h - y_start) / 64).max(1);
        let mut yy = y_start;
        while yy < h {
            let base = yy * plane;
            let mut any = false;
            for z in z0..z1 {
                let row = base + z * w;
                for (dx, &v) in self.cells[row + x0..row + x1].iter().enumerate() {
                    if v != 0 {
                        above.add(x0 + dx, z, 1, 1);
                        any = true;
                    }
                }
            }
            if any {
                layers += 1;
            }
            yy += step;
        }
        (above, layers)
    }

    pub(super) fn release_overhangs(
        &mut self,
        cut: &[(usize, u8)],
        extra_y: Option<(usize, usize)>,
        mut emit: impl FnMut(usize, u8),
    ) -> (Vec3, Option<Vec3>) {
        let w = self.dim.x as usize;
        let h = self.dim.y as usize;
        let plane = w * self.dim.z as usize;
        let mut lean = Vec3::ZERO;
        let mut pivot_sum = Vec3::ZERO;
        let mut pivot_count = 0usize;
        let zone_count = self.zones.len();
        for s in 0..zone_count {
            let [x0, x1, z0, z1] = self.zones[s];
            let mut first = h;
            let mut last = 0;
            for &(i, _) in cut {
                let row = i % plane;
                let x = row % w;
                let z = row / w;
                if (x0..x1).contains(&x) && (z0..z1).contains(&z) {
                    let y = i / plane;
                    first = first.min(y);
                    last = last.max(y);
                }
            }
            if first == h {
                continue;
            }
            if let Some((ey0, ey1)) = extra_y {
                first = first.min(ey0);
                last = last.max(ey1).min(h.saturating_sub(1));
            }
            for y in first..=last {
                let original = self.courses[s * h + y];
                if original.cells == 0 || y + 1 >= h {
                    continue;
                }
                let mut remaining = Course::default();
                let base = y * plane;
                for z in z0..z1 {
                    let row = base + z * w;
                    for (dx, &v) in self.cells[row + x0..row + x1].iter().enumerate() {
                        if v != 0 {
                            remaining.add(x0 + dx, z, 1, 1);
                        }
                    }
                }
                // Undamaged or mostly intact courses stay grounded.
                if remaining.cells == original.cells || remaining.cells * 10 > original.cells * 7 {
                    continue;
                }
                let (above, above_layers) = self.sample_above(y + 1, [x0, x1, z0, z1]);
                if above.cells == 0 || above_layers == 0 {
                    continue;
                }
                let above_com = above.center();
                let above_avg = above.cells as f32 / above_layers as f32;
                let above_w = above.span_x().max(1.);
                let above_d = above.span_z().max(1.);
                let orig_w = original.span_x();
                let orig_d = original.span_z();

                let (unstable, shift) = if remaining.cells == 0 {
                    (true, Vec3::ZERO)
                } else {
                    let rem_center = remaining.center();
                    let rem_w = remaining.span_x();
                    let rem_d = remaining.span_z();
                    let shift = above_com - rem_center;
                    // 1. Center of mass of the surviving upper structure hangs
                    //    outside the remaining support footprint at layer y.
                    let overhanging = above_com.x < remaining.min_x as f32
                        || above_com.x > (remaining.max_x + 1) as f32
                        || above_com.z < remaining.min_z as f32
                        || above_com.z > (remaining.max_z + 1) as f32;
                    // 2. Severely off-center support carrying <= 60% cross-section.
                    let asymmetric = remaining.cells * 5 <= original.cells * 3
                        && (shift.x.abs() * 6. > above_w || shift.z.abs() * 6. > above_d);
                    // 3. Pinched hourglass neck (< 1/3 area) under a much wider top.
                    let pinched = remaining.cells * 3 < original.cells
                        && (remaining.cells as f32) < above_avg * 0.65;
                    // 4. Thin vertical blade/sliver (< 1/3 thickness) under a wider top.
                    let blade = remaining.cells * 2 <= original.cells
                        && ((orig_w >= 6. && rem_w * 3. < orig_w && rem_w < above_w * 0.55)
                            || (orig_d >= 6. && rem_d * 3. < orig_d && rem_d < above_d * 0.55));
                    (overhanging || asymmetric || pinched || blade, shift)
                };
                if !unstable {
                    continue;
                }
                let mut released = false;
                for yy in y + 1..h {
                    let base_y = yy * plane;
                    for z in z0..z1 {
                        let row = base_y + z * w;
                        for (dx, kind) in self.cells[row + x0..row + x1].iter_mut().enumerate() {
                            if *kind != 0 {
                                emit(row + x0 + dx, std::mem::take(kind));
                                released = true;
                            }
                        }
                    }
                }
                if released {
                    lean += shift.normalize_or_zero();
                    let hinge = if remaining.cells > 0 {
                        remaining.center()
                    } else {
                        above_com
                    };
                    pivot_sum += vec3(hinge.x, y as f32 + 0.5, hinge.z);
                    pivot_count += 1;
                }
                break;
            }
        }
        let pivot = (pivot_count > 0).then(|| pivot_sum / pivot_count as f32);
        (lean.normalize_or_zero(), pivot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn toy() -> Grid {
        let mut g = Grid::new(ivec3(27, 34, 7), 40);
        for x in [1, 7, 13, 19, 25] {
            g.fill([x, 0, 3], [1, 10, 1], 2);
        }
        g.fill([0, 10, 0], [27, 24, 7], 1);
        g
    }
    #[test]
    fn a_sliver_is_not_a_permanent_anchor() {
        for fine in [false, true] {
            let mut g = toy();
            let scale = if fine {
                g = g.refined();
                2.
            } else {
                1.
            };
            let total = g.count();
            let mut released = 0;
            let mut leaned = false;
            for x in [1, 7, 13, 19] {
                let p = g.origin + vec3(x as f32 + 0.5, 5.5, 3.5) * scale;
                let cut = g.fracture(p, 1.2 * scale);
                released += cut
                    .hit
                    .iter()
                    .chain(&cut.dropped)
                    .map(|b| b.count())
                    .sum::<usize>();
                leaned |= cut.lean.x < -0.5;
                assert_eq!(g.count() + released, total);
            }
            assert!(leaned);
            assert!(g.count() < total / 10);
        }
    }
    #[test]
    fn intact_and_balanced_survivors_are_not_penalized() {
        let mut g = toy();
        for x in [7, 19, 13] {
            g.fracture(g.origin + vec3(x as f32 + 0.5, 5.5, 3.5), 1.2);
        }
        assert!(g.count() > 4400);
        let mut top = Grid::new(ivec3(11, 12, 11), 50);
        top.fill([5, 0, 5], [1, 7, 1], 1);
        top.fill([0, 7, 0], [11, 5, 11], 1);
        let chip = top.fracture(top.origin + vec3(0.5, 9.5, 0.5), 1.1);
        assert!(chip.dropped.is_empty());
    }
    #[test]
    fn skyline_skinny_tower_collapses_independently_of_intact_neighbor() {
        let mut g = Scene::Skyline.build();
        // Lot 0 holds a wide tower [3..40, 5..35] and a skinny tower [48..59, 32..44].
        // Cutting most of the way through the skinny tower must topple its upper
        // half even though the huge neighbor in the same lot is untouched.
        let before_wide: usize = (0..301)
            .flat_map(|y| (5..35).flat_map(move |z| (3..40).map(move |x| (x, y, z))))
            .filter(|&(x, y, z)| g.get(ivec3(x, y, z)) != 0)
            .count();
        let before_skinny: usize = (0..357)
            .flat_map(|y| (32..44).flat_map(move |z| (48..59).map(move |x| (x, y, z))))
            .filter(|&(x, y, z)| g.get(ivec3(x, y, z)) != 0)
            .count();
        // Bite from the right side of the skinny tower at y = 80, leaving only a thin sliver on x = 48..50.
        let target = g.origin + vec3(56., 80., 38.);
        let cut = g.fracture(target, 7.5);
        assert!(
            !cut.dropped.is_empty(),
            "skinny tower upper section did not collapse"
        );
        let after_wide: usize = (0..301)
            .flat_map(|y| (5..35).flat_map(move |z| (3..40).map(move |x| (x, y, z))))
            .filter(|&(x, y, z)| g.get(ivec3(x, y, z)) != 0)
            .count();
        let after_skinny: usize = (0..357)
            .flat_map(|y| (32..44).flat_map(move |z| (48..59).map(move |x| (x, y, z))))
            .filter(|&(x, y, z)| g.get(ivec3(x, y, z)) != 0)
            .count();
        assert_eq!(after_wide, before_wide, "neighboring tower was disturbed");
        assert!(
            after_skinny < before_skinny / 2,
            "skinny tower stayed standing: {after_skinny} / {before_skinny}"
        );
    }
    #[test]
    fn hourglass_pinch_on_a_standalone_tower_collapses() {
        let mut g = Grid::new(ivec3(16, 80, 16), 20);
        g.fill([0, 0, 0], [16, 80, 16], 1);
        let total = g.count();
        // Carve symmetrically from both left and right at y = 25, leaving a narrow centered blade.
        g.fracture(g.origin + vec3(2., 25., 8.), 6.5);
        g.fracture(g.origin + vec3(14., 25., 8.), 6.5);
        assert!(
            g.count() < total / 2,
            "pinched tower stayed standing: {} / {total}",
            g.count()
        );
    }
}
