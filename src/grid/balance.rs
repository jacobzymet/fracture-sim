//! An arcade stability check for a damaged course. A single remaining
//! sideways path should not pin a whole floating stack indefinitely.
//! Compare a course only with its own undamaged layout: the narrow neck
//! of an intact mobile, for example, is not a failed connection.
use super::*;

#[derive(Default, Clone, Copy)]
pub(super) struct Course {
    cells: usize,
    x: usize,
    z: usize,
}

impl Course {
    fn add(&mut self, x: usize, z: usize, w: usize, d: usize) {
        let area = w * d;
        self.cells += area;
        // Doubled coordinates keep even-sized groups exact.
        self.x += (2 * x + w) * area;
        self.z += (2 * z + d) * area;
    }
    fn center(self) -> Vec3 {
        vec3(self.x as f32, 0., self.z as f32) / (2. * self.cells as f32)
    }
}

impl Grid {
    pub(super) fn remember_courses(&mut self, boxes: &[BlockBox], offset: IVec3) {
        if !self.courses.is_empty() {
            return;
        }
        let height = self.dim.y as usize;
        self.courses = vec![Course::default(); height * self.sections];
        let width = self.dim.x as usize;
        for b in boxes {
            let p = b.min - offset;
            for s in 0..self.sections {
                let x = (p.x as usize).max(s * width / self.sections);
                let end = ((p.x + b.size.x) as usize).min((s + 1) * width / self.sections);
                if x < end {
                    for y in p.y..p.y + b.size.y {
                        self.courses[s * height + y as usize].add(
                            x,
                            p.z as usize,
                            end - x,
                            b.size.z as usize,
                        );
                    }
                }
            }
        }
    }

    pub(super) fn release_overhangs(
        &mut self,
        cut: &[(usize, u8)],
        mut emit: impl FnMut(usize, u8),
    ) -> Vec3 {
        let w = self.dim.x as usize;
        let h = self.dim.y as usize;
        let d = self.dim.z as usize;
        let plane = w * d;
        let mut lean = Vec3::ZERO;
        for s in 0..self.sections {
            let left = s * w / self.sections;
            let right = (s + 1) * w / self.sections;
            let mut first = h;
            let mut last = 0;
            for &(i, _) in cut {
                if (left..right).contains(&(i % w)) {
                    first = first.min(i / plane);
                    last = last.max(i / plane);
                }
            }
            for y in first..=last {
                let original = self.courses[s * h + y];
                if original.cells == 0 {
                    continue;
                }
                let mut remaining = Course::default();
                for z in 0..d {
                    let a = y * plane + z * w;
                    for (offset, &v) in self.cells[a + left..a + right].iter().enumerate() {
                        if v != 0 {
                            remaining.add(left + offset, z, 1, 1);
                        }
                    }
                }
                if remaining.cells * 2 > original.cells {
                    continue;
                }
                let shift = if remaining.cells == 0 {
                    Vec3::ZERO
                } else {
                    original.center() - remaining.center()
                };
                // Two game thresholds: a few isolated bonds, or a remnant
                // concentrated on one side. No material constants or units.
                let asymmetric =
                    shift.x.abs() * 7. > (right - left) as f32 || shift.z.abs() * 7. > d as f32;
                if remaining.cells * 4 > original.cells && !asymmetric {
                    continue;
                }
                let mut released = false;
                for row in ((y + 1) * plane..self.cells.len()).step_by(w) {
                    for (i, kind) in self.cells[row + left..row + right].iter_mut().enumerate() {
                        if *kind != 0 {
                            emit(row + left + i, std::mem::take(kind));
                            released = true;
                        }
                    }
                }
                if released {
                    lean += shift.normalize_or_zero();
                }
                break;
            }
        }
        lean.normalize_or_zero()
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
}
