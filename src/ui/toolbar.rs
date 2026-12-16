//! Scene navigation belongs at the left edge, simulation time in the
//! middle, and the view toggles on the right. These groups keep the same
//! order in both live and review modes. Measurements are logical pixels.
use super::*;

const BED: Tint = [0.045, 0.057, 0.069, 1.];
const RATE_LABELS: [&str; 4] = ["1×", "0.5×", "0.25×", "0.1×"];

#[derive(Clone, Copy)]
pub(super) struct Player {
    pub paused: bool,
    pub play: &'static str,
    pub speed: usize,
}

#[derive(Clone, Copy)]
struct Band {
    start: f32,
    end: f32,
    wide: bool,
    full: bool,
}

impl Band {
    fn fit(w: f32, left: f32, right: f32) -> Self {
        let room = right - left;
        let wide = room >= 384.;
        let full = room >= 480.;
        let width = if full {
            462.
        } else if wide {
            364.
        } else {
            244.
        };
        let start = ((w - width) * 0.5).clamp(left, right - width).floor();
        Self {
            start,
            end: start + width,
            wide,
            full,
        }
    }
}

impl Hud {
    pub(super) fn keycap(&mut self, label: &str, cx: f32, cy: f32) {
        self.paint.pill([cx - 10., cy - 10., 20., 20.], 4., LINE);
        self.paint.centered(label, cx, cy - 0.5, 12., true, PAPER);
    }

    fn arrow(&mut self, x: f32, dx: f32) {
        for d in [-1., 1.] {
            self.paint.line(
                [x - 2.5 * dx, 32. + d * 5.],
                [x + 2.5 * dx, 32.],
                1.7,
                QUIET,
            );
        }
    }

    pub(super) fn back(&mut self, label: &str, action: Action, p: Vec2) {
        let r = [12., 12., 142., 40.];
        self.hits.push((action, r));
        self.paint
            .pill(r, 7., if contains(r, p) { LINE } else { HOVER });
        self.arrow(30., -1.);
        self.paint.line([28., 32.], [40., 32.], 1.7, PAPER);
        self.paint.text(label, 50., 31.5, 14., true, PAPER);
    }

    pub(super) fn help_button(&mut self, w: f32, p: Vec2) {
        self.button([w - 50., 12., 40., 40.], Action::Help, p);
        self.paint.disc(w - 30., 32., 11., QUIET);
        self.paint.disc(w - 30., 32., 9.5, BAR);
        self.paint.centered("?", w - 30., 31., 14., true, PAPER);
    }

    pub(super) fn mute_button(&mut self, w: f32, muted: bool, p: Vec2) {
        let r = [w - 92., 12., 38., 40.];
        self.button(r, Action::Mute, p);
        let cx = r[0] + 19.;
        let cy = 32.;
        let ink = if muted { QUIET } else { PAPER };
        self.paint.rect(cx - 9., cy - 3.2, 4.2, 6.4, ink);
        self.paint.triangle(
            [cx - 5.5, cy - 3.2],
            [cx + 0.5, cy - 7.5],
            [cx + 0.5, cy + 7.5],
            ink,
        );
        self.paint.triangle(
            [cx - 5.5, cy - 3.2],
            [cx + 0.5, cy + 7.5],
            [cx - 5.5, cy + 3.2],
            ink,
        );
        if muted {
            self.paint
                .line([cx + 4., cy - 3.2], [cx + 9.5, cy + 3.2], 1.7, QUIET);
            self.paint
                .line([cx + 9.5, cy - 3.2], [cx + 4., cy + 3.2], 1.7, QUIET);
        } else {
            self.paint
                .line([cx + 4., cy - 3.5], [cx + 5.6, cy], 1.6, ACCENT);
            self.paint
                .line([cx + 5.6, cy], [cx + 4., cy + 3.5], 1.6, ACCENT);
            self.paint
                .line([cx + 7., cy - 6.], [cx + 9.2, cy], 1.6, PAPER);
            self.paint
                .line([cx + 9.2, cy], [cx + 7., cy + 6.], 1.6, PAPER);
        }
    }

    pub(super) fn player(&mut self, w: f32, edges: (f32, f32), p: Vec2, state: Player) {
        let bar = Band::fit(w, edges.0, edges.1);
        let button_w = if bar.full { 89. } else { 40. };
        let x = bar.start;
        self.button([x, 12., button_w, 40.], Action::Reset, p);
        for k in 0..18 {
            let point = |i| {
                (vec2(x + 20., 32.) + Vec2::from_angle(-2.85 + i as f32 * 0.285) * 7.).to_array()
            };
            self.paint.line(point(k), point(k + 1), 1.75, PAPER);
        }
        self.paint
            .triangle([x + 12., 23.], [x + 12., 31.], [x + 20., 31.], PAPER);
        if bar.full {
            self.paint.text("Reset", x + 37., 31.5, 14., true, PAPER);
        }
        let x = x + button_w + 4.;
        let play = [x, 12., 96., 40.];
        self.hits.push((Action::Pause, play));
        let hover = contains(play, p);
        let fill = if state.paused {
            if hover {
                [1., 0.84, 0.57, 1.]
            } else {
                ACCENT
            }
        } else if hover {
            LINE
        } else {
            HOVER
        };
        let ink = if state.paused { BAR } else { PAPER };
        self.paint.pill(play, 7., fill);
        let title = if state.paused { state.play } else { "Pause" };
        let icon = x + (96. - self.paint.width(title, 14., true) - 21.) * 0.5;
        if state.paused {
            self.paint
                .triangle([icon, 25.], [icon + 11., 32.], [icon, 39.], ink);
        } else {
            for dx in [0., 7.] {
                self.paint.rect(icon + dx, 25., 3.4, 14., ink);
            }
        }
        self.paint.text(title, icon + 21., 31.5, 14., true, ink);
        let x = x + 100.;
        self.button([x, 12., button_w, 40.], Action::Step, p);
        self.paint
            .triangle([x + 14., 26.], [x + 23., 32.], [x + 14., 38.], PAPER);
        self.paint.rect(x + 25., 26., 2., 12., PAPER);
        if bar.full {
            self.paint.text("Step", x + 36., 31.5, 14., true, PAPER);
        }
        if bar.wide {
            let x = bar.end - 170.;
            self.paint.pill([x, 14., 170., 36.], 7., BED);
            for (i, (label, offset, width)) in
                [(3, 3., 39.), (2, 42., 47.), (1, 89., 40.), (0, 129., 38.)]
                    .into_iter()
                    .enumerate()
            {
                let r = [x + offset, 17., width, 30.];
                self.hits.push((Action::Rate(label), r));
                let selected = state.speed == label;
                if selected || contains(r, p) {
                    self.paint.pill(r, 5., if selected { LINE } else { HOVER });
                }
                self.paint.centered(
                    RATE_LABELS[label],
                    r[0] + width * 0.5,
                    31.5,
                    if i == 1 { 12. } else { 13. },
                    true,
                    if selected { ACCENT } else { QUIET },
                );
            }
        } else {
            let r = [bar.end - 58., 12., 58., 40.];
            self.button(r, Action::Speed, p);
            self.paint.centered(
                RATE_LABELS[state.speed],
                r[0] + 29.,
                31.5,
                14.,
                true,
                ACCENT,
            );
        }
    }

    pub(super) fn header(&mut self, s: &Status, w: f32, p: Vec2) {
        self.hits.push((Action::None, [0., 0., w, TOP]));
        self.paint.rect(0., 0., w, TOP, BAR);
        let watching = s.replay.is_some();
        let word = w >= 1120.;
        let arrows = w >= 884.;
        let spacious = w >= 1152.;
        let left = if watching {
            self.back("Back to live", Action::Replay, p);
            if w >= 900. {
                self.paint
                    .text(s.scene.name(), 174., 31.5, 15., true, QUIET);
                290.
            } else {
                166.
            }
        } else {
            let logo = if word { 122. } else { 40. };
            self.button([10., 12., logo, 40.], Action::Frame, p);
            self.logo(30., 32.);
            if word {
                self.paint.text("Fracture", 51., 31., 18., true, PAPER);
            }
            let x = logo + 20.;
            self.paint.rect(x, 19., 1., 26., LINE);
            let mut x = x + 9.;
            if arrows {
                self.button([x, 12., 32., 40.], Action::Choose(s.scene.offset(-1)), p);
                self.arrow(x + 16., -1.);
                x += 36.;
            }
            let width = if word { 174. } else { 151. };
            let r = [x, 12., width, 40.];
            self.hits.push((Action::Browse, r));
            self.paint
                .pill(r, 7., if contains(r, p) { LINE } else { HOVER });
            for i in 0..2 {
                for j in 0..2 {
                    self.paint
                        .rect(x + 12. + i as f32 * 8., 25. + j as f32 * 8., 6., 6., ACCENT);
                }
            }
            self.paint.centered(
                s.scene.name(),
                x + width * 0.5 + 5.,
                31.5,
                if word { 15. } else { 14. },
                true,
                PAPER,
            );
            let k = x + width - 16.;
            self.paint.line([k - 4., 30.], [k, 34.], 1.6, QUIET);
            self.paint.line([k, 34.], [k + 4., 30.], 1.6, QUIET);
            x += width + 4.;
            if arrows {
                self.button([x, 12., 32., 40.], Action::Choose(s.scene.offset(1)), p);
                self.arrow(x + 16., 1.);
                x += 36.;
            }
            x + 6.
        };

        self.help_button(w, p);
        self.mute_button(w, s.muted, p);
        let mut x = w - 96.;
        let view = if s.first_person {
            if spacious {
                "First person"
            } else {
                "Fly"
            }
        } else {
            "Orbit"
        };
        for (title, action, key, wide, compact) in [
            (view, Action::Camera, "V", 124., 56.),
            ("Replay", Action::Replay, "L", 98., 60.),
            ("Gravity", Action::Lab, "G", 104., 68.),
        ] {
            if watching && action != Action::Camera {
                continue;
            }
            let width = if spacious { wide } else { compact };
            x -= width;
            self.button([x, 12., width, 40.], action, p);
            let ink = if action == Action::Replay {
                if s.available {
                    ACCENT
                } else {
                    QUIET
                }
            } else {
                PAPER
            };
            if spacious {
                let tw = self.paint.width(title, 14., true);
                let start = x + (width - 28. - tw) * 0.5;
                self.paint.text(title, start, 31.5, 14., true, ink);
                self.keycap(key, start + tw + 18., 32.);
            } else {
                self.paint
                    .centered(title, x + width * 0.5, 31.5, 14., true, ink);
            }
            x -= 4.;
        }
        self.player(
            w,
            (left, x),
            p,
            Player {
                paused: s.paused,
                play: if s.replay.is_some_and(|r| r.position >= r.duration) {
                    "Play"
                } else {
                    "Resume"
                },
                speed: s.speed,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_keeps_clear_of_navigation_and_tools() {
        for width in 780..=4096 {
            let w = width as f32;
            let left = if width >= 1120 {
                407.
            } else if width >= 884 {
                302.
            } else {
                230.
            };
            let right = w - if width >= 1152 { 434. } else { 292. };
            let b = Band::fit(w, left, right);
            assert!(b.start >= left && b.end <= right);
        }
    }
}
