//! Lightweight, persistent rubble for events larger than the contact solver
//! budget. Entries never move in the vector. A recorded frame only needs a
//! length and a tick to reproduce them, not another per-frame mesh copy.
use super::*;

pub(super) struct Carried {
    pub group: BlockBox,
    start: u64,
    fall_ticks: u32,
    duration: u32,
    initial: Vec3,
    final_pos: Vec3,
    orientation: Quat,
    final_rot: Quat,
    vy: f32,
    bounce: f32,
}

fn floor(q: Quat, half: Vec3) -> f32 {
    (q.conjugate() * Vec3::Y).abs().dot(half)
}

impl Carried {
    fn pose(&self, tick: u64, partial: f32, cell: f32) -> (Vec3, Quat) {
        let age = tick.saturating_sub(self.start) as f32 + partial;
        if age <= 0. || self.duration == 0 {
            return if self.duration == 0 {
                (self.final_pos, self.final_rot)
            } else {
                (self.initial, self.orientation)
            };
        }
        if age >= self.duration as f32 {
            return (self.final_pos, self.final_rot);
        }
        let half = (self.group.size.as_vec3() * 0.5 - 0.018) * cell;
        let fall_t = self.fall_ticks.max(1) as f32;
        if age < fall_t {
            // Exact ballistic free-fall under -32 gravity matching rigid bodies.
            let u = age / fall_t;
            let secs = age * DT;
            let drift = u * (1.22 - 0.22 * u) * 0.88;
            let q = self
                .orientation
                .lerp(self.final_rot, (u * u * (3. - 2. * u)) * 0.85)
                .normalize();
            let mut pos = self.initial.lerp(self.final_pos, drift);
            pos.y = self.initial.y + self.vy * secs - 16. * secs * secs;
            pos.y = pos.y.max(floor(q, half));
            (pos, q)
        } else {
            // Brief damped settling hop and slide to final resting pose.
            let rem = (self.duration - self.fall_ticks).max(1) as f32;
            let b = ((age - fall_t) / rem).clamp(0., 1.);
            let ease = 1. - (1. - b) * (1. - b);
            let q = self
                .orientation
                .lerp(self.final_rot, 0.85 + 0.15 * ease)
                .normalize();
            let mut pos = self.initial.lerp(self.final_pos, 0.88 + 0.12 * ease);
            let hop = 4. * b * (1. - b) * self.bounce;
            pos.y = (self.final_pos.y + hop).max(floor(q, half));
            (pos, q)
        }
    }
}

impl Sandbox {
    pub(super) fn carry(
        &mut self,
        block: BlockBox,
        center: Vec3,
        q: Quat,
        velocity: Vec3,
        resting: bool,
    ) {
        let cell = self.detail.cell_size();
        let half = (block.size.as_vec3() * 0.5 - 0.018) * cell;
        let grounded = resting && center.y <= floor(q, half) + 0.25;
        let seed = (block.min.x + block.min.y * 157 + block.min.z * 17509) as u32;
        let yaw = noise(seed + 9) * std::f32::consts::TAU;
        let turn = if noise(seed + 8) > 0.65 {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        };
        let final_rot = if grounded {
            q
        } else {
            Quat::from_rotation_y(yaw) * Quat::from_rotation_z(turn)
        };
        let floor_y = floor(final_rot, half);
        let fall = (center.y - floor_y).max(0.);
        let vy = velocity.y.clamp(-120., 45.);
        let fall_secs = if grounded {
            0.
        } else {
            ((vy + (vy * vy + 64. * fall).sqrt()) / 32.).clamp(0.14, 9.)
        };
        let bounce = if grounded || fall < 1.5 {
            0.
        } else {
            (fall * 0.065).clamp(0.18, 2.2)
        };
        let settle_secs = if bounce > 0. {
            (2. * (2. * bounce / 32.).sqrt()).clamp(0.12, 0.55)
        } else {
            0.
        };
        let scatter = vec3(noise(seed + 15) - 0.5, 0., noise(seed + 23) - 0.5);
        let mut final_pos =
            center + velocity * fall_secs * 0.72 + scatter * (0.65 + fall.sqrt() * 1.4);
        final_pos.y = floor_y;
        if grounded {
            final_pos = center;
        }
        let fall_ticks = if grounded {
            0
        } else {
            (fall_secs / DT).ceil() as u32
        };
        let duration = if grounded {
            0
        } else {
            fall_ticks + (settle_secs / DT).ceil() as u32
        };
        self.carried.push(Carried {
            group: block,
            start: self.stats.ticks,
            fall_ticks,
            duration,
            initial: center,
            final_pos,
            orientation: q,
            final_rot,
            vy,
            bounce,
        });
        if !grounded && fall > 2. && fall_ticks > 4 {
            let size = (block.count() as f32).cbrt() * cell;
            if self.carried_landings.len() < 128
                || (self.carried_landings.len() < 256 && size >= 1.5)
            {
                self.carried_landings.push((
                    self.stats.ticks + fall_ticks as u64,
                    final_pos,
                    size,
                    (fall * 0.08).clamp(0.2, 1.),
                ));
            }
        }
        self.stats.carried = self.carried.len();
        self.stats.moving_until = self
            .stats
            .moving_until
            .max(self.stats.ticks + duration as u64);
    }

    // A sleeping piece on the ground retains its pose. An airborne one
    // starts exactly at its old position and continues to a resting pose.
    pub(super) fn make_room(&mut self, requested: usize) -> usize {
        let free = MAX_RUBBLE.saturating_sub(self.rubble.len());
        if requested <= free {
            return requested;
        }
        let quota = requested.min(if requested > MAX_RUBBLE {
            MAX_RUBBLE * 3 / 4
        } else {
            MAX_RUBBLE / 3
        });
        let count = quota.saturating_sub(free);
        if count != 0 {
            self.rubble.sort_by_key(|r| {
                let body = &self.bodies[r.handle];
                (
                    !body.is_sleeping(),
                    r.group.count(),
                    body.translation().y as i32,
                )
            });
            let expired: Vec<_> = self.rubble.drain(..count).collect();
            for r in expired {
                let b = &self.bodies[r.handle];
                let q = b.rotation().quaternion();
                self.carry(
                    r.group,
                    game_vec(b.translation()),
                    Quat::from_xyzw(q.i, q.j, q.k, q.w),
                    game_vec(b.linvel()),
                    b.is_sleeping(),
                );
                self.remove_body(r.handle);
            }
        }
        MAX_RUBBLE - self.rubble.len()
    }

    /// Draw all overflow pieces that exist at the supplied live/replay time.
    pub fn for_carried(
        &self,
        stats: Stats,
        partial_tick: f32,
        mut emit: impl FnMut(BlockBox, Vec3, Quat),
    ) {
        for p in &self.carried[..stats.carried] {
            let (center, q) = p.pose(stats.ticks, partial_tick, self.detail.cell_size());
            emit(p.group, center, q);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn carried_motion_is_replayable_and_settles_at_the_floor() {
        let mut game = Sandbox::new(Scene::Wall);
        let before = game.stats;
        let part = BlockBox {
            min: glam::ivec3(1, 3, 2),
            size: glam::ivec3(2, 3, 5),
            material: 1,
        };
        let pos = Vec3::Y * 38.;
        let q = Quat::from_rotation_x(0.3);
        game.carry(part, pos, q, Vec3::X, false);
        let first = game.stats;
        let at = |stats| {
            let mut poses = Vec::new();
            game.for_carried(stats, 0., |_, p, q| poses.push((p, q)));
            poses
        };
        assert!(at(before).is_empty());
        assert!(at(first)[0].0.distance(pos) < 0.0001);
        let now = Stats {
            ticks: first.moving_until + 10,
            ..first
        };
        let (end, rot) = at(now)[0];
        assert!((end.y - floor(rot, part.size.as_vec3() * 0.5 - 0.018)).abs() < 1e-5);
        assert_eq!(
            at(now),
            at(Stats {
                ticks: now.ticks + 1_000,
                ..now
            })
        );
        assert_eq!(at(first)[0].0, pos);
    }
    #[test]
    fn repeated_fine_activity_never_retires_visible_cells() {
        let mut game = Sandbox::with_detail(Scene::Wall, Detail::Fine);
        let mut peak = 0;
        for t in 0..140 {
            if t % 6 == 0 && t < 120 {
                game.example_launch();
            }
            game.advance();
            peak = peak.max(game.stats.carried);
            if t % 7 == 0 {
                let mut n = game
                    .grid
                    .render_boxes()
                    .iter()
                    .map(|b| b.count())
                    .sum::<usize>();
                game.for_rubble(|b, p, q| {
                    n += b.count();
                    assert!(p.is_finite() && q.is_finite());
                });
                assert_eq!(n, game.stats.total);
                assert!(game.rubble.len() <= MAX_RUBBLE);
                game.validate();
            }
        }
        assert!(peak > 0);
    }
}
