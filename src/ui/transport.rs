//! Transport controls and in-context guidance for the two independent clocks.
use super::*;
use std::time::Instant;

#[derive(Clone, Copy)]
pub struct Transport {
    pub position: f32,
    pub duration: f32,
    pub first_break: Option<f32>,
}

const START: f32 = 176.;
const END: f32 = 218.;

pub fn scrub_fraction(width: f32, x: f32) -> f32 {
    ((x - START) / (width - START - END).max(1.)).clamp(0., 1.)
}

fn alpha([r, g, b, a]: Tint, t: f32) -> Tint {
    [r, g, b, a * t]
}

impl Hud {
    pub(super) fn replay_button(&mut self, s: &Status, p: Vec2, right: f32, left: f32) -> f32 {
        let wide = right - left >= 106.;
        let w = if wide { 98. } else { 68. };
        let x = right - w - 4.;
        let r = [x, 10., w, 36.];
        let hovered = self.button(r, Action::Replay, p);
        let ink = if !s.available {
            QUIET
        } else if hovered {
            PAPER
        } else {
            ACCENT
        };
        self.paint.centered(
            "Replay",
            x + if wide { 35. } else { w * 0.5 },
            27.,
            14.,
            true,
            ink,
        );
        if wide {
            self.paint.pill([x + 70., 18., 18., 20.], 3., LINE);
            self.paint.centered("L", x + 79., 27.5, 11., true, PAPER);
        }
        x
    }
    pub(super) fn return_button(&mut self, s: &Status, p: Vec2) -> f32 {
        let r = [12., 10., 141., 36.];
        self.hits.push((Action::Replay, r));
        self.paint
            .pill(r, 5., if contains(r, p) { LINE } else { HOVER });
        for d in [-1., 1.] {
            self.paint.line([26., 28.], [31., 28. + d * 5.], 1.6, PAPER);
        }
        self.paint.line([26., 28.], [38., 28.], 1.6, PAPER);
        self.paint.text("Back to live", 45., 27., 14., true, PAPER);
        self.paint.pill([125., 18., 18., 20.], 3., LINE);
        self.paint.centered("L", 134., 27.5, 11., true, PAPER);
        self.paint
            .centered(s.scene.name(), 214., 27., 14., true, QUIET);
        275.
    }
    pub(super) fn timeline(&mut self, replay: Transport, extent: Vec2, p: Vec2) {
        let w = extent.x;
        let y = extent.y - FOOT;
        let rail = w - START - END;
        let center = extent.y - 28.;
        let progress = (replay.position / replay.duration).clamp(0., 1.);
        let pos = START + progress * rail;
        self.hits.push((Action::None, [0., y, w, FOOT]));
        self.paint.rect(0., y, w, FOOT, BAR);
        self.paint.text("Replay", 20., y + 21., 15., true, ACCENT);
        self.paint.text(
            &format!("{:.2} / {:.2} s", replay.position, replay.duration),
            20.,
            y + 44.,
            14.,
            true,
            PAPER,
        );
        let r = [START - 10., center - 18., rail + 20., 36.];
        self.hits.push((Action::Scrub, r));
        self.paint.rect(START, center - 2., rail, 4., LINE);
        self.paint.rect(START, center - 2., pos - START, 4., ACCENT);
        self.paint.text(
            if rail > 430. {
                "Drag to scrub    ·    Comma / period to step    ·    T for slow motion"
            } else {
                "Drag to scrub    ·    T for slow motion"
            },
            START,
            y + 16.,
            12.,
            false,
            QUIET,
        );
        if let Some(t) = replay.first_break {
            let x = START + t * rail / replay.duration;
            self.paint.triangle(
                [x - 4., center + 12.],
                [x, center + 6.],
                [x + 4., center + 12.],
                ACCENT,
            );
        }
        self.paint
            .disc(pos, center, if contains(r, p) { 7.5 } else { 6. }, PAPER);
        let event = [w - 198., y + 15., 100., 38.];
        if replay.first_break.is_some() {
            self.button(event, Action::FirstBreak, p);
            self.paint
                .centered("First break", w - 148., y + 34., 14., true, PAPER);
        }
        for (action, x, d) in [
            (Action::Previous, w - 74., -1.),
            (Action::Step, w - 33., 1.),
        ] {
            self.button([x - 18., y + 15., 36., 38.], action, p);
            let c = y + 34.;
            self.paint.triangle(
                [x - d * 5., c - 7.],
                [x + d * 4., c],
                [x - d * 5., c + 7.],
                PAPER,
            );
            self.paint.rect(x + d * 6. - 1., c - 7., 2., 14., PAPER);
        }
    }

    pub(super) fn guidance(&mut self, s: &Status, extent: Vec2, p: Vec2) {
        let hit = self.hit(p);
        let watching = s.replay.is_some();
        let text = match hit {
            Action::Camera if s.first_person => Some("V   ·   Return to orbit"),
            Action::Camera => Some("V   ·   Switch to first person"),
            Action::Browse => Some("Tab   ·   Browse all 12 scenes"),
            Action::Choose(scene) if scene == s.scene.offset(1) => {
                Some("Page Down   ·   Next scene")
            }
            Action::Choose(_) => Some("Page Up   ·   Previous scene"),
            Action::Help => Some("?   ·   Keyboard and mouse controls"),
            Action::Pause if s.paused => Some("Space   ·   Play"),
            Action::Pause => Some("Space   ·   Pause"),
            Action::Frame => Some("F   ·   Fit the whole scene"),
            Action::Reset if watching => Some("R   ·   Rewind to the start"),
            Action::Reset => Some("R   ·   Rebuild blocks     Shift + R   ·   Start over"),
            Action::Replay if watching => Some("L   ·   Return to the live scene and camera"),
            Action::Replay if !s.available && s.paused && s.stats.launches > 0 => {
                Some("Resume or step to record the launch")
            }
            Action::Replay if !s.available => Some("Launch a sphere to record a replay"),
            Action::Replay => Some("L   ·   Review the latest launch in 3D"),
            Action::Previous => Some("Comma   ·   Previous recorded frame"),
            Action::FirstBreak => Some("Pause at the first fracture"),
            Action::Step if watching => Some("Period   ·   Next recorded frame"),
            Action::Step => Some("Period   ·   Pause and advance one tick"),
            Action::Speed => Some("T   ·   Cycle playback speed"),
            Action::Effect(style) => Some(style.hint()),
            Action::Change(Param::Size) => Some("[ / ]   ·   Size     Right-click to restore"),
            Action::Change(Param::Velocity) => Some("J / K   ·   Speed     Right-click to restore"),
            Action::Change(Param::Weight) => Some("N / M   ·   Weight     Right-click to restore"),
            _ => None,
        };
        if let Some(text) = text {
            if !self.hovered.is_some_and(|(item, _)| item == hit) {
                self.hovered = Some((hit, Instant::now()));
            }
            let age = self.hovered.unwrap().1.elapsed().as_secs_f32();
            if age > 0.48 {
                let low = p.y > extent.y - FOOT;
                let cy = if low {
                    extent.y - FOOT - 26.
                } else {
                    TOP + 26.
                };
                self.label(text, p.x, cy, extent.x, ((age - 0.48) * 9.).min(1.));
                return;
            }
        } else {
            self.hovered = None;
        }
        if let Some((message, t)) = s.notice {
            self.label(message, extent.x * 0.5, extent.y - FOOT - 31., extent.x, t);
        } else if s.first_person && !s.captured {
            self.label(
                "Click to resume looking around     ·     V for orbit",
                extent.x * 0.5,
                extent.y - FOOT - 31.,
                extent.x,
                1.,
            );
        }
    }

    fn label(&mut self, text: &str, cx: f32, cy: f32, width: f32, t: f32) {
        let w = (self.paint.width(text, 13., true) + 30.).ceil();
        let x = (cx - w * 0.5)
            .clamp(12., (width - 12. - w).max(12.))
            .round();
        self.paint
            .pill([x, cy - 17., w, 34.], 5., alpha(BAR, 0.93 * t));
        self.paint
            .centered(text, x + w * 0.5, cy - 0.5, 13., true, alpha(PAPER, t));
    }

    pub(super) fn help(&mut self, extent: Vec2, mouse: Vec2, watching: bool) {
        let w = (extent.x - 48.).clamp(730., 846.);
        let h = (extent.y - 44.).clamp(390., 446.);
        let x = ((extent.x - w) * 0.5).floor();
        let y = ((extent.y - h) * 0.5).floor();
        self.hits.push((Action::Help, [0., 0., extent.x, extent.y]));
        self.hits.push((Action::None, [x, y, w, h]));
        self.paint
            .rect(0., 0., extent.x, extent.y, [0.035, 0.04, 0.05, 0.5]);
        self.paint.pill([x, y, w, h], 10., BAR);
        self.paint.text(
            if watching {
                "Replay controls"
            } else {
                "Controls"
            },
            x + 22.,
            y + 31.,
            19.,
            true,
            PAPER,
        );
        self.button([x + w - 54., y + 13., 36., 36.], Action::Help, mouse);
        for d in [-1., 1.] {
            self.paint.line(
                [x + w - 42., y + 31. - 6. * d],
                [x + w - 30., y + 31. + 6. * d],
                1.7,
                PAPER,
            );
        }
        self.paint.rect(x + 22., y + 59., w - 44., 1., LINE);
        let view = [
            ("Orbit / first person", "V"),
            ("Orbit / pan", "Drag / Shift + drag"),
            ("Zoom in orbit", "Scroll or + / −"),
            ("Fly along view / strafe", "W S / A D"),
            ("Down / up / faster", "Q / E / Shift"),
            ("Free the mouse", "Esc or right-click"),
            ("Resume mouse look", "Click in view"),
            ("Frame the scene", "F"),
            ("Hide the interface", "H"),
            ("Show / close controls", "? or F1"),
        ];
        let live = [
            ("Launch a sphere", "Click"),
            ("Size / speed / weight", "[ ] / J K / N M"),
            ("Reset sphere settings", "Backspace"),
            ("Pause / resume", "Space"),
            ("Pause and step", "Period"),
            ("Slow time", "T"),
            ("Instant replay", "L"),
            ("Choose / cycle scenes", "Tab / Page Up or Down"),
            ("Burst off / 1 / 2 / 3", "B"),
            ("Rebuild / start over", "R / Shift + R"),
        ];
        let replay = [
            ("Return to live", "L"),
            ("Play / pause", "Space"),
            ("Rewind", "R"),
            ("Previous / next frame", "Comma / period"),
            ("Slow playback", "T"),
            ("Jump to any moment", "Drag the timeline"),
            ("Pause at first fracture", "First break"),
            ("", ""),
            ("", ""),
            ("", ""),
        ];
        let second = if watching { replay } else { live };
        let size = if w > 810. { 14. } else { 13. };
        for (i, (label, rows)) in [
            ("Camera", view),
            (if watching { "Replay" } else { "Sandbox" }, second),
        ]
        .into_iter()
        .enumerate()
        {
            let left = x + 22. + w * 0.5 * i as f32;
            let right = left + w * 0.5 - 44.;
            self.paint.text(label, left, y + 84., 15., true, ACCENT);
            let step = (h - 137.) / 9.;
            for (row, (name, key)) in rows.into_iter().enumerate() {
                let cy = y + 110. + row as f32 * step;
                self.paint.text(name, left, cy, size, false, QUIET);
                self.paint.text(
                    key,
                    right - self.paint.width(key, size, true),
                    cy,
                    size,
                    true,
                    PAPER,
                );
            }
        }
        if watching {
            self.paint.text(
                "The live scene stays paused during replay.",
                x + w * 0.5 + 22.,
                y + h - 56.,
                size,
                false,
                QUIET,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_maps_the_complete_recording_and_clamps_drags() {
        for width in [780., 1028., 1280., 3840.] {
            assert_eq!(scrub_fraction(width, -100.), 0.);
            assert_eq!(scrub_fraction(width, START), 0.);
            assert!((scrub_fraction(width, (START + width - END) * 0.5) - 0.5).abs() < 1e-6);
            assert_eq!(scrub_fraction(width, width - END), 1.);
            assert_eq!(scrub_fraction(width, width + 100.), 1.);
        }
    }
}
