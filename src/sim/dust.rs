//! Deterministic, replay-compatible dust, smoke and flash plumes.
//! Like burst pops, plumes live purely in the visual layer and never alter
//! collision bodies, cell counts or physics timing.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlumeKind {
    /// Warm concrete & masonry dust billowing from an impact crater or wall fracture.
    ConcreteDust,
    /// Heavy ground-level rolling dust cloud kicked up by falling slabs.
    GroundCloud,
    /// Cannon muzzle smoke puff drifting away from the launch point.
    MuzzleSmoke,
    /// Dark turbulent smoke billowing from a Burst 1/2/3 pop.
    BurstSmoke,
    /// Brief incandescent flash at muzzle or Burst detonation.
    Flash,
}

#[derive(Clone, Copy)]
pub(super) struct Plume {
    start: u64,
    life: u32,
    origin: Vec3,
    velocity: Vec3,
    radius: f32,
    kind: PlumeKind,
    seed: u32,
}

const MAX_PLUMES: usize = 320;

impl Sandbox {
    pub(super) fn emit_plume(
        &mut self,
        origin: Vec3,
        velocity: Vec3,
        radius: f32,
        life: u32,
        kind: PlumeKind,
    ) {
        if self.plumes.len() >= MAX_PLUMES {
            // Retire the oldest expired plume first, or overwrite the oldest
            // fading puff when a massive collapse saturates the cap.
            let now = self.stats.ticks;
            if let Some(pos) = self
                .plumes
                .iter()
                .position(|p| now >= p.start + p.life as u64)
            {
                self.plumes.swap_remove(pos);
            } else {
                self.plumes.remove(0);
            }
        }
        let seed = (self.stats.ticks as u32)
            .wrapping_mul(1664525)
            .wrapping_add(self.plumes.len() as u32 * 1013904223)
            .wrapping_add((origin.x * 13. + origin.y * 29. + origin.z * 47.) as i32 as u32);
        self.plumes.push(Plume {
            start: self.stats.ticks,
            life: life.max(8),
            origin,
            velocity,
            radius: radius.clamp(0.4, 34.),
            kind,
            seed,
        });
    }

    pub(super) fn trim_plumes(&mut self) {
        let now = self.stats.ticks;
        self.plumes.retain(|p| p.start + p.life as u64 > now);
    }

    /// Emit a crater dust burst of several drifting puffs around a fracture.
    pub(super) fn emit_crater_dust(&mut self, center: Vec3, normal: Vec3, radius: f32, count: u32) {
        let dir = normal.normalize_or_zero();
        for i in 0..count {
            let s = (self.stats.ticks as u32)
                .wrapping_add(i * 997)
                .wrapping_add((center.x * 17. + center.z * 31.) as i32 as u32);
            let jitter = vec3(noise(s) - 0.5, noise(s + 1) - 0.32, noise(s + 2) - 0.5);
            let vel = dir * (2.5 + noise(s + 3) * 7.5)
                + jitter * (4. + radius * 1.1)
                + Vec3::Y * (1.2 + noise(s + 4) * 2.2);
            let pos = center + jitter * (radius * 0.55);
            let r = (radius * (0.55 + noise(s + 5) * 0.65)).clamp(1.2, 16.);
            let life = (150. + noise(s + 6) * 190.) as u32;
            self.emit_plume(pos, vel, r, life, PlumeKind::ConcreteDust);
        }
    }

    /// Emit a rolling dust cloud when heavy rubble slams into the ground or another slab.
    pub(super) fn emit_ground_cloud(&mut self, center: Vec3, size: f32, intensity: f32) {
        let count = if size > 4. { 3 } else { 2 };
        for i in 0..count {
            let s = (self.stats.ticks as u32)
                .wrapping_add(i * 733)
                .wrapping_add((center.x * 23. + center.z * 41.) as i32 as u32);
            let angle = noise(s) * std::f32::consts::TAU;
            let outward = vec3(angle.cos(), 0., angle.sin());
            let speed = (3.5 + size * 1.1) * intensity;
            let vel = outward * speed + Vec3::Y * (1.4 + noise(s + 1) * 2.6);
            let pos = vec3(center.x, center.y.max(0.4), center.z) + outward * (size * 0.35);
            let r = (1.6 + size * 0.85 * (0.7 + intensity * 0.5)).clamp(1.4, 22.);
            let life = (190. + noise(s + 2) * 240.) as u32;
            self.emit_plume(pos, vel, r, life, PlumeKind::GroundCloud);
        }
    }

    /// Visit every active volumetric dust/smoke puff at the supplied live or
    /// recorded instant. Yields `(world_center, radius, age_0_to_1, kind, seed)`.
    pub fn for_plumes(
        &self,
        tick: u64,
        partial: f32,
        mut emit: impl FnMut(Vec3, f32, f32, PlumeKind, u32),
    ) {
        for p in &self.plumes {
            if tick < p.start || tick >= p.start + p.life as u64 {
                continue;
            }
            let age_ticks = (tick - p.start) as f32 + partial;
            let t = (age_ticks / p.life as f32).clamp(0., 1.);
            let secs = age_ticks * DT;
            // Air drag slows initial blast speed exponentially while warm dust
            // gently rises and billows outward.
            let drag = match p.kind {
                PlumeKind::Flash => 0.12,
                PlumeKind::MuzzleSmoke => 1.8,
                PlumeKind::GroundCloud => 1.35,
                PlumeKind::ConcreteDust | PlumeKind::BurstSmoke => 1.55,
            };
            let travel = (1. - (-secs * drag).exp()) / drag;
            let rise = match p.kind {
                PlumeKind::Flash => 0.,
                PlumeKind::GroundCloud => secs * 1.15,
                PlumeKind::MuzzleSmoke => secs * 1.6,
                PlumeKind::BurstSmoke => secs * 2.6,
                PlumeKind::ConcreteDust => secs * 0.65 - 0.14 * secs * secs,
            };
            let mut pos = p.origin + p.velocity * travel + Vec3::Y * rise;
            let grow = match p.kind {
                PlumeKind::Flash => 0.45 + 1.15 * t.sqrt(),
                PlumeKind::GroundCloud => 0.42 + 1.65 * t.powf(0.55),
                PlumeKind::BurstSmoke => 0.35 + 1.85 * t.powf(0.5),
                PlumeKind::MuzzleSmoke => 0.35 + 1.35 * t.powf(0.55),
                PlumeKind::ConcreteDust => 0.38 + 1.45 * t.powf(0.55),
            };
            let radius = p.radius * grow;
            if p.kind != PlumeKind::Flash {
                pos.y = pos.y.max(radius * 0.32);
            }
            emit(pos, radius, t, p.kind, p.seed);
        }
    }
}
