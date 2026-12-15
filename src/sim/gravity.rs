//! A self-contained tabletop. All tiles are independent dynamic bodies.
//! Only the floor and the two chute assemblies are fixed. Once the arrangement is
//! released, support, transfer of motion and rest come from contacts alone.
use super::{game_vec, na_vec, workers, DT};
use glam::{vec3, Quat, Vec3};
use rapier3d::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    Spiral,
    Balance,
    Cascade,
}

impl Arrangement {
    pub const ALL: [Self; 3] = [Self::Spiral, Self::Balance, Self::Cascade];

    pub fn name(self) -> &'static str {
        match self {
            Self::Spiral => "Dominoes",
            Self::Balance => "Seesaw",
            Self::Cascade => "Cascade",
        }
    }

    pub fn dimensions(self) -> Vec3 {
        match self {
            Self::Spiral => vec3(34., 4., 34.),
            Self::Balance => vec3(29., 14., 12.),
            Self::Cascade => vec3(28., 22., 14.),
        }
    }
}

#[derive(Clone, Copy)]
struct Pose {
    center: Vec3,
    rotation: Quat,
}

struct Tile {
    handle: RigidBodyHandle,
    size: Vec3,
    color: usize,
}

pub struct Table {
    pub arrangement: Arrangement,
    tiles: Vec<Tile>,
    pipeline: PhysicsPipeline,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    islands: IslandManager,
    broad: DefaultBroadPhase,
    narrow: NarrowPhase,
    impulses: ImpulseJointSet,
    joints: MultibodyJointSet,
    ccd: CCDSolver,
    frames: Vec<Box<[Pose]>>,
    cursor: usize,
    stopped: bool,
}

impl Table {
    // At most 24 s × 90 Hz × 96 tiles × 28 B, below 6 MiB for the
    // current arrangements. Scrubbing never changes the contact state.
    const MAX_TICKS: usize = 24 * 90;

    pub fn new(arrangement: Arrangement) -> Self {
        let mut me = Self {
            arrangement,
            tiles: vec![],
            pipeline: PhysicsPipeline::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            islands: IslandManager::new(),
            broad: DefaultBroadPhase::new(),
            narrow: NarrowPhase::new(),
            impulses: ImpulseJointSet::new(),
            joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            frames: vec![],
            cursor: 0,
            stopped: false,
        };
        me.colliders.insert(
            ColliderBuilder::halfspace(Vector::y_axis())
                .friction(0.63)
                .build(),
        );
        match arrangement {
            Arrangement::Spiral => me.spiral(),
            Arrangement::Balance => me.seesaw(),
            Arrangement::Cascade => me.cascade(),
        }
        me.record();
        me
    }

    fn tile(&mut self, center: Vec3, size: Vec3, q: Quat, color: usize, movable: bool) {
        let builder = if movable {
            RigidBodyBuilder::dynamic()
        } else {
            RigidBodyBuilder::fixed()
        };
        let body = builder
            .translation(na_vec(center))
            .rotation(na_vec(q.to_scaled_axis()));
        let h = self.bodies.insert(body.build());
        let half = size * 0.5;
        let collider = ColliderBuilder::cuboid(half.x, half.y, half.z)
            .friction(0.55)
            .restitution(0.055);
        self.colliders
            .insert_with_parent(collider.build(), h, &mut self.bodies);
        self.tiles.push(Tile {
            handle: h,
            color,
            size,
        });
    }

    fn spiral(&mut self) {
        // Nearly even arc spacing, with each wide face normal to the
        // tangent. Only the *first* tile starts inclined past balance.
        let pitch = 5.3 / TAU;
        let mut angle = 0_f32;
        while angle < TAU * 2.28 {
            let r = 4.6 + angle * pitch;
            let (s, c) = angle.sin_cos();
            let tangent = vec3(pitch * c - r * s, 0., pitch * s + r * c).normalize();
            let yaw = (-tangent.z).atan2(tangent.x);
            let tilt = if self.tiles.is_empty() { 0.27_f32 } else { 0. };
            let size = vec3(0.54, 3.6, 1.85);
            let y = (size.y * tilt.cos() + size.x * tilt.sin()) * 0.5 + 0.001;
            let q = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(-tilt);
            let band = (self.tiles.len() / 8) % 3;
            self.tile(vec3(r * c, y, r * s), size, q, band, true);
            angle += 1.82 / (r * r + pitch * pitch).sqrt();
        }
    }

    fn seesaw(&mut self) {
        // Everything here is loose, even the block under the plank.
        // Two equal stacks balance until the single raised tile lands.
        self.tile(
            vec3(0., 1.2, 0.),
            vec3(1.3, 2.4, 4.4),
            Quat::IDENTITY,
            1,
            true,
        );
        self.tile(
            vec3(0., 2.8, 0.),
            vec3(22., 0.8, 5.),
            Quat::IDENTITY,
            2,
            true,
        );
        for side in [-1., 1.] {
            for layer in 0..7 {
                let q = Quat::from_rotation_y((layer % 2) as f32 * FRAC_PI_2);
                for i in -1..=1 {
                    let offset = q * vec3(i as f32 * 1.23, 0., 0.);
                    self.tile(
                        vec3(7.9 * side, 3.7 + layer as f32, 0.) + offset,
                        vec3(1.2, 1., 3.66),
                        q,
                        layer % 2,
                        true,
                    );
                }
            }
        }
        self.tile(
            vec3(-7.9, 13., 0.),
            vec3(3.6, 1.7, 3.6),
            Quat::IDENTITY,
            2,
            true,
        );
    }

    fn cascade(&mut self) {
        // The ramp stands are visible from below and part of the play
        // surface. Loose cubes can roll under a chute, not through a stand.
        let slope = 0.59_f32;
        for side in [-1., 1.] {
            for x in [4.2, 10.] {
                let height = 5.3 + (x - 7.) * slope.tan() - 0.325 / slope.cos();
                for z in [-4., 4.] {
                    self.tile(
                        vec3(side * x, height * 0.5, z),
                        vec3(0.53, height, 0.53),
                        Quat::IDENTITY,
                        1,
                        false,
                    );
                }
            }
            self.tile(
                vec3(7. * side, 5.3, 0.),
                vec3(11., 0.65, 10.),
                Quat::from_rotation_z(side * slope),
                1,
                false,
            );
        }
        for level in 0..6 {
            for col in 0..4 {
                for row in 0..3 {
                    let i = level * 12 + col * 3 + row;
                    let p = vec3(
                        (col as f32 - 1.5) * 5.4,
                        10. + level as f32 * 2.28,
                        (row as f32 - 1.) * 2.51,
                    );
                    let q = Quat::from_rotation_y(i as f32 * 0.53)
                        * Quat::from_rotation_z(i as f32 * 0.09);
                    self.tile(p, vec3(1.4, 1.48, 1.42), q, (col + row + level) % 3, true);
                }
            }
        }
    }

    fn record(&mut self) {
        self.frames.push(
            self.tiles
                .iter()
                .map(|tile| {
                    let b = &self.bodies[tile.handle];
                    let q = b.rotation().quaternion();
                    Pose {
                        center: game_vec(b.translation()),
                        rotation: Quat::from_xyzw(q.i, q.j, q.k, q.w),
                    }
                })
                .collect(),
        );
    }

    fn integrate(&mut self) {
        let parameters = IntegrationParameters {
            dt: DT * 0.5,
            num_solver_iterations: std::num::NonZeroUsize::new(6).unwrap(),
            ..IntegrationParameters::default()
        };
        for _ in 0..2 {
            self.pipeline.step(
                &Vector::new(0., -32., 0.),
                &parameters,
                &mut self.islands,
                &mut self.broad,
                &mut self.narrow,
                &mut self.bodies,
                &mut self.colliders,
                &mut self.impulses,
                &mut self.joints,
                &mut self.ccd,
                None,
                &(),
                &(),
            );
        }
    }

    pub fn advance(&mut self) {
        if self.at_end() {
            return;
        }
        if self.cursor == self.last() {
            workers::run(|| self.integrate());
            self.record();
            self.stopped = self.last() >= Self::MAX_TICKS
                || self
                    .bodies
                    .iter()
                    .all(|(_, b)| !b.is_dynamic() || b.is_sleeping());
        }
        self.cursor += 1;
    }

    pub fn seek(&mut self, tick: usize) {
        self.cursor = tick.min(self.last());
    }
    pub fn tick(&self) -> usize {
        self.cursor
    }
    pub fn last(&self) -> usize {
        self.frames.len() - 1
    }
    pub fn at_end(&self) -> bool {
        self.stopped && self.cursor == self.last()
    }

    pub fn visit(&self, phase: f32, mut f: impl FnMut(Vec3, Vec3, Quat, usize)) {
        let prev = &self.frames[self.cursor.saturating_sub(1)];
        let curr = &self.frames[self.cursor];
        for ((tile, a), b) in self.tiles.iter().zip(prev).zip(curr) {
            f(
                a.center.lerp(b.center, phase),
                tile.size,
                a.rotation.lerp(b.rotation, phase),
                tile.color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_balanced_plank_stays_level_before_the_extra_tile_lands() {
        let mut t = Table::new(Arrangement::Balance);
        let y = t.frames[0].last().unwrap().center.y;
        for _ in 0..18 {
            t.advance();
        }
        let frame = &t.frames[18];
        let distance = y - frame.last().unwrap().center.y;
        assert!((distance - 0.64).abs() < 0.025, "free fall: {distance}");
        assert!((frame[1].center.y - 2.8).abs() < 0.025);
        assert!(frame[1].rotation.abs_diff_eq(Quat::IDENTITY, 0.01));
        for _ in 0..110 {
            t.advance();
        }
        // Contact onset can differ by a few substeps on different SIMD hosts.
        assert!(t.frames[45..].iter().any(|f| f[1].rotation.z > 0.05));
    }

    #[test]
    fn complete_chain_and_stable_rest() {
        for arrangement in Arrangement::ALL {
            let mut t = Table::new(arrangement);
            assert!(t.tiles.len() <= 96);
            for _ in 0..Table::MAX_TICKS {
                t.advance();
                if t.at_end() {
                    break;
                }
            }
            let final_frame = &t.frames[t.tick()];
            let fallen = final_frame
                .iter()
                .filter(|p| (p.rotation * Vec3::Y).y < 0.75)
                .count();
            eprintln!(
                "{:?}: {} tiles, {} ticks, {fallen} tilted",
                arrangement,
                t.tiles.len(),
                t.tick()
            );
            assert!(t.at_end());
            assert!(
                t.last() < Table::MAX_TICKS,
                "{arrangement:?} failed to sleep"
            );
            if arrangement == Arrangement::Spiral {
                assert!(fallen >= t.tiles.len() - 2);
            }
            for p in final_frame {
                assert!(p.center.is_finite() && p.rotation.is_normalized() && p.center.y > 0.);
            }
            let end = t.tick();
            t.advance();
            assert_eq!(end, t.tick());
        }
    }

    #[test]
    fn rewind_is_lossless_and_never_recomputes_history() {
        let mut t = Table::new(Arrangement::Cascade);
        for _ in 0..45 {
            t.advance();
        }
        let mut expected = vec![];
        t.visit(1., |p, s, q, c| expected.push((p, s, q, c)));
        t.seek(0);
        for _ in 0..45 {
            t.advance();
        }
        let mut actual = vec![];
        t.visit(1., |p, s, q, c| actual.push((p, s, q, c)));
        assert_eq!(actual, expected);
        assert_eq!(t.last(), 45);
        t.seek(usize::MAX);
        assert_eq!(t.tick(), 45);
    }
}
