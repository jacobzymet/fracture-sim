//! A self-contained tabletop. All tiles are independent dynamic bodies.
//! Only the floor and the two chute assemblies are fixed. Once the arrangement is
//! released, support, transfer of motion and rest come from contacts alone.
use super::{game_vec, loose_block, na_vec, SoundEvent, SoundKind, DT};
use glam::{vec3, Quat, Vec3};
use rapier3d::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    Spiral,
    Balance,
    Cascade,
    Ballast,
    Drop,
}

impl Arrangement {
    pub const ALL: [Self; 5] = [
        Self::Spiral,
        Self::Balance,
        Self::Cascade,
        Self::Ballast,
        Self::Drop,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Spiral => "Dominoes",
            Self::Balance => "Seesaw",
            Self::Cascade => "Cascade",
            Self::Ballast => "Ballast",
            Self::Drop => "Drop",
        }
    }

    pub fn dimensions(self) -> Vec3 {
        match self {
            Self::Spiral => vec3(34., 4., 34.),
            Self::Balance => vec3(29., 14., 12.),
            Self::Cascade => vec3(28., 22., 14.),
            Self::Ballast => vec3(20., 7.7, 8.),
            Self::Drop => vec3(23., 12., 10.),
        }
    }
}

#[derive(Clone, Copy)]
struct Pose {
    center: Vec3,
    rotation: [f32; 4],
}

impl Pose {
    fn rotation(self) -> Quat {
        Quat::from_array(self.rotation)
    }
}

struct Tile {
    size: Vec3,
    color: usize,
    local: Vec3,
    pose: usize,
}

struct Body {
    handle: RigidBodyHandle,
    local_com: Vec3,
    last_vel: Vec3,
    size: f32,
    cooldown: u8,
}

#[derive(Clone, Copy)]
struct Part {
    center: Vec3,
    size: Vec3,
    density: f32,
    color: usize,
}

static TABLE_SOLVER: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();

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
    // Packed, contiguous frame storage; fixed pieces do not take up history.
    actors: Vec<Body>,
    fixtures: Vec<(Pose, Vec3, usize)>,
    poses: Vec<Pose>,
    sounds: Vec<(usize, SoundEvent)>,
    frames: usize,
    cursor: usize,
    stopped: bool,
}

impl Table {
    // At most 24 s × 90 Hz × 96 bodies × 28 B, below 6 MiB for the
    // current arrangements. Scrubbing never changes the contact state.
    const MAX_TICKS: usize = 24 * 90;
    const DROP_SCALE: f32 = 4.;
    const EARTH_GRAVITY: f32 = 9.80665;
    const DROP_HEIGHT: f32 = 2.4;
    const SUPPORT_Y: f32 = 0.74;
    const CUBE: f32 = 1.7;

    fn empty(arrangement: Arrangement) -> Self {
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
            actors: vec![],
            fixtures: vec![],
            poses: vec![],
            sounds: vec![],
            frames: 0,
            cursor: 0,
            stopped: false,
        };
        me.colliders.insert(
            ColliderBuilder::halfspace(Vector::y_axis())
                .friction(0.63)
                .build(),
        );
        me
    }

    pub fn new(arrangement: Arrangement) -> Self {
        let mut me = Self::empty(arrangement);
        match arrangement {
            Arrangement::Spiral => me.spiral(),
            Arrangement::Balance => me.seesaw(),
            Arrangement::Cascade => me.cascade(),
            Arrangement::Ballast => me.ballast(),
            Arrangement::Drop => me.drop(),
        }
        me.poses.reserve_exact(me.actors.len() * 128);
        me.record();
        me
    }

    fn tile(&mut self, center: Vec3, size: Vec3, q: Quat, color: usize, movable: bool) {
        let builder = if movable {
            loose_block()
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
        if movable {
            let pose = self.actors.len();
            self.actors.push(Body {
                handle: h,
                local_com: Vec3::ZERO,
                last_vel: Vec3::ZERO,
                size: (size.x * size.y * size.z).cbrt(),
                cooldown: 0,
            });
            self.tiles.push(Tile {
                size,
                color,
                local: Vec3::ZERO,
                pose,
            });
        } else {
            self.fixtures.push((
                Pose {
                    center,
                    rotation: q.to_array(),
                },
                size,
                color,
            ));
        }
    }

    // A pair of identical open frames, with the same total mass and size.
    // A heavy insert at the center or off to one side is enough to change the outcome.
    fn ballast(&mut self) {
        let tilt = 0.23_f32;
        let q = Quat::from_rotation_z(-tilt);
        let y = 3. * tilt.cos() + 1.3 * tilt.sin() + 0.003;
        for (x, direction) in [(-5.5, 0.), (5.5, 1.)] {
            let h = self.bodies.insert(
                loose_block()
                    .translation(Vector::new(x, y, 0.))
                    .rotation(na_vec(q.to_scaled_axis()))
                    .build(),
            );
            let pose = self.actors.len();
            let size = vec3(2.6, 0.45, 3.);
            let wall = vec3(0.22, 5.10, 3.);
            let parts = [
                Part {
                    center: vec3(0., -2.775, 0.),
                    size,
                    density: 0.55,
                    color: 2,
                },
                Part {
                    center: vec3(0., 2.775, 0.),
                    size,
                    density: 0.55,
                    color: 2,
                },
                Part {
                    center: vec3(-1.19, 0., 0.),
                    size: wall,
                    density: 0.55,
                    color: 1,
                },
                Part {
                    center: vec3(1.19, 0., 0.),
                    size: wall,
                    density: 0.55,
                    color: 1,
                },
                Part {
                    center: vec3(0., -0.27, 0.),
                    size: vec3(2.16, 0.24, 3.),
                    density: 0.55,
                    color: 1,
                },
                Part {
                    center: vec3(direction * 0.80, 0.65, 0.),
                    size: vec3(0.54, 1.6, 2.55),
                    density: 18.,
                    color: 0,
                },
            ];
            for Part {
                center,
                size,
                density,
                color,
            } in parts
            {
                let half = size * 0.5;
                self.colliders.insert_with_parent(
                    ColliderBuilder::cuboid(half.x, half.y, half.z)
                        .translation(na_vec(center))
                        .density(density)
                        .friction(0.65)
                        .restitution(0.035)
                        .build(),
                    h,
                    &mut self.bodies,
                );
                self.tiles.push(Tile {
                    size,
                    color,
                    local: center,
                    pose,
                });
            }
            let body = &mut self.bodies[h];
            body.recompute_mass_properties_from_colliders(&self.colliders);
            self.actors.push(Body {
                handle: h,
                local_com: game_vec(&body.local_center_of_mass().coords),
                last_vel: Vec3::ZERO,
                size: 3.2,
                cooldown: 0,
            });
        }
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

    fn drop(&mut self) {
        // Release both rigid toy blocks from rest at the same measured
        // height. Same shape, different masses. The pads affect rebound
        // only; no initial push, scripted pose, or air resistance.
        for (i, x) in [-5.6, 5.6].into_iter().enumerate() {
            let pad = vec3(9.6, Self::SUPPORT_Y, 8.6);
            let p = vec3(x, pad.y * 0.5, 0.);
            let pad_body = self
                .bodies
                .insert(RigidBodyBuilder::fixed().translation(na_vec(p)).build());
            let half = pad * 0.5;
            self.colliders.insert_with_parent(
                ColliderBuilder::cuboid(half.x, half.y, half.z)
                    .friction(0.75)
                    .restitution([0.16, 0.62][i])
                    .restitution_combine_rule(CoefficientCombineRule::Max)
                    .build(),
                pad_body,
                &mut self.bodies,
            );
            self.fixtures.push((
                Pose {
                    center: p,
                    rotation: Quat::IDENTITY.to_array(),
                },
                pad,
                [1, 2][i],
            ));
            // Low tray walls keep rolling blocks on the visible pads.
            // Their sides are far from the initial contact patch.
            for side in [-1., 1.] {
                for (at, size) in [
                    (vec3(x + side * 4.6, 1.53, 0.), vec3(0.28, 1.68, 8.6)),
                    (vec3(x, 1.53, side * 4.16), vec3(9.02, 1.68, 0.28)),
                ] {
                    self.tile(at, size, Quat::IDENTITY, 1, false);
                }
            }
            let size = Vec3::splat(Self::CUBE);
            let y = Self::SUPPORT_Y + Self::CUBE * 0.5 + Self::DROP_HEIGHT * Self::DROP_SCALE;
            let body = self
                .bodies
                .insert(loose_block().translation(Vector::new(x, y, 0.)).build());
            self.colliders.insert_with_parent(
                ColliderBuilder::cuboid(size.x * 0.5, size.y * 0.5, size.z * 0.5)
                    .density([0.54, 5.4][i])
                    .friction(0.70)
                    .restitution(0.)
                    .build(),
                body,
                &mut self.bodies,
            );
            self.actors.push(Body {
                handle: body,
                local_com: Vec3::ZERO,
                last_vel: Vec3::ZERO,
                size: Self::CUBE,
                cooldown: 0,
            });
            self.tiles.push(Tile {
                size,
                color: [0, 1][i],
                local: Vec3::ZERO,
                pose: i,
            });
        }
    }

    fn record(&mut self) {
        self.poses.extend(self.actors.iter().map(|actor| {
            let b = &self.bodies[actor.handle];
            let q = b.rotation().quaternion();
            Pose {
                center: game_vec(b.translation()),
                rotation: [q.i, q.j, q.k, q.w],
            }
        }));
        self.frames += 1;
    }
    fn frame(&self, tick: usize) -> &[Pose] {
        let width = self.actors.len();
        &self.poses[tick * width..][..width]
    }

    fn pair(&self) -> (&[Pose], &[Pose]) {
        (
            self.frame(self.cursor.saturating_sub(1)),
            self.frame(self.cursor),
        )
    }

    fn integrate(&mut self) {
        let drop = self.arrangement == Arrangement::Drop;
        let substeps = if drop { 4 } else { 2 };
        let gravity = if drop {
            Self::DROP_SCALE * Self::EARTH_GRAVITY
        } else {
            32.
        };
        let parameters = IntegrationParameters {
            dt: DT / substeps as f32,
            num_solver_iterations: std::num::NonZeroUsize::new(6).unwrap(),
            ..IntegrationParameters::default()
        };
        for _ in 0..substeps {
            self.pipeline.step(
                &Vector::new(0., -gravity, 0.),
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
        let tick = self.frames;
        let grav_dv = vec3(0., -gravity * DT, 0.);
        let mut top: [(f32, Vec3, f32, f32); 3] = [(0., Vec3::ZERO, 0., 0.); 3];
        for actor in &mut self.actors {
            let b = &self.bodies[actor.handle];
            if b.is_sleeping() {
                actor.last_vel = Vec3::ZERO;
                actor.cooldown = 0;
                continue;
            }
            actor.cooldown = actor.cooldown.saturating_sub(1);
            let vel = game_vec(b.linvel());
            let dv = (vel - (actor.last_vel + grav_dv)).length();
            if dv > 2.2 && actor.cooldown == 0 {
                let intensity = ((dv - 1.8) / 22.).clamp(0.14, 1.);
                let score = dv * actor.size.sqrt();
                if let Some(slot) = top
                    .iter_mut()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .filter(|slot| score > slot.0)
                {
                    *slot = (score, game_vec(b.translation()), intensity, actor.size);
                }
                actor.cooldown = 5;
            }
            actor.last_vel = vel;
        }
        for (score, position, intensity, size) in top {
            if score > 0. {
                self.sounds.push((
                    tick,
                    SoundEvent {
                        position,
                        kind: SoundKind::BlockHit {
                            intensity,
                            size,
                            tabletop: true,
                        },
                    },
                ));
            }
        }
    }

    pub fn advance(&mut self) {
        if self.at_end() {
            return;
        }
        if self.cursor == self.last() {
            // These small contact islands do not amortize work-stealing
            // and cross-core synchronization. Keep parallelism configured
            // independently from the main sandbox.
            TABLE_SOLVER
                .get_or_init(|| {
                    rayon::ThreadPoolBuilder::new()
                        .num_threads(1)
                        .thread_name(|_| "fracture-table".to_string())
                        .build()
                        .expect("could not start tabletop solver")
                })
                .install(|| self.integrate());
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
        self.frames - 1
    }
    pub fn at_end(&self) -> bool {
        self.stopped && self.cursor == self.last()
    }

    pub fn visit(&self, phase: f32, mut f: impl FnMut(Vec3, Vec3, Quat, usize)) {
        let (prev, curr) = self.pair();
        for &(p, size, color) in &self.fixtures {
            f(p.center, size, p.rotation(), color);
        }
        for tile in &self.tiles {
            let (a, b) = (prev[tile.pose], curr[tile.pose]);
            let q = a.rotation().lerp(b.rotation(), phase);
            f(
                a.center.lerp(b.center, phase) + q * tile.local,
                tile.size,
                q,
                tile.color,
            );
        }
    }

    pub fn centers(&self, phase: f32) -> impl Iterator<Item = Vec3> + '_ {
        let (prev, curr) = self.pair();
        self.actors
            .iter()
            .zip(prev)
            .zip(curr)
            .map(move |((actor, a), b)| {
                a.center.lerp(b.center, phase)
                    + a.rotation().lerp(b.rotation(), phase) * actor.local_com
            })
    }

    pub fn sounds_at(&self, tick: usize) -> impl Iterator<Item = SoundEvent> + '_ {
        let start = self.sounds.partition_point(|(t, _)| *t < tick);
        self.sounds[start..]
            .iter()
            .take_while(move |(t, _)| *t == tick)
            .map(|(_, e)| *e)
    }

    pub fn recorded_bytes(&self) -> usize {
        self.poses.len() * std::mem::size_of::<Pose>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falling_tiles_do_not_cross_thin_shelves_or_each_other() {
        // No initial velocity. At contact, gravity alone carries the tile
        // farther than both thicknesses combined in one integration step.
        // Vary the start height so a lucky tick boundary cannot mask a miss.
        let mut t = Table::empty(Arrangement::Cascade);
        let mut checks = Vec::new();
        for i in 0..16 {
            let x = (i as f32 - 7.5) * 3.;
            let movable = i >= 8;
            let y = if movable { 0.04 } else { 2. };
            t.tile(
                vec3(x, y, 0.),
                vec3(2., 0.08, 2.),
                Quat::IDENTITY,
                1,
                movable,
            );
            let upper = t.actors.len();
            let height = y + 28. + (i % 8) as f32 * 0.033;
            t.tile(
                vec3(x, height, 0.),
                vec3(0.55, 0.08, 0.55),
                Quat::IDENTITY,
                2,
                true,
            );
            checks.push((upper, y, movable));
        }
        t.record();
        let mut minima = [f32::INFINITY; 16];
        for _ in 0..360 {
            t.advance();
            let frame = t.frame(t.tick());
            for (i, &(upper, y, movable)) in checks.iter().enumerate() {
                let lower_y = if movable {
                    frame[upper - 1].center.y
                } else {
                    y
                };
                minima[i] = minima[i].min(frame[upper].center.y - lower_y);
            }
        }
        eprintln!("minimum vertical separation for 16 gravity drops: {minima:?}");
        for (i, &(upper, y, movable)) in checks.iter().enumerate() {
            assert!(minima[i] > 0.06, "tile {i} crossed the supporting surface");
            let frame = t.frame(t.tick());
            let below = if movable {
                frame[upper - 1].center.y
            } else {
                y
            };
            let rest = frame[upper].center.y - below;
            assert!(
                (rest - 0.08).abs() < 0.008,
                "tile {i} didn't settle: {rest}"
            );
        }
    }

    #[test]
    fn a_balanced_plank_stays_level_before_the_extra_tile_lands() {
        let mut t = Table::new(Arrangement::Balance);
        let y = t.frame(0).last().unwrap().center.y;
        for _ in 0..18 {
            t.advance();
        }
        let frame = t.frame(18);
        let distance = y - frame.last().unwrap().center.y;
        assert!((distance - 0.64).abs() < 0.025, "free fall: {distance}");
        assert!((frame[1].center.y - 2.8).abs() < 0.025);
        assert!(frame[1].rotation().abs_diff_eq(Quat::IDENTITY, 0.01));
        for _ in 0..110 {
            t.advance();
        }
        // Contact onset can differ by a few substeps on different SIMD hosts.
        assert!((45..=t.last()).any(|i| t.frame(i)[1].rotation().z > 0.05));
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
            let final_frame = t.frame(t.tick());
            let fallen = final_frame
                .iter()
                .filter(|p| (p.rotation() * Vec3::Y).y < 0.75)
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
                assert!(p.center.is_finite() && p.rotation().is_normalized() && p.center.y > 0.);
            }
            let end = t.tick();
            t.advance();
            assert_eq!(end, t.tick());
        }
    }

    #[test]
    fn ballast_shifts_support_and_inertia_without_changing_total_mass() {
        let mut t = Table::new(Arrangement::Ballast);
        let [a, b] = &t.actors[..] else {
            panic!("two frames")
        };
        assert!(a.local_com.x.abs() < 1e-5 && b.local_com.x > 0.5);
        let masses = [a, b].map(|r| &t.bodies[r.handle].mass_properties().local_mprops);
        assert!((masses[0].mass() - masses[1].mass()).abs() < 1e-4);
        let brass = 0.54 * 1.6 * 2.55 * 18.;
        let expected = 0.80 * brass
            / (brass + (2. * 2.6 * 0.45 * 3. + 2. * 0.22 * 5.1 * 3. + 2.16 * 0.24 * 3.) * 0.55);
        assert!((b.local_com.x - expected).abs() < 1e-5);
        let inertia = masses[0].principal_inertia();
        assert!(inertia.iter().all(|i| *i > 0.));
        assert!((inertia.x - inertia.z).abs() > 1.);
        for _ in 0..140 {
            t.advance();
        }
        let f = t.frame(t.tick());
        assert!(
            (f[0].rotation() * Vec3::Y).y > 0.96,
            "stable frame: {:?} at {:?}",
            f[0].rotation(),
            f[0].center
        );
        assert!(
            (f[1].rotation() * Vec3::Y).y < 0.35,
            "tips past support: {:?} at {:?}",
            f[1].rotation(),
            f[1].center
        );
        assert_eq!(std::mem::size_of::<Pose>(), 28);
        assert_eq!(
            t.recorded_bytes(),
            t.frames * 2 * std::mem::size_of::<Pose>()
        );
    }

    #[test]
    fn calibrated_drop_matches_gravity_and_bounce_before_settling() {
        let mut t = Table::new(Arrangement::Drop);
        for _ in 0..720 {
            t.advance();
        }
        let floor = Table::SUPPORT_Y + Table::CUBE * 0.5;
        assert!(t.at_end());
        let height = |step, i: usize| (t.frame(step)[i].center.y - floor) / Table::DROP_SCALE;
        let g = Table::EARTH_GRAVITY;
        let mut worst = 0_f32;
        for i in 1..=54 {
            let time = i as f32 * DT;
            let exact = Table::DROP_HEIGHT - 0.5 * g * time * time;
            worst = worst.max((height(i, 0) - exact).abs());
            assert!((height(i, 0) - height(i, 1)).abs() < 0.0001);
        }
        assert!(worst <= 0.009, "maximum trajectory error: {worst}");
        let expected_contact = (2. * Table::DROP_HEIGHT / g).sqrt();
        let contact = (1..=t.last())
            .find(|&i| height(i, 1) > height(i - 1, 1))
            .unwrap()
            - 1;
        let actual_contact = contact as f32 * DT;
        assert!((actual_contact - expected_contact).abs() < 0.015);
        let high = (contact + 1..contact + 89)
            .map(|i| height(i, 1))
            .fold(0., f32::max);
        let low = (contact + 1..contact + 89)
            .map(|i| height(i, 0))
            .fold(0., f32::max);
        eprintln!("drop: worst fall error {worst:.5} m; contact {actual_contact:.3}s vs {expected_contact:.3}s; rebound {low:.3}/{high:.3} m");
        assert!((high - 0.62_f32.powi(2) * Table::DROP_HEIGHT).abs() < 0.10);
        assert!((low - 0.16_f32.powi(2) * Table::DROP_HEIGHT).abs() < 0.035);
        assert!(
            height(t.last(), 0).abs() < 0.012 && height(t.last(), 1).abs() < 0.012,
            "at rest: {:.4}, {:.4}",
            height(t.last(), 0),
            height(t.last(), 1)
        );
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

    #[test]
    fn tabletop_records_replayable_tile_impacts() {
        let mut t = Table::new(Arrangement::Drop);
        let mut first_pass = 0;
        for _ in 0..200 {
            t.advance();
            first_pass += t.sounds_at(t.tick()).count();
        }
        assert!(first_pass > 0, "expected bounce sounds during Drop");
        t.seek(0);
        let mut replay_pass = 0;
        for _ in 0..200 {
            t.advance();
            for s in t.sounds_at(t.tick()) {
                assert!(matches!(s.kind, SoundKind::BlockHit { tabletop: true, .. }));
                replay_pass += 1;
            }
        }
        assert_eq!(replay_pass, first_pass);
    }
}
