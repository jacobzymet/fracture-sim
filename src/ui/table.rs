//! Playback and layout selection for the separate gravity tabletop.
use super::{toolbar::Player, *};

#[derive(Clone, Copy)]
pub struct TableStatus {
    pub layout: Arrangement,
    pub centers: [Option<Vec2>; 2],
    pub tick: usize,
    pub last: usize,
    pub ended: bool,
    pub paused: bool,
    pub speed: usize,
    pub hidden: bool,
    pub help: bool,
    pub muted: bool,
}

fn timeline(width: f32) -> (f32, f32) {
    let start = if width >= 930. { 488. } else { 424. };
    (start, width - start - 118.)
}

pub fn table_fraction(width: f32, x: f32) -> f32 {
    let (start, rail) = timeline(width);
    ((x - start) / rail).clamp(0., 1.)
}

impl Hud {
    pub fn draw_lab(
        &mut self,
        ctx: &mut Context,
        size: Vec2,
        p: Vec2,
        target: Option<RenderPass>,
        s: TableStatus,
    ) {
        self.hits.clear();
        self.hovered = None;
        let w = size.x;
        let wide = w >= 930.;
        if !s.hidden && !s.help {
            self.hits.push((Action::None, [0., 0., w, TOP]));
            self.paint.rect(0., 0., w, TOP, BAR);
            self.back("Sandbox", Action::Lab, p);
            self.paint.text("Gravity", 172., 31.5, 17., true, ACCENT);
            self.help_button(w, p);
            self.mute_button(w, s.muted, p);
            self.button([w - 178., 12., 80., 40.], Action::Frame, p);
            self.paint
                .centered("Fit view", w - 138., 31.5, 14., true, PAPER);
            self.player(
                w,
                (246., w - 188.),
                p,
                Player {
                    paused: s.paused,
                    play: if s.ended {
                        "Replay"
                    } else if s.tick == 0 {
                        "Play"
                    } else {
                        "Resume"
                    },
                    speed: s.speed,
                },
            );
            let y = size.y - FOOT;
            self.hits.push((Action::None, [0., y, w, FOOT]));
            self.paint.rect(0., y, w, FOOT, BAR);
            let cy = y + FOOT * 0.5;
            let tab = if wide { 91. } else { 78. };
            for (i, a) in Arrangement::ALL.into_iter().enumerate() {
                let x = 12. + i as f32 * (tab + 4.);
                let r = [x, cy - 20., tab, 40.];
                let selected = s.layout == a;
                self.hits.push((Action::Layout(a), r));
                if selected || contains(r, p) {
                    self.paint.pill(r, 7., if selected { LINE } else { HOVER });
                }
                self.paint.centered(
                    a.name(),
                    x + tab * 0.5 - if wide { 12. } else { 0. },
                    cy - 0.5,
                    14.,
                    true,
                    if selected { ACCENT } else { PAPER },
                );
                if wide {
                    self.paint.centered(
                        ["1", "2", "3", "4", "5"][i],
                        x + tab - 18.,
                        cy - 0.5,
                        12.,
                        true,
                        QUIET,
                    );
                }
            }
            let (start, rail) = timeline(w);
            let hint = if rail < 282. && s.last > 0 && !s.ended {
                if s.paused {
                    "Paused"
                } else {
                    "Playing"
                }
            } else if s.ended {
                "End of run"
            } else if s.last == 0 && rail >= 470. {
                match s.layout {
                    Arrangement::Spiral => "Press Space to let the first domino tip.",
                    Arrangement::Balance => "Press Space to drop one tile onto the seesaw.",
                    Arrangement::Cascade => "Press Space to release 72 blocks onto the ramps.",
                    Arrangement::Ballast => "Same mass, different balance. Press Space to compare.",
                    Arrangement::Drop => "Same drop, different bounce. Press Space to release.",
                }
            } else if s.last == 0 {
                "Press Space to play"
            } else if s.tick < s.last {
                "Recorded playback"
            } else if s.paused {
                "Paused · drag to rewind"
            } else {
                "Recording · drag to rewind"
            };
            self.paint.text(hint, start, cy - 12., 13., false, QUIET);
            let now = s.tick as f32 * physics_destruction_sim::sim::DT;
            let clock = if s.tick < s.last {
                format!(
                    "{now:.2} / {:.2} s",
                    s.last as f32 * physics_destruction_sim::sim::DT
                )
            } else {
                format!("{now:.2} s")
            };
            self.paint.text(
                &clock,
                start + rail - self.paint.width(&clock, 13., true),
                cy - 12.,
                13.,
                true,
                PAPER,
            );
            self.paint.rect(start, cy + 9., rail, 4., LINE);
            if s.last > 0 {
                let x = rail * s.tick as f32 / s.last as f32;
                self.hits
                    .push((Action::Scrub, [start - 8., cy - 4., rail + 16., 32.]));
                self.paint.rect(start, cy + 9., x, 4., ACCENT);
                self.paint.disc(start + x, cy + 11., 6., PAPER);
            }
            for (action, x, d) in [
                (Action::Previous, w - 73., -1.),
                (Action::Step, w - 31., 1.),
            ] {
                self.button([x - 19., cy - 20., 38., 40.], action, p);
                self.paint.triangle(
                    [x - d * 5., cy - 7.],
                    [x + d * 4., cy],
                    [x - d * 5., cy + 7.],
                    PAPER,
                );
                self.paint.rect(x + d * 6. - 1., cy - 7., 2., 14., PAPER);
            }
        }
        if !s.hidden && !s.help {
            for p in s.centers.into_iter().flatten() {
                self.paint.disc(p.x, p.y, 6.5, BAR);
                self.paint.disc(p.x, p.y, 4.4, ACCENT);
            }
            if s.layout == Arrangement::Drop {
                self.paint.pill([12., 77., 223., 58.], 6., BAR);
                self.paint
                    .text("Two blocks · 2.4 m drop", 24., 95., 14., true, PAPER);
                self.paint
                    .text("Earth gravity · air drag off", 24., 119., 13., false, QUIET);
            }
            if s.layout == Arrangement::Ballast {
                self.paint.pill([12., 77., 190., 32.], 6., BAR);
                self.paint.disc(28., 93., 4., ACCENT);
                self.paint
                    .text("Center of mass", 40., 93., 13., true, PAPER);
            }
        }
        if s.help {
            let x = (w - 540.) * 0.5;
            let y = (size.y - 366.) * 0.5;
            self.hits.push((Action::Help, [0., 0., w, size.y]));
            self.hits.push((Action::None, [x, y, 540., 366.]));
            self.paint.rect(0., 0., w, size.y, [0.03, 0.04, 0.05, 0.57]);
            self.paint.pill([x, y, 540., 366.], 12., BAR);
            self.paint
                .text("Gravity", x + 24., y + 34., 20., true, PAPER);
            self.button([x + 449., y + 14., 72., 40.], Action::Help, p);
            self.paint
                .text("Close", x + 464., y + 34., 14., true, QUIET);
            self.paint.text(
                "Only gravity and contact move these tiles. Your sandbox is on hold.",
                x + 24.,
                y + 70.,
                14.,
                false,
                QUIET,
            );
            for (i, (label, key)) in [
                ("Choose a layout", "1 / 2 / 3 / 4 / 5"),
                ("Play or pause", "Space"),
                ("Previous / next tick", "Comma / period"),
                ("Rewind / slow motion", "R / T"),
                ("Orbit / pan", "Drag / Shift + drag"),
                ("Zoom / fit view", "Scroll / F"),
                ("Hide controls / mute sound", "H / U"),
                ("Return to sandbox", "G or Esc"),
            ]
            .into_iter()
            .enumerate()
            {
                let cy = y + 111. + i as f32 * 31.;
                self.shortcut(label, key, x + 24., x + 516., cy, 14.);
            }
        }
        self.paint.submit(ctx, size, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_maps_across_both_table_layouts() {
        for width in [780., 929., 930., 1280., 3600.] {
            let (start, rail) = timeline(width);
            assert!(rail >= 225.);
            for (x, expected) in [
                (start - 1., 0.),
                (start + rail * 0.25, 0.25),
                (start + rail + 9., 1.),
            ] {
                assert!((table_fraction(width, x) - expected).abs() < 0.0001);
            }
        }
    }
}
