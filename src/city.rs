//! Game scenery only. No bodies, collision map, or damage model.
use glam::{vec3, Vec3};

pub const SIZE: Vec3 = vec3(1140., 680., 846.);
#[derive(Clone, Copy)]
pub struct BuildingPart {
    pub center: Vec3,
    pub size: Vec3,
    pub finish: u8,
}

fn sample(row: i32, col: i32, n: u32) -> f32 {
    let mut x = (row as u32).wrapping_mul(0x6ed9_eba1)
        ^ (col as u32).wrapping_mul(0x9e37_79b9)
        ^ n.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    (x & 0xffff) as f32 / 65535.
}

// Fictional landmarks use combined lots. Keep ordinary buildings
// outside the extended footprints so the forms never overlap.
const LANDMARKS: [(i32, i32, f32, f32, f32, u8); 9] = [
    (-1, -2, 650., 22., 23., 0),
    (1, -5, 540., 18., 25., 1),
    (-4, -5, 552., 77., 64., 2),
    (1, -8, 511., 73., 64., 3),
    (-3, 5, 531., 24., 21., 0),
    (0, 5, 596., 83., 66., 1),
    (4, 6, 481., 72., 63., 3),
    (4, -4, 442., 54., 46., 2),
    (-5, 7, 420., 21., 24., 2),
];

pub fn blocks(out: &mut Vec<BuildingPart>) -> usize {
    out.clear();
    let mut count = 0;
    for row in -7..=7 {
        for col in -9..=8 {
            let x = col as f32 * 61. + 28.;
            let z = row as f32 * 56.;
            let river = 78. + 0.22 * z;
            let landmark = LANDMARKS
                .iter()
                .find(|&&(r, c, _, _, _, _)| r == row && c == col);
            if landmark.is_none() {
                let occupied = LANDMARKS.iter().any(|&(r, c, _, w, d, _)| {
                    ((col - c) as f32 * 61.).abs() < (w + 50.) * 0.5
                        && ((row - r) as f32 * 56.).abs() < (d + 50.) * 0.5
                });
                if occupied || (x - river).abs() < 70. || sample(row, col, 9) < 0.12 {
                    continue;
                }
            }
            let near_core = ((-0.004 * x).abs() + (0.003 * z).abs()).min(3.);
            let height = 14. + 210. * sample(row, col, 2).powi(3) * (-near_core * 0.62).exp();
            let (width, depth) = (
                19. + sample(row, col, 3) * 20.,
                20. + sample(row, col, 5) * 19.,
            );
            let (h, w, d, finish) = landmark.map_or(
                (height, width, depth, (sample(row, col, 7) * 3.999) as u8),
                |&(_, _, h, w, d, f)| (h, w, d, f),
            );
            count += 1;
            let mut volume = |bottom: f32, height: f32, w: f32, d: f32, finish| {
                out.push(BuildingPart {
                    center: vec3(x, bottom + height * 0.5, z),
                    size: vec3(w, height, d),
                    finish,
                });
            };
            volume(0., 3.5, w + 7., d + 5., 4);
            if h >= 180. {
                volume(3.5, h * 0.72 - 3.5, w, d, finish);
                volume(h * 0.72, h * 0.22, w * 0.79, d * 0.85, finish);
                volume(h * 0.94, h * 0.06, w * 0.55, d * 0.62, finish);
                if h > 400. {
                    volume(h, 12., 1.2, 1.2, 3);
                }
            } else {
                volume(3.5, h - 3.5, w, d, finish);
                if h > 38. {
                    volume(h, 3.6, w * 0.63, d * 0.63, 3);
                }
            }
        }
    }
    // The crossings are a separate architectural detail, not buildings.
    for z in [-252., 28., 252.] {
        let x = 78. + 0.22 * z;
        out.push(BuildingPart {
            center: vec3(x, 2.4, z),
            size: vec3(148., 3.4, 10.),
            finish: 4,
        });
        for side in [-1., 1.] {
            out.push(BuildingPart {
                center: vec3(x, 5.5, z + side * 4.8),
                size: vec3(148., 1.55, 0.42),
                finish: 3,
            });
            out.push(BuildingPart {
                center: vec3(x + side * 32., 1.5, z),
                size: vec3(3.5, 3., 5.8),
                finish: 4,
            });
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skyline_has_dense_and_varied_nonintersecting_lots_within_a_small_render_budget() {
        let mut parts = Vec::new();
        let lots = blocks(&mut parts);
        assert!(lots >= 180);
        assert!(parts.len() < 780);
        assert!(parts.iter().any(|p| p.size.y > 365. && p.size.x < 24.));
        assert!(
            parts
                .iter()
                .filter(|p| p.size.y >= 340. && p.size.x >= 70. && p.size.z >= 60.)
                .count()
                >= 4
        );
        assert!(parts.iter().any(|p| p.size.y < 14. && p.size.x > 22.));
        for p in &parts {
            assert!(p.center.x.abs() + p.size.x * 0.5 <= SIZE.x * 0.5);
            assert!(p.center.z.abs() + p.size.z * 0.5 <= SIZE.z * 0.5);
            assert!(p.center.y + p.size.y * 0.5 <= SIZE.y);
            assert!(p.center.y - p.size.y * 0.5 >= -0.001);
        }
    }
}
