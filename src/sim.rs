//! Fixed-step game dynamics. Rapier handles arbitrary orientations, contact,
//! friction, piles, sleeping and continuous collision detection.
//! Only the anchored lattice participates in the bond rule in grid.rs.
mod burst;
mod carried;
pub mod gravity;
mod workers;
use crate::grid::{noise, BlockBox, Grid, Scene};
pub use burst::Burst;
use glam::{vec3, Quat, Vec3};
use rapier3d::prelude::*;

pub const DT: f32 = 1. / 90.;
pub const MIN_SIZE: f32 = 0.65;
pub const MAX_SIZE: f32 = 5.5;
pub const DEFAULT_SIZE: f32 = 2.6;
// Arbitrary sandbox units throughout; the two multipliers are independent.
const BASE_SPEED: f32 = 520.;
const BASE_MASS: f32 = 160.;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub radius: f32,
    pub speed: f32,
    pub weight: f32,
}
impl Default for Sphere {
    fn default() -> Self {
        Self {
            radius: DEFAULT_SIZE,
            speed: 1.,
            weight: 1.,
        }
    }
}
impl Sphere {
    pub const SIZE: (f32, f32) = (MIN_SIZE, MAX_SIZE);
    pub const SPEED: (f32, f32) = (0.25, 2.);
    pub const WEIGHT: (f32, f32) = (0.25, 4.);
    fn checked(self) -> Option<Self> {
        if !self.radius.is_finite() || !self.speed.is_finite() || !self.weight.is_finite() {
            return None;
        }
        Some(Self {
            radius: self.radius.clamp(Self::SIZE.0, Self::SIZE.1),
            speed: self.speed.clamp(Self::SPEED.0, Self::SPEED.1),
            weight: self.weight.clamp(Self::WEIGHT.0, Self::WEIGHT.1),
        })
    }
}
const MAX_BALLS: usize = 14;
// Spend collision work on the largest moving groups. Further fragments
// continue in the persistent visual layer instead of being deleted.
pub const MAX_RUBBLE: usize = 1024;

fn na_vec(v: Vec3) -> Vector<f32> {
    Vector::new(v.x, v.y, v.z)
}

fn game_vec(v: &Vector<f32>) -> Vec3 {
    vec3(v.x, v.y, v.z)
}

// The distance a falling tile travels in a tick can exceed its thickness.
// Use swept contacts for moving boxes here and on the gravity tabletop.
// Rapier activates these checks only when motion warrants them.
fn loose_block() -> RigidBodyBuilder {
    RigidBodyBuilder::dynamic().ccd_enabled(true)
}

struct Ball {
    handle: RigidBodyHandle,
    radius: f32,
    weight: f32,
    age: u32,
    spent: bool,
    burst: Burst,
}

struct Rubble {
    handle: RigidBodyHandle,
    group: BlockBox,
    last_vertical: f32,
    can_split: bool,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub total: usize,
    pub broken: usize,
    pub unsupported: usize,
    pub carried: usize,
    pub moving_until: u64,
    /// Secondary splits after actual rigid-body contacts. Does not count
    /// cells twice: each child owns a subset of its parent's cells.
    pub splits: usize,
    pub launches: usize,
    pub active: usize,
    pub bodies: usize,
    pub ticks: u64,
}

impl Stats {
    pub fn moving(self) -> bool {
        self.active != 0 || self.ticks < self.moving_until
    }
}

/// Cell detail changes the lattice resolution, never the outside dimensions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    Standard,
    #[default]
    Fine,
}

impl Detail {
    pub fn multiplier(self) -> usize {
        match self {
            Self::Standard => 1,
            Self::Fine => 8,
        }
    }
    pub fn cell_size(self) -> f32 {
        match self {
            Self::Standard => 1.,
            Self::Fine => 0.5,
        }
    }
}

pub struct Sandbox {
    pub detail: Detail,
    pub scene: Scene,
    pub grid: Grid,
    pub stats: Stats,
    pipeline: PhysicsPipeline,
    integration: IntegrationParameters,
    islands: IslandManager,
    broad: DefaultBroadPhase,
    narrow: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulses: ImpulseJointSet,
    joints: MultibodyJointSet,
    ccd: CCDSolver,
    anchored: Vec<Option<ColliderHandle>>,
    balls: Vec<Ball>,
    rubble: Vec<Rubble>,
    carried: Vec<carried::Carried>,
    pops: Vec<burst::Pop>,
}

impl Sandbox {
    pub fn new(scene: Scene) -> Self {
        Self::with_detail(scene, Detail::Standard)
    }

    pub fn with_detail(scene: Scene, detail: Detail) -> Self {
        workers::run(|| Self::build(scene, detail))
    }

    fn build(scene: Scene, detail: Detail) -> Self {
        let grid = match detail {
            Detail::Standard => scene.build(),
            Detail::Fine => {
                let mut g = scene.build().refined();
                // Balance deliberately drops most of its lattice at once.
                // A complete pass is cheaper there than repairing the cache.
                if scene != Scene::Balance {
                    g.precompute();
                }
                g
            }
        };
        let stats = Stats {
            total: grid.initial_count(),
            ..Stats::default()
        };
        let groups = grid.group_count();
        // Grow the arenas once while loading, not in the first busy frame.
        // A full set of loose tiles still fits alongside the fixed groups.
        let capacity = MAX_RUBBLE + MAX_BALLS;
        let mut sim = Self {
            detail,
            scene,
            grid,
            stats,
            pipeline: PhysicsPipeline::new(),
            integration: IntegrationParameters {
                dt: DT,
                max_ccd_substeps: 2,
                ..Default::default()
            },
            islands: IslandManager::new(),
            broad: DefaultBroadPhase::new(),
            narrow: NarrowPhase::new(),
            bodies: RigidBodySet::with_capacity(capacity),
            colliders: ColliderSet::with_capacity(capacity + groups + 1),
            impulses: ImpulseJointSet::new(),
            joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            anchored: vec![None; groups],
            balls: Vec::new(),
            rubble: Vec::with_capacity(MAX_RUBBLE),
            carried: Vec::new(),
            pops: Vec::new(),
        };
        sim.colliders.insert(
            ColliderBuilder::halfspace(Vector::y_axis())
                .friction(0.92)
                .restitution(0.08),
        );
        for group in 0..groups {
            sim.rebuild_anchored(group);
        }
        sim
    }

    pub fn dimensions(&self) -> Vec3 {
        self.grid.dim.as_vec3() * self.detail.cell_size()
    }

    pub fn contact(&self, from: Vec3, to: Vec3, radius: f32) -> Option<Vec3> {
        let cell = self.detail.cell_size();
        self.grid
            .contact(from / cell, to / cell, radius / cell)
            .map(|p| p * cell)
    }

    fn rebuild_anchored(&mut self, index: usize) {
        if let Some(old) = self.anchored[index].take() {
            self.colliders
                .remove(old, &mut self.islands, &mut self.bodies, true);
        }
        let shapes: Vec<_> = self
            .grid
            .collision_group(index)
            .into_iter()
            .map(|b| {
                let c = b.center(self.grid.origin) * self.detail.cell_size();
                let h = b.size.as_vec3() * (0.5 * self.detail.cell_size());
                (
                    Isometry::translation(c.x, c.y, c.z),
                    SharedShape::cuboid(h.x, h.y, h.z),
                )
            })
            .collect();
        if !shapes.is_empty() {
            self.anchored[index] = Some(
                self.colliders
                    .insert(ColliderBuilder::compound(shapes).friction(0.85)),
            );
        }
    }

    fn remove_body(&mut self, h: RigidBodyHandle) {
        self.bodies.remove(
            h,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulses,
            &mut self.joints,
            true,
        );
    }

    pub fn launch(&mut self, origin: Vec3, direction: Vec3, radius: f32) {
        self.launch_sphere(
            origin,
            direction,
            Sphere {
                radius,
                ..Sphere::default()
            },
        );
    }

    pub fn from_view(&mut self, eye: Vec3, direction: Vec3, settings: Sphere) {
        self.from_view_with_burst(eye, direction, settings, Burst::Off);
    }

    pub fn from_view_with_burst(
        &mut self,
        eye: Vec3,
        direction: Vec3,
        settings: Sphere,
        burst: Burst,
    ) {
        let (Some(dir), Some(settings)) = (direction.try_normalize(), settings.checked()) else {
            return;
        };
        if !eye.is_finite() {
            return;
        }
        // A near-camera offset only. Sweeping this gap prevents spawning
        // through a wall even when the camera is close to a surface.
        let start = eye + dir * (settings.radius + 0.8);
        let pos = self.contact(eye, start, settings.radius).unwrap_or(start);
        self.spawn(pos, dir, settings, burst);
    }

    pub fn launch_sphere(&mut self, origin: Vec3, direction: Vec3, settings: Sphere) {
        self.spawn(origin, direction, settings, Burst::Off);
    }

    fn spawn(&mut self, origin: Vec3, direction: Vec3, settings: Sphere, burst: Burst) {
        let (Some(dir), Some(settings)) = (direction.try_normalize(), settings.checked()) else {
            return;
        };
        if !origin.is_finite() {
            return;
        }
        self.trim_effects();
        let radius = settings.radius;
        if self.balls.len() >= MAX_BALLS {
            let oldest = self.balls.remove(0);
            self.remove_body(oldest.handle);
        }
        let mut pos = origin;
        pos.y = pos.y.max(radius + 0.02);
        let handle = self.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(na_vec(pos))
                .linvel(na_vec(dir * (BASE_SPEED * settings.speed)))
                .angular_damping(1.0)
                .ccd_enabled(true),
        );
        self.colliders.insert_with_parent(
            ColliderBuilder::ball(radius)
                .mass(BASE_MASS * settings.weight)
                .friction(0.65)
                .restitution(0.25),
            handle,
            &mut self.bodies,
        );
        self.balls.push(Ball {
            handle,
            radius,
            weight: settings.weight,
            age: 0,
            spent: false,
            burst,
        });
        self.stats.launches += 1;
        self.refresh_counts();
    }

    fn release(
        &mut self,
        block: BlockBox,
        contact: Vec3,
        impulse: Vec3,
        immediate: bool,
        rigid: bool,
    ) {
        let center = block.center(self.grid.origin) * self.detail.cell_size();
        let seed = (self.stats.broken as u32).wrapping_add(self.rubble.len() as u32);
        let random = vec3(noise(seed + 91), noise(seed + 315), noise(seed + 107)) * 2. - 1.;
        let mass_scale = (block.count() as f32).cbrt() * self.detail.cell_size();
        let (linear, angular) = if immediate {
            let spread = (center - contact).normalize_or_zero();
            (
                (impulse + spread * 12. + random * 4. + Vec3::Y * 2.) / mass_scale.sqrt(),
                random * (7. / mass_scale),
            )
        } else {
            // Give the loosened group a common lean, more visible at the
            // top. Differences between pieces let it open as it descends.
            let lift = (center.y / self.dimensions().y).clamp(0., 1.);
            (
                random * 0.32 + impulse * (0.6 + 6.5 * lift),
                random * (0.38 / mass_scale) + Vec3::Y.cross(impulse) * 0.17,
            )
        };
        if !rigid {
            self.carry(block, center, Quat::IDENTITY, linear, false);
            return;
        }
        self.insert_piece(
            block,
            Isometry::translation(center.x, center.y, center.z),
            na_vec(linear),
            na_vec(angular),
            true,
        );
    }

    fn insert_piece(
        &mut self,
        block: BlockBox,
        pose: Isometry<f32>,
        linear: Vector<f32>,
        angular: Vector<f32>,
        can_split: bool,
    ) {
        let h = self.bodies.insert(
            loose_block()
                .position(pose)
                .linvel(linear)
                .angvel(angular)
                .linear_damping(0.12)
                .angular_damping(0.65),
        );
        let e = (block.size.as_vec3() * 0.5 - Vec3::splat(0.018)) * self.detail.cell_size();
        self.colliders.insert_with_parent(
            ColliderBuilder::cuboid(e.x, e.y, e.z)
                // Preserve mass when splitting despite small contact gaps.
                .mass(block.count() as f32 * self.detail.cell_size().powi(3))
                .friction(0.8)
                .restitution(0.06),
            h,
            &mut self.bodies,
        );
        self.rubble.push(Rubble {
            handle: h,
            group: block,
            last_vertical: linear.y,
            can_split,
        });
    }

    // A falling panel can crack a second time when it actually lands. Use
    // local lattice axes so the children exactly reconstruct a rotated parent;
    // both inherit its angular motion and velocity at their own centers.
    fn split_piece(&mut self, i: usize) {
        let old = self.rubble.swap_remove(i);
        let body = &self.bodies[old.handle];
        let pose = *body.position();
        let linear = *body.linvel();
        let angular = *body.angvel();
        self.remove_body(old.handle);
        let block = old.group;
        let axis = (0..3).max_by_key(|&ax| block.size[ax]).unwrap();
        let mut a = block;
        let mut b = block;
        a.size[axis] /= 2;
        b.min[axis] += a.size[axis];
        b.size[axis] -= a.size[axis];
        debug_assert!(a.count() > 0 && a.count() + b.count() == block.count());
        for part in [a, b] {
            let local = (part.local_center() - block.local_center()) * self.detail.cell_size();
            let offset = pose.rotation * na_vec(local);
            let mut child = pose;
            child.translation.vector += offset;
            // Symmetric separation around the original center of mass.
            let v = linear + angular.cross(&offset) + offset * 0.24;
            self.insert_piece(part, child, v, angular, false);
        }
        self.stats.splits += 1;
    }

    fn settle_and_split(&mut self) {
        let cell = self.detail.cell_size();
        let mut queue = [0usize; 6];
        let mut n = 0;
        let room = MAX_RUBBLE
            .saturating_sub(self.rubble.len())
            .min(queue.len());
        for (i, piece) in self.rubble.iter_mut().enumerate() {
            // IndexMut flags a Rapier body as modified. Don't enqueue an
            // unchanged body (including sleepers) just to inspect its pose.
            let b = &self.bodies[piece.handle];
            if b.is_sleeping() {
                piece.last_vertical = 0.;
                continue;
            }
            let half = (piece.group.size.as_vec3() * 0.5 - 0.018) * cell;
            if b.translation().y < half.element_sum() {
                // A fast chip can cross the ground between solver contacts.
                // Project the deepest rotated corner back to the ground, not
                // just the center. Ordinary contact stays with the solver.
                let local_up = b.rotation().inverse_transform_vector(&Vector::y());
                let floor = game_vec(&local_up).abs().dot(half);
                if b.translation().y < floor - 0.07 {
                    let mut p = *b.translation();
                    p.y = floor;
                    let b = &mut self.bodies[piece.handle];
                    b.set_translation(p, true);
                    let mut v = *b.linvel();
                    if v.y < 0. {
                        v.y = 0.;
                        b.set_linvel(v, true);
                    }
                }
            }
            let current = self.bodies[piece.handle].linvel().y;
            if piece.can_split
                && n < room
                && piece.last_vertical < -12.
                && current - piece.last_vertical > 5.
                && piece.group.size.max_element() as f32 * cell >= 3.
                && piece.group.count() as f32 * cell.powi(3) >= 4.
            {
                queue[n] = i;
                n += 1;
            }
            piece.last_vertical = current;
        }
        for index in queue[..n].iter().rev() {
            self.split_piece(*index);
        }
    }

    fn break_at(&mut self, center: Vec3, radius: f32, impulse: Vec3) -> bool {
        let cell = self.detail.cell_size();
        let cut = self.grid.fracture(center / cell, radius / cell);
        if cut.hit.is_empty() {
            return false;
        }
        for group in cut.changed {
            self.rebuild_anchored(group);
        }
        let count = cut.hit.len() + cut.dropped.len();
        let slots = self.make_room(count);
        let mut pending: Vec<_> = cut
            .hit
            .into_iter()
            .map(|b| (b, true))
            .chain(cut.dropped.into_iter().map(|b| (b, false)))
            .collect();
        if pending.len() > slots {
            // Keep substantial panels in contact simulation. Every other
            // box retains its original geometry and still moves and lands.
            pending.select_nth_unstable_by_key(slots, |(b, _)| std::cmp::Reverse(b.count()));
        }
        let lean = cut.lean.clamp_length_max(1.);
        for (i, (b, direct)) in pending.into_iter().enumerate() {
            if direct {
                self.stats.broken += b.count();
            } else {
                self.stats.unsupported += b.count();
            }
            self.release(
                b,
                center,
                if direct { impulse } else { lean },
                direct,
                i < slots,
            );
        }
        true
    }

    fn impacts(&mut self) {
        let mut popped = Vec::new();
        for i in 0..self.balls.len() {
            let ball = &self.balls[i];
            if ball.spent {
                continue;
            }
            let handle = ball.handle;
            let r = ball.radius;
            let body = &self.bodies[handle];
            let p = game_vec(body.translation());
            let velocity = game_vec(body.linvel());
            let burst = ball.burst;
            if burst != Burst::Off
                && (p.y + velocity.y * DT <= r
                    || self
                        .narrow
                        .contact_pairs_with(body.colliders()[0])
                        .any(|pair| pair.has_any_active_contact))
            {
                self.pop(p, burst);
                popped.push(i);
                continue;
            }
            if burst == Burst::Off && velocity.length_squared() < 30_f32.powi(2) {
                self.balls[i].spent = true;
                continue;
            }
            if let Some(hit) = self.contact(p, p + velocity * DT, r) {
                let direction = velocity.normalize_or_zero();
                let center = hit + direction * r;
                // A bounded game response. Speed and mass affect both the
                // visible fracture and the motion the pieces inherit.
                let speed = (velocity.length() / BASE_SPEED).clamp(0.2, 2.);
                let weight = ball.weight;
                let response =
                    (1. + (speed - 1.) * 0.37 + (weight.sqrt() - 1.) * 0.48).clamp(0.45, 1.8);
                let radius = ((1.45 * r + 0.85) * response).clamp(1., 12.);
                let impulse = direction * (18. * response);
                // One bounded tile edit. The style never adds force to the
                // game collision or starts another chain of edits.
                let broken = self.break_at(center, radius + burst.stamp(), impulse);
                if burst != Burst::Off {
                    self.pop(hit, burst);
                    popped.push(i);
                } else if broken {
                    let body = &mut self.bodies[handle];
                    body.set_translation(na_vec(hit), true);
                    body.set_linvel(na_vec(direction * (34. * response)), true);
                    body.set_linear_damping(0.38);
                    self.balls[i].spent = true;
                }
            }
        }
        for i in popped.into_iter().rev() {
            let ball = self.balls.remove(i);
            self.remove_body(ball.handle);
        }
    }

    pub fn advance(&mut self) {
        self.stats.ticks += 1;
        if self.balls.is_empty() && self.stats.active == 0 {
            return;
        }
        workers::run(|| self.step_active());
    }

    fn step_active(&mut self) {
        self.impacts();
        let mut step = self.integration;
        if self.balls.is_empty() {
            // A single fast tile used to trigger a second full-world solve
            // for every stack. Rapier still sweeps and clamps moving blocks
            // with one CCD pass; only the extra predicted time split goes.
            step.max_ccd_substeps = 1;
        }
        self.pipeline.step(
            &Vector::new(0., -32., 0.),
            &step,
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
        self.settle_and_split();
        for i in (0..self.balls.len()).rev() {
            let ball = &mut self.balls[i];
            ball.age += 1;
            if ball.age > 90 * 14
                || self.bodies[ball.handle].translation().norm_squared() > 2700. * 2700.
            {
                let dropped = self.balls.remove(i);
                self.remove_body(dropped.handle);
            }
        }
        self.refresh_counts();
    }

    fn refresh_counts(&mut self) {
        self.stats.bodies = self.bodies.len();
        self.stats.active = self.bodies.iter().filter(|(_, b)| !b.is_sleeping()).count();
    }

    /// Every detached box, including those outside the contact budget.
    pub fn for_rubble(&self, mut f: impl FnMut(BlockBox, Vec3, Quat)) {
        self.for_rigid(&mut f);
        self.for_carried(self.stats, 0., f);
    }

    pub fn for_rigid(&self, mut f: impl FnMut(BlockBox, Vec3, Quat)) {
        for part in &self.rubble {
            let body = &self.bodies[part.handle];
            let q = body.rotation().quaternion();
            f(
                part.group,
                game_vec(body.translation()),
                Quat::from_xyzw(q.i, q.j, q.k, q.w),
            );
        }
    }

    pub fn for_balls(&self, mut f: impl FnMut(Vec3, f32)) {
        self.for_spheres(|p, r, _| f(p, r));
    }
    pub fn for_spheres(&self, mut f: impl FnMut(Vec3, f32, Burst)) {
        for ball in &self.balls {
            f(
                game_vec(self.bodies[ball.handle].translation()),
                ball.radius,
                ball.burst,
            );
        }
    }

    pub fn validate(&self) {
        let mut detached = 0;
        self.for_rubble(|b, p, q| {
            detached += b.count();
            assert!(p.is_finite() && q.is_finite());
        });
        assert_eq!(self.grid.count() + detached, self.stats.total);
        assert_eq!(self.stats.broken + self.stats.unsupported, detached);
        assert_eq!(self.stats.carried, self.carried.len());
        assert!(self.rubble.len() <= MAX_RUBBLE);
        assert_eq!(self.rubble.len() + self.balls.len(), self.bodies.len());
        for (_, body) in self.bodies.iter() {
            assert!(body.translation().iter().all(|f| f.is_finite()));
            assert!(body.rotation().coords.iter().all(|f| f.is_finite()));
            assert!(body.linvel().iter().all(|f| f.is_finite()));
            assert!(
                body.translation().y >= -0.5,
                "position={:?}, velocity={:?}, mass={} tick={}",
                body.translation(),
                body.linvel(),
                body.mass(),
                self.stats.ticks
            );
        }
    }

    pub fn example_launch(&mut self) {
        self.example_with_burst(Burst::Off);
    }
    pub fn example_with_burst(&mut self, mode: Burst) {
        // Reproducible shot through a solid part of each synthetic preset.
        let d = self.dimensions();
        let p = match self.scene {
            Scene::Tower => vec3(3., 108., 18.),
            Scene::Spire => vec3(1., 84., 28.),
            Scene::Skybridges => vec3(0., 80., 6.),
            Scene::Skyline => vec3(0., 64., 92.),
            Scene::Aqueduct => vec3(0., 37., 8.),
            Scene::Hangar => vec3(0., 70., 52.),
            Scene::Rotunda => vec3(0., 27., 62.),
            Scene::Balance => vec3(0., 15., 1.),
            Scene::Wall => vec3(0., 15., 0.),
            Scene::Span => vec3(-10.5, 13., 4.),
            Scene::Atrium | Scene::District => vec3(-6.5, 6., d.z * 0.5 - 3.),
        };
        let start = p + vec3(8., 3., 40.);
        self.spawn(start, p - start, Sphere::default(), mode);
    }
}

pub fn smoke() {
    for detail in [Detail::Standard, Detail::Fine] {
        println!("Detail: {detail:?}");
        for scene in Scene::ALL {
            let mut sim = Sandbox::with_detail(scene, detail);
            let before = std::time::Instant::now();
            sim.example_launch();
            for _ in 0..135 {
                sim.advance();
            }
            sim.validate();
            let s = sim.stats;
            assert!(s.broken > 0, "{scene:?}: no impact");
            if scene == Scene::Atrium {
                assert!(s.unsupported > 0, "expected a local collapse");
            }
            println!(
            "{}: {} blocks, {} fractured, {} unsupported, {} bodies ({} awake); {} ticks in {:.1} ms",
            scene.name(), s.total, s.broken, s.unsupported, s.bodies, s.active, s.ticks,
            before.elapsed().as_secs_f64() * 1000.
        );
        }
    }
    println!("smoke: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_secondary_split_preserves_all_cells_and_linear_momentum() {
        let mut game = Sandbox::with_detail(Scene::Wall, Detail::Fine);
        let block = BlockBox {
            min: glam::ivec3(3, 1, 4),
            size: glam::ivec3(9, 4, 3),
            material: 1,
        };
        let position = Isometry::new(Vector::new(4., 8., 7.), Vector::new(0.2, 0.3, 0.4));
        let velocity = Vector::new(1., 2., 3.);
        let angular = Vector::new(0., 1., 0.);
        game.insert_piece(block, position, velocity, angular, true);
        game.split_piece(0);
        let mut center = Vector::zeros();
        let mut total = Vector::zeros();
        let mut mass = 0.;
        let mut count = 0;
        for r in &game.rubble {
            let b = &game.bodies[r.handle];
            center += b.translation() * b.mass();
            total += b.linvel() * b.mass();
            mass += b.mass();
            count += r.group.count();
        }
        assert!((mass - block.count() as f32 * 0.125).abs() < 0.0001);
        assert_eq!(count, block.count());
        assert!((center / mass - position.translation.vector).norm() < 0.001);
        assert!((total / mass - velocity).norm() < 0.001);
    }

    #[test]
    fn fine_balance_contact_stays_above_floor() {
        let mut game = Sandbox::with_detail(Scene::Balance, Detail::Fine);
        game.example_launch();
        for _ in 0..280 {
            game.advance();
            if game.bodies.iter().any(|(_, b)| b.translation().y < -0.5) {
                game.validate();
            }
        }
        assert!(game.stats.splits > 0, "large falling pieces never split");
        assert!(game.stats.unsupported > game.stats.total * 9 / 10);
        game.validate();
    }

    #[test]
    fn detail_preserves_dimensions_and_ground_clearance() {
        let coarse = Sandbox::new(Scene::Atrium);
        let mut fine = Sandbox::with_detail(Scene::Atrium, Detail::Fine);
        assert_eq!(coarse.dimensions(), fine.dimensions());
        assert_eq!(coarse.stats.total * 8, fine.stats.total);
        for x in [-11., 0., 16.] {
            let from = vec3(x, 8., 71.);
            let to = vec3(x, 8., -71.);
            let a = coarse.contact(from, to, 1.);
            let b = fine.contact(from, to, 1.);
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                assert!(a.distance(b) < 0.5);
            }
        }
        fine.example_launch();
        for _ in 0..96 {
            fine.advance();
        }
        assert!(fine.stats.broken > 0);
        fine.validate();
    }

    #[test]
    fn camera_launch_starts_within_a_radius_of_the_lens_clearance() {
        let mut sim = Sandbox::new(Scene::Wall);
        let eye = vec3(0., 25., 550.);
        let sphere = Sphere::default();
        sim.from_view(eye, -Vec3::Z, sphere);
        sim.for_balls(|pos, r| assert!((pos.distance(eye) - r - 0.8).abs() < 0.001));
        sim.advance();
        assert_eq!(sim.stats.bodies, 1);
        assert_eq!(sim.stats.broken, 0);
        for _ in 0..170 {
            sim.advance()
        }
        assert!(sim.stats.broken > 0);
    }
    #[test]
    fn speed_and_mass_are_independent_and_change_the_outcome() {
        let run = |speed, weight| {
            let mut sim = Sandbox::new(Scene::Wall);
            sim.from_view(
                vec3(0., 15., 32.),
                -Vec3::Z,
                Sphere {
                    speed,
                    weight,
                    ..Sphere::default()
                },
            );
            sim.advance();
            let body = &sim.bodies[sim.balls[0].handle];
            let result = (body.linvel().norm(), body.mass());
            for _ in 0..45 {
                sim.advance()
            }
            sim.validate();
            (result.0, result.1, sim.stats.broken)
        };
        let slow = run(0.5, 1.);
        let fast = run(1.5, 1.);
        let heavy = run(0.5, 3.);
        assert!(fast.0 > slow.0 * 2.9 && fast.1 == slow.1);
        assert!(heavy.1 > slow.1 * 2.9 && (heavy.0 - slow.0).abs() < 0.1);
        assert!(fast.2 > slow.2 && heavy.2 > slow.2);
    }

    #[test]
    fn hit_separates_blocks_then_falls() {
        let mut game = Sandbox::new(Scene::Atrium);
        game.example_launch();
        for _ in 0..42 {
            game.advance();
        }
        assert!(game.stats.broken > 0);
        assert!(game.stats.unsupported > 0);
        let mut upper: f32 = 0.;
        game.for_rubble(|_, pos, _| upper = upper.max(pos.y));
        for _ in 0..175 {
            game.advance();
        }
        game.validate();
        let mut lower: f32 = 0.;
        game.for_rubble(|_, pos, _| lower = lower.max(pos.y));
        assert!(lower < upper);
    }

    #[test]
    fn balance_example_releases_the_stack_and_preserves_all_cells() {
        let mut sim = Sandbox::new(Scene::Balance);
        sim.example_launch();
        for _ in 0..135 {
            sim.advance();
        }
        assert!(sim.stats.unsupported * 10 > sim.stats.total * 9);
        assert_eq!(sim.stats.carried, 0);
        sim.validate();
    }

    #[test]
    fn size_changes_the_fracture_and_a_miss_is_harmless() {
        let shot = |radius, x| {
            let mut game = Sandbox::new(Scene::Wall);
            game.launch(vec3(x, 15., 24.), -Vec3::Z, radius);
            for _ in 0..35 {
                game.advance();
            }
            game.validate();
            game.stats.broken
        };
        assert_eq!(shot(MAX_SIZE, 70.), 0);
        let small = shot(MIN_SIZE, 0.);
        let large = shot(MAX_SIZE, 0.);
        assert!(small > 0 && large > small * 5);
    }

    #[test]
    fn invalid_input_and_expired_spheres_do_not_leave_bodies() {
        let mut game = Sandbox::new(Scene::Wall);
        game.launch(Vec3::NAN, Vec3::X, DEFAULT_SIZE);
        game.launch(Vec3::ZERO, Vec3::ZERO, DEFAULT_SIZE);
        assert_eq!(game.stats.launches, 0);
        for n in 0..MAX_BALLS + 2 {
            game.launch(vec3(80. + 3. * n as f32, 40., 0.), Vec3::X, MIN_SIZE);
        }
        assert_eq!(game.stats.bodies, MAX_BALLS);
        for _ in 0..(90 * 15) {
            game.advance();
        }
        assert_eq!(game.stats.bodies, 0);
        game.validate();
    }
}
