//! Local, non-destructive instant replay. Record the drawable scene, not a
//! second physics world. Anchored surfaces only change on a fracture, so
//! adjacent frames own the same immutable mesh until then.
use crate::{
    camera::Orbit,
    render::{fixed_instances, moving_instances, Instance},
};
use glam::Vec3;
use physics_destruction_sim::sim::{MotionAudio, Sandbox, SoundEvent, Stats, DT};
use std::{mem::size_of, rc::Rc};

const STRIDE: u64 = 3;
const LAST_TICK: u64 = 90 * 12;
const MAX_BYTES: usize = 36 * 1024 * 1024;
const LIMIT: usize = LAST_TICK as usize / STRIDE as usize + 32;

pub struct Frame {
    pub stats: Stats,
    pub fixed: Rc<[Instance]>,
    pub pieces: Box<[Instance]>,
    pub balls: Box<[Instance]>,
}

impl Frame {
    // The live grid may have a hole not yet present in this recorded frame.
    // Flight therefore checks the displayed solid boxes, never the live grid.
    pub fn blocked(&self, from: Vec3, to: Vec3) -> bool {
        let lo = from.min(to) - Vec3::splat(0.8);
        let hi = from.max(to) + Vec3::splat(0.8);
        self.fixed.iter().any(|block| block.intersects(lo, hi))
    }

    fn can_interpolate(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.fixed, &other.fixed)
            && self.stats.splits == other.stats.splits
            && self.stats.carried == other.stats.carried
            && self.stats.launches == other.stats.launches
            && self.balls.len() == other.balls.len()
            && self.pieces.len() == other.pieces.len()
    }
}

#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub frame: &'a Frame,
    pub next: &'a Frame,
    pub mix: f32,
}

impl<'a> Sample<'a> {
    fn still(frame: &'a Frame) -> Self {
        Self {
            frame,
            next: frame,
            mix: 0.,
        }
    }
}

pub struct Reel {
    frames: Vec<Frame>,
    motions: Vec<MotionAudio>,
    sounds: Vec<(f32, SoundEvent)>,
    bytes: usize,
    stopped: bool,
}

impl Default for Reel {
    fn default() -> Self {
        Self {
            frames: Vec::with_capacity(LIMIT),
            motions: Vec::with_capacity(LIMIT),
            sounds: Vec::new(),
            bytes: Self::RESERVED,
            stopped: true,
        }
    }
}

impl Reel {
    // Reserve all slots up front. Count both the serialized instance data
    // and conservative padding for each frame's slice/ref-count headers.
    const RESERVED: usize = LIMIT * (size_of::<Frame>() + 128);
    pub fn clear(&mut self) {
        self.frames.clear();
        self.motions.clear();
        self.sounds.clear();
        self.bytes = Self::RESERVED;
        self.stopped = true;
    }
    pub fn begin(&mut self, game: &Sandbox, surface: Option<&[Instance]>) {
        // Reuse the latest recorded surface or copy the mesh the player
        // is looking at. Do not rebuild an entire scene just to click.
        let cached = self
            .frames
            .last()
            .filter(|prev| prev.stats.broken == game.stats.broken)
            .map(|prev| Rc::clone(&prev.fixed))
            .or_else(|| surface.map(Rc::from));
        self.clear();
        self.stopped = false;
        self.store(game, cached, true);
    }
    pub fn record(&mut self, game: &Sandbox, force: bool) {
        if self.stopped {
            return;
        }
        let prev = self.frames.last().expect("recording has an initial state");
        let elapsed = game.stats.ticks - self.frames[0].stats.ticks;
        if elapsed > LAST_TICK {
            self.stopped = true;
            return;
        }
        if game.stats.ticks <= prev.stats.ticks {
            return;
        }
        let changed = prev.stats.broken != game.stats.broken;
        // In addition to cuts, keep the exact tick a sphere disappears.
        // A floor pop changes no fixed tiles and may fall between samples.
        let removed = game.stats.bodies < prev.stats.bodies;
        if !force
            && !changed
            && !removed
            && elapsed != 1
            && game.stats.moving()
            && !elapsed.is_multiple_of(STRIDE)
        {
            return;
        }
        let cached = (!changed).then(|| Rc::clone(&prev.fixed));
        self.store(game, cached, changed);
        if !game.stats.moving() || elapsed >= LAST_TICK {
            self.stopped = true;
        }
    }
    fn store(&mut self, game: &Sandbox, cached: Option<Rc<[Instance]>>, changed: bool) {
        let fixed = cached.unwrap_or_else(|| fixed_instances(game).into());
        let added =
            (game.stats.bodies + if changed { fixed.len() } else { 0 }) * size_of::<Instance>();
        if self.frames.len() >= LIMIT || self.bytes + added > MAX_BYTES {
            self.stopped = true;
            return;
        }
        let mut pieces = Vec::with_capacity(game.stats.bodies);
        let mut balls = Vec::with_capacity(14);
        moving_instances(game, &mut pieces, &mut balls);
        debug_assert_eq!(pieces.len() + balls.len(), game.stats.bodies);
        self.bytes += added;
        self.motions.push(game.motion_audio());
        self.frames.push(Frame {
            stats: game.stats,
            fixed,
            pieces: pieces.into_boxed_slice(),
            balls: balls.into_boxed_slice(),
        });
    }

    pub fn record_sounds(&mut self, tick: u64, events: &[SoundEvent]) {
        if self.stopped || events.is_empty() {
            return;
        }
        let Some(first) = self.frames.first() else {
            return;
        };
        let elapsed = tick.saturating_sub(first.stats.ticks);
        if elapsed > LAST_TICK {
            return;
        }
        let t = elapsed as f32 * DT;
        for &event in events {
            if self.sounds.len() >= 2048 {
                break;
            }
            self.sounds.push((t, event));
        }
    }

    pub fn sounds_between(&self, from: f32, to: f32) -> impl Iterator<Item = SoundEvent> + '_ {
        let include_zero = from <= 0. && to > 0.;
        let start = if include_zero {
            0
        } else {
            self.sounds.partition_point(|(t, _)| *t <= from)
        };
        self.sounds[start..]
            .iter()
            .take_while(move |(t, _)| *t <= to)
            .map(|(_, e)| *e)
    }

    pub fn motion_at(&self, position: f32) -> MotionAudio {
        if self.motions.is_empty() {
            return MotionAudio::default();
        }
        self.motions[self.index(position)]
    }
    pub fn available(&self) -> bool {
        self.frames.len() > 1
    }
    pub fn duration(&self) -> f32 {
        if !self.available() {
            return 0.;
        }
        (self.frames.last().unwrap().stats.ticks - self.frames[0].stats.ticks) as f32 * DT
    }
    fn at(&self, index: usize) -> f32 {
        (self.frames[index].stats.ticks - self.frames[0].stats.ticks) as f32 * DT
    }
    pub fn live_sample(&self, stats: Stats) -> Option<Sample<'_>> {
        self.frames
            .last()
            .filter(|f| {
                f.stats.ticks == stats.ticks
                    && f.stats.launches == stats.launches
                    && f.stats.broken == stats.broken
            })
            .map(Sample::still)
    }
    pub fn sample(&self, position: f32) -> Sample<'_> {
        let i = self.index(position);
        let frame = &self.frames[i];
        if let Some(next) = self.frames.get(i + 1) {
            if frame.can_interpolate(next) {
                let start = self.at(i);
                let mix = ((position - start) / (self.at(i + 1) - start)).clamp(0., 1.);
                return Sample { frame, next, mix };
            }
        }
        Sample::still(frame)
    }
    fn index(&self, position: f32) -> usize {
        let first = self.frames[0].stats.ticks;
        self.frames
            .partition_point(|f| (f.stats.ticks - first) as f32 * DT <= position + 0.000001)
            .saturating_sub(1)
    }
    pub fn first_break(&self) -> Option<f32> {
        let start = self.frames.first()?.stats.broken;
        self.frames
            .iter()
            .position(|f| f.stats.broken != start)
            .map(|i| self.at(i))
    }
}

// Playback has its own transport. Neither speed nor pausing changes the live
// game. Keep the original view so an exploratory camera move is reversible.
pub struct Playback {
    pub live_camera: Orbit,
    pub was_captured: bool,
    pub position: f32,
    pub paused: bool,
    pub speed: usize,
}

impl Playback {
    pub fn new(live_camera: Orbit, was_captured: bool, speed: usize) -> Self {
        Self {
            live_camera,
            was_captured,
            position: 0.,
            paused: false,
            speed,
        }
    }
    pub fn advance(&mut self, dt: f32, reel: &Reel) {
        if !self.paused {
            self.position =
                (self.position + dt * crate::ui::SPEEDS[self.speed]).min(reel.duration());
            self.paused = self.position >= reel.duration();
        }
    }
    pub fn toggle(&mut self, reel: &Reel) {
        if self.paused && self.position >= reel.duration() {
            self.position = 0.;
        }
        self.paused = !self.paused;
    }
    pub fn scrub(&mut self, fraction: f32, reel: &Reel) {
        self.paused = true;
        self.position = fraction.clamp(0., 1.) * reel.duration();
    }
    pub fn step(&mut self, forward: bool, reel: &Reel) {
        let mut i = reel.index(self.position);
        if forward {
            i = (i + 1).min(reel.frames.len() - 1)
        } else if self.position <= reel.at(i) + 0.000001 {
            i = i.saturating_sub(1);
        }
        self.paused = true;
        self.position = reel.at(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use physics_destruction_sim::{grid::Scene, sim::Sphere};

    #[test]
    fn floor_pops_replay_at_the_original_tick_without_editing_the_grid() {
        use physics_destruction_sim::sim::Burst;
        let mut game = Sandbox::new(Scene::Wall);
        let mut reel = Reel::default();
        reel.begin(&game, None);
        game.from_view_with_burst(
            Vec3::new(80., 18., 0.),
            -Vec3::Y,
            Sphere::default(),
            Burst::Two,
        );
        let mut event = None;
        for _ in 0..80 {
            game.advance();
            reel.record(&game, false);
            game.for_pops(game.stats.ticks, 0., |_, style, age| {
                assert_eq!(style, Burst::Two);
                if age == 0. {
                    event = Some(game.stats.ticks);
                }
            });
        }
        let tick = event.unwrap();
        assert!(tick > 1);
        assert_eq!(reel.sample((tick - 1) as f32 * DT).frame.balls.len(), 1);
        let frame = reel.sample(tick as f32 * DT).frame;
        assert_eq!(frame.stats.ticks, tick);
        assert_eq!(frame.stats.broken, 0);
        assert!(frame.balls.is_empty());
        assert!(reel.first_break().is_none());
        let mut visible = false;
        game.for_pops(frame.stats.ticks, 0., |_, _, _| visible = true);
        assert!(visible);
    }

    #[test]
    fn recording_preserves_live_state_and_shares_unchanged_walls() {
        let mut game = Sandbox::new(Scene::Wall);
        let mut reel = Reel::default();
        game.advance();
        reel.record(&game, false);
        assert!(!reel.available());
        reel.begin(&game, None);
        game.example_launch();
        for _ in 0..63 {
            game.advance();
            reel.record(&game, false);
        }
        let ticks = game.stats.ticks;
        let broken = game.stats.broken;
        assert!(broken > 0 && reel.first_break().is_some());
        assert_eq!(reel.sample(0.).frame.stats.launches, 0);
        assert!(Rc::ptr_eq(&reel.frames[0].fixed, &reel.frames[1].fixed));
        assert_eq!(reel.sample(reel.duration()).frame.stats.broken, broken);
        assert!(!Rc::ptr_eq(
            &reel.frames[0].fixed,
            &reel.frames.last().unwrap().fixed
        ));
        let mut watch = Playback::new(Orbit::frame(&game, vec2(1280., 800.)), false, 0);
        watch.advance(0.1, &reel);
        assert!(watch.position > 0.);
        watch.scrub(1.3, &reel);
        assert_eq!(watch.position, reel.duration());
        watch.toggle(&reel);
        assert_eq!(watch.position, 0.);
        watch.scrub(-1., &reel);
        watch.step(true, &reel);
        assert_eq!(watch.position, DT);
        watch.step(false, &reel);
        assert_eq!(watch.position, 0.);
        assert!(watch.paused);
        watch.toggle(&reel);
        watch.advance(100., &reel);
        assert!(watch.paused && watch.position == reel.duration());
        assert_eq!((ticks, broken), (game.stats.ticks, game.stats.broken));
        game.validate();
        reel.begin(&game, None);
        assert_eq!(reel.frames.len(), 1);
        assert!(!reel.available());
        assert_eq!(reel.frames[0].stats.broken, broken);
        reel.clear();
        assert!(reel.frames.is_empty() && reel.bytes == Reel::RESERVED);
    }

    #[test]
    fn recorded_views_interpolate_motion_but_never_invent_topology() {
        let mut game = Sandbox::new(Scene::Wall);
        let mut reel = Reel::default();
        let surface = fixed_instances(&game);
        reel.begin(&game, Some(&surface));
        game.example_launch();
        for _ in 0..60 {
            game.advance();
            reel.record(&game, false);
        }
        // At t=0 the sphere did not exist, so no interpolation across launch.
        assert_eq!(reel.sample(DT * 0.5).mix, 0.);
        let middle = reel.sample(2. * DT);
        assert!((middle.mix - 0.5).abs() < 1e-5);
        assert_eq!(middle.frame.balls.len(), 1);
        let t = reel.first_break().unwrap();
        let before = reel.sample(t - DT * 0.5);
        assert_eq!(before.mix, 0.);
        assert_eq!(before.frame.stats.broken, 0);
        assert!(reel.sample(t).frame.stats.broken > 0);
        assert_eq!(reel.sample(reel.duration()).mix, 0.);
        let start = reel.sample(0.).frame;
        assert!(start.blocked(Vec3::Y * 2., Vec3::Y * 2.));
        assert!(!start.blocked(Vec3::Y * 1000., Vec3::Y * 1200.));
        let previous = Rc::clone(&reel.frames.last().unwrap().fixed);
        reel.begin(&game, None);
        assert!(Rc::ptr_eq(&previous, &reel.frames[0].fixed));
        assert!(reel.bytes >= Reel::RESERVED + previous.len() * size_of::<Instance>());
    }

    #[test]
    fn replay_seeking_reconstructs_the_exact_overflow_history() {
        use physics_destruction_sim::sim::Detail;
        use std::hash::{DefaultHasher, Hash, Hasher};
        fn signature(game: &Sandbox, stats: Stats) -> u64 {
            let mut hash = DefaultHasher::new();
            let mut count = 0;
            game.for_carried(stats, 0., |block, p, q| {
                block.min.hash(&mut hash);
                block.size.hash(&mut hash);
                p.to_array().map(f32::to_bits).hash(&mut hash);
                q.to_array().map(f32::to_bits).hash(&mut hash);
                count += 1;
            });
            assert_eq!(count, stats.carried);
            hash.finish()
        }
        let mut game = Sandbox::with_detail(Scene::Wall, Detail::Fine);
        let mut reel = Reel::default();
        reel.begin(&game, None);
        let mut recorded = Vec::new();
        for step in 0..140 {
            if step % 6 == 0 && step < 120 {
                game.example_launch();
            }
            game.advance();
            reel.record(&game, false);
            if step % 3 == 2 {
                recorded.push((game.stats.ticks, signature(&game, game.stats)));
            }
        }
        assert!(game.stats.carried > 0);
        for (tick, hash) in recorded.into_iter().rev() {
            let snapshot = reel.sample(tick as f32 * DT).frame;
            assert_eq!(snapshot.stats.ticks, tick);
            assert_eq!(signature(&game, snapshot.stats), hash);
            assert_eq!(
                snapshot.pieces.len() + snapshot.balls.len(),
                snapshot.stats.bodies
            );
        }
        assert!(reel.bytes <= MAX_BYTES);
    }

    #[test]
    fn memory_and_time_limits_do_not_drop_the_recorded_start() {
        let mut game = Sandbox::new(Scene::Wall);
        let mut reel = Reel::default();
        reel.begin(&game, None);
        // Stay awake and in bounds for all twelve simulated seconds.
        game.launch_sphere(
            Vec3::Y * 1500.,
            Vec3::Y,
            Sphere {
                speed: 0.25,
                ..Sphere::default()
            },
        );
        for _ in 0..LAST_TICK + 10 {
            game.advance();
            reel.record(&game, false);
        }
        assert!(reel.stopped && (reel.duration() - 12.).abs() < 0.0001);
        assert_eq!(reel.frames.len() as u64, LAST_TICK / STRIDE + 2);
        assert!(reel.bytes <= MAX_BYTES && reel.frames.len() <= LIMIT);
        assert_eq!(reel.sample(0.).frame.stats.ticks, 0);

        // Exercise the independent byte cutoff, without exhausting RAM.
        reel.begin(&game, None);
        reel.bytes = MAX_BYTES;
        game.launch(Vec3::Y * 10., Vec3::Y, 1.);
        game.advance();
        reel.record(&game, true);
        assert!(reel.stopped && reel.frames.len() == 1);
        assert_eq!(reel.bytes, MAX_BYTES);
    }

    #[test]
    fn replay_records_and_plays_sounds_in_time_order() {
        let mut game = Sandbox::new(Scene::Wall);
        let mut reel = Reel::default();
        reel.begin(&game, None);
        game.example_launch();
        reel.record_sounds(game.stats.ticks, &game.take_sounds());
        for _ in 0..60 {
            game.advance();
            reel.record(&game, false);
            reel.record_sounds(game.stats.ticks, &game.take_sounds());
        }
        let mut replayed = Vec::new();
        let mut t = 0.0_f32;
        while t < reel.duration() {
            let next = (t + 0.016).min(reel.duration());
            replayed.extend(reel.sounds_between(t, next));
            t = next;
        }
        assert!(replayed.iter().any(|e| matches!(
            e.kind,
            physics_destruction_sim::sim::SoundKind::Launch { .. }
        )));
        assert!(replayed.iter().any(|e| matches!(
            e.kind,
            physics_destruction_sim::sim::SoundKind::Impact { .. }
        )));
    }
}
