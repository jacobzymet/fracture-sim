//! A toy block brush. The three discrete stamps are larger edits to the
//! lattice, not explosions, pressure waves or a material response model.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Burst {
    #[default]
    Off,
    One,
    Two,
    Three,
}

impl Burst {
    pub const ALL: [Self; 4] = [Self::Off, Self::One, Self::Two, Self::Three];

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
    pub fn label(self) -> &'static str {
        ["Off", "1", "2", "3"][self as usize]
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Off => "Solid sphere   ·   B to cycle Burst",
            Self::One => "Burst 1   ·   Small pop on contact",
            Self::Two => "Burst 2   ·   Medium pop on contact",
            Self::Three => "Burst 3   ·   Large pop on contact",
        }
    }
    pub(super) fn stamp(self) -> f32 {
        [0., 1.5, 3., 5.][self as usize]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pop {
    start: u64,
    point: Vec3,
    style: Burst,
}

const LIFE: u64 = 43;

impl Sandbox {
    pub(super) fn pop(&mut self, point: Vec3, style: Burst) {
        self.pops.push(Pop {
            start: self.stats.ticks,
            point,
            style,
        });
        self.stats.moving_until = self.stats.moving_until.max(self.stats.ticks + LIFE);
        let lvl = style as usize as f32;
        self.emit_plume(
            point,
            Vec3::Y * (1.5 + lvl),
            2.2 + lvl * 2.1,
            18 + style as u32 * 5,
            PlumeKind::Flash,
        );
        for i in 0..(2 + style as u32) {
            let s = (self.stats.ticks as u32)
                .wrapping_add(i * 613)
                .wrapping_add((point.x * 19. + point.z * 37.) as i32 as u32);
            let dir = vec3(
                noise(s) - 0.5,
                noise(s + 1) * 0.6 + 0.25,
                noise(s + 2) - 0.5,
            )
            .normalize_or_zero();
            self.emit_plume(
                point + dir * (0.8 * lvl),
                dir * (3.5 + lvl * 3.2),
                2.5 + lvl * 1.8,
                (170. + lvl * 55. + noise(s + 3) * 90.) as u32,
                PlumeKind::BurstSmoke,
            );
        }
        self.push_sound(SoundEvent {
            position: point,
            kind: SoundKind::BurstPop { burst: style },
        });
    }

    pub(super) fn trim_effects(&mut self) {
        // Launch begins a new recording. Keep the tail of any older accent
        // still visible at that moment, even when time is slowed or paused.
        self.pops.retain(|p| p.start + LIFE > self.stats.ticks);
        self.trim_plumes();
    }

    /// Return brief visual accents at this live or recorded instant. They
    /// never collide with, add to, or replace actual game blocks.
    pub fn for_pops(&self, tick: u64, partial: f32, mut emit: impl FnMut(Vec3, Burst, f32)) {
        for p in &self.pops {
            if tick >= p.start && tick < p.start + LIFE {
                let age = ((tick - p.start) as f32 + partial) / LIFE as f32;
                emit(p.point, p.style, age.min(1.));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_brush_is_distinct_and_only_pops_once() {
        let mut previous = 0;
        for mode in Burst::ALL {
            let mut game = Sandbox::new(Scene::Wall);
            game.from_view_with_burst(vec3(0., 14., 32.), -Vec3::Z, Sphere::default(), mode);
            for _ in 0..70 {
                game.advance();
            }
            assert!(game.stats.broken > previous);
            previous = game.stats.broken;
            if mode == Burst::Off {
                assert!(game.pops.is_empty() && game.balls.len() == 1);
            } else {
                assert_eq!(game.pops.len(), 1);
                assert!(game.balls.is_empty());
                let pop = game.pops[0];
                assert_eq!(pop.style, mode);
                let mut count = 0;
                for tick in [pop.start - 1, pop.start, pop.start + LIFE] {
                    game.for_pops(tick, 0., |_, kind, t| {
                        assert_eq!(t, 0.);
                        assert_eq!(kind, mode);
                        count += 1;
                    });
                }
                assert_eq!(count, 1);
            }
            game.validate();
        }
        assert_eq!(Burst::Three.next(), Burst::Off);
    }
    #[test]
    fn changing_the_next_brush_never_changes_a_flying_sphere() {
        let mut game = Sandbox::new(Scene::Wall);
        for (i, mode) in Burst::ALL.into_iter().enumerate() {
            game.from_view_with_burst(
                vec3(80. + i as f32 * 9., 18., 0.),
                -Vec3::Y,
                Sphere::default(),
                mode,
            );
        }
        for _ in 0..15 {
            game.advance();
        }
        assert_eq!(game.balls.len(), 1);
        assert_eq!(game.balls[0].burst, Burst::Off);
        assert_eq!(game.pops.len(), 3);
        assert_eq!(game.stats.broken, 0);
        for _ in 0..LIFE {
            game.advance();
        }
        game.launch(Vec3::Y * 60., Vec3::Y, 1.);
        assert!(game.pops.is_empty());
        game.validate();
    }
}
