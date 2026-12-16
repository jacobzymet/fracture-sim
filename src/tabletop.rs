//! A separate clock and camera keep the user's live scene intact.
//! Only orbit, playback and layout controls are active on the tabletop.
use super::*;
use physics_destruction_sim::sim::gravity::{Arrangement, Table};

pub(super) struct Lab {
    pub world: Table,
    live_camera: Orbit,
    was_captured: bool,
    speed: usize,
    paused: bool,
    debt: f32,
    interpolate: bool,
}

impl Lab {
    fn new(camera: Orbit, captured: bool) -> Self {
        Self {
            world: Table::new(Arrangement::Spiral),
            live_camera: camera,
            was_captured: captured,
            speed: 0,
            paused: true,
            debt: 0.,
            interpolate: false,
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.debt = 0.;
        self.interpolate = false;
    }

    fn toggle(&mut self) {
        if self.world.at_end() {
            self.world.seek(0);
        }
        self.set_paused(!self.paused);
    }

    pub fn phase(&self) -> f32 {
        if self.interpolate {
            (self.debt / DT).clamp(0., 1.)
        } else {
            1.
        }
    }

    pub fn seek(&mut self, fraction: f32) {
        self.set_paused(true);
        self.world
            .seek((fraction * self.world.last() as f32).round() as usize);
    }

    pub fn speed_scale(&self) -> f32 {
        SPEEDS[self.speed]
    }

    pub fn update(&mut self, dt: f32, audio: &audio::Audio) {
        if self.paused {
            return;
        }
        let start = Instant::now();
        self.debt = pace(
            self.debt + dt * SPEEDS[self.speed],
            dt,
            Duration::ZERO,
            || {
                self.interpolate = true;
                self.world.advance();
                audio.play(self.world.sounds_at(self.world.tick()));
                start.elapsed()
            },
        );
        if self.world.at_end() {
            self.set_paused(true);
        }
    }

    pub fn status(
        &self,
        hidden: bool,
        help: bool,
        muted: bool,
        camera: &Orbit,
        size: Vec2,
    ) -> ui::TableStatus {
        let mut centers = [None; 2];
        if self.world.arrangement == Arrangement::Ballast && !hidden && !help {
            let proj = camera.view_proj(size.x / size.y);
            for (slot, p) in centers.iter_mut().zip(self.world.centers(self.phase())) {
                let q = proj * p.extend(1.);
                if q.w > 0. {
                    let ndc = q.truncate() / q.w;
                    let p = (ndc.truncate() * vec2(1., -1.) * 0.5 + Vec2::splat(0.5)) * size;
                    if p.x > 10. && p.x < size.x - 10. && p.y > 72. && p.y < size.y - 76. {
                        *slot = Some(p);
                    }
                }
            }
        }
        ui::TableStatus {
            layout: self.world.arrangement,
            centers,
            tick: self.world.tick(),
            last: self.world.last(),
            ended: self.world.at_end(),
            paused: self.paused,
            speed: self.speed,
            hidden,
            help,
            muted,
        }
    }
}

impl App {
    pub(super) fn open_table(&mut self) {
        self.audio.silence_beds();
        self.lab = Some(Box::new(Lab::new(self.camera, self.captured)));
        self.capture(false);
        self.return_hidden = self.hidden;
        self.hidden = false;
        self.camera = Orbit::table(Arrangement::Spiral, extent());
        self.renderer.invalidate();
        self.notice = None;
        self.previous = Instant::now();
    }

    pub(super) fn table_action(&mut self, action: Action) {
        let Some(lab) = self.lab.as_mut() else {
            return;
        };
        match action {
            Action::Lab => {
                self.camera = lab.live_camera;
                let captured = lab.was_captured;
                self.lab = None;
                self.hidden = self.return_hidden;
                self.help = false;
                self.capture(captured && focus::foreground());
                self.renderer.invalidate();
                self.previous = Instant::now();
            }
            Action::Layout(kind) => {
                lab.world = Table::new(kind);
                lab.set_paused(true);
                self.camera = Orbit::table(kind, extent());
                self.renderer.invalidate();
                self.previous = Instant::now();
            }
            Action::Frame => self.camera = Orbit::table(lab.world.arrangement, extent()),
            Action::Help => {
                self.help = !self.help;
                self.drag = Drag::Idle;
                self.arrow = [false; 4];
            }
            Action::Rate(speed) => lab.speed = speed,
            Action::Speed => lab.speed = (lab.speed + 1) % SPEEDS.len(),
            Action::Step => {
                lab.set_paused(true);
                lab.world.advance();
                self.audio.play(lab.world.sounds_at(lab.world.tick()));
            }
            Action::Mute => {
                self.audio.toggle_mute();
            }
            Action::Previous => {
                lab.set_paused(true);
                lab.world.seek(lab.world.tick().saturating_sub(1));
            }
            Action::Pause => lab.toggle(),
            Action::Reset => lab.seek(0.),
            Action::Scrub => {
                self.drag = Drag::Timeline;
                self.scrub();
            }
            _ => {}
        }
    }

    pub(super) fn table_key(&mut self, key: KeyCode, mods: KeyMods, repeat: bool) {
        use KeyCode::*;
        if mods.alt || mods.logo || mods.ctrl {
            return;
        }
        if matches!(key, Slash | F1) || self.help && key == Escape {
            if !repeat {
                self.table_action(Action::Help);
            }
            return;
        }
        if self.help {
            return;
        }
        match key {
            Left => self.arrow[0] = true,
            Right => self.arrow[1] = true,
            Up => self.arrow[2] = true,
            Down => self.arrow[3] = true,
            Equal | KpAdd => self.camera.zoom(1.),
            Minus | KpSubtract => self.camera.zoom(-1.),
            Period => self.table_action(Action::Step),
            Comma => self.table_action(Action::Previous),
            _ if repeat => {}
            Escape if self.hidden => self.hidden = false,
            G | Escape => self.table_action(Action::Lab),
            R => self.table_action(Action::Reset),
            F => self.table_action(Action::Frame),
            H => self.hidden = !self.hidden,
            U => self.table_action(Action::Mute),
            Space => self.table_action(Action::Pause),
            T => self.table_action(Action::Speed),
            Key1 => self.table_action(Action::Layout(Arrangement::Spiral)),
            Key2 => self.table_action(Action::Layout(Arrangement::Balance)),
            Key3 => self.table_action(Action::Layout(Arrangement::Cascade)),
            Key4 => self.table_action(Action::Layout(Arrangement::Ballast)),
            Key5 => self.table_action(Action::Layout(Arrangement::Drop)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_pause_rewind_and_resume_do_not_skip_or_rebuild() {
        let audio = audio::Audio::silent();
        let mut l = Lab::new(Orbit::table(Arrangement::Spiral, vec2(800., 600.)), false);
        l.update(0.05, &audio);
        assert_eq!(l.world.tick(), 0);
        l.toggle();
        for _ in 0..8 {
            l.update(DT, &audio);
        }
        assert_eq!(l.world.tick(), 8);
        l.seek(0.5);
        l.update(0.05, &audio);
        assert_eq!(l.world.tick(), 4);
        assert_eq!(l.world.last(), 8);
        l.toggle();
        assert_eq!(l.phase(), 1.);
        l.update(DT * 1.5, &audio);
        assert_eq!(l.world.tick(), 5);
        assert_eq!(l.world.last(), 8);
        assert!((l.phase() - 0.5).abs() < 1e-5);
    }
}
