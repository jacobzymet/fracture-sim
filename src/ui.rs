use crate::paint::{Paint, Tint};
use glam::{vec2, Vec2};
use miniquad::{Context, RenderPass};
use physics_destruction_sim::{
    grid::Scene,
    sim::{Stats, MAX_SIZE, MIN_SIZE},
};

const BAR: Tint = [0.093, 0.105, 0.115, 1.];
const PAPER: Tint = [0.957, 0.960, 0.951, 1.];
const QUIET: Tint = [0.711, 0.740, 0.757, 1.];
const LINE: Tint = [0.255, 0.275, 0.285, 1.];
const HOVER: Tint = [0.178, 0.195, 0.211, 1.];
const ACCENT: Tint = [0.992, 0.752, 0.330, 1.];
const TOP: f32 = 56.;
const FOOT: f32 = 68.;
pub const SPEEDS: [f32; 4] = [1., 0.5, 0.25, 0.1];

type Rect = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    View,
    None,
    Choose(Scene),
    Pause,
    Reset,
    Step,
    Speed,
    Size,
    Smaller,
    Bigger,
    Help,
    Frame,
}

#[derive(Clone, Copy)]
pub struct Status {
    pub stats: Stats,
    pub scene: Scene,
    pub paused: bool,
    pub size: f32,
    pub speed: usize,
    pub fps: u32,
    pub show_help: bool,
    pub hidden: bool,
}

fn contains(r: Rect, p: Vec2) -> bool {
    p.x >= r[0] && p.y >= r[1] && p.x <= r[0] + r[2] && p.y <= r[1] + r[3]
}

fn thousands(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", n / 1000, n % 1000)
    }
}

pub fn scale(extent: Vec2, dpi: f32) -> f32 {
    dpi.min(extent.x / 780.).min(extent.y / 440.).max(0.01)
}

pub struct Hud {
    paint: Paint,
    hits: Vec<(Action, Rect)>,
    track: Rect,
}

impl Hud {
    pub fn new(ctx: &mut Context) -> Self {
        Self {
            paint: Paint::new(ctx),
            hits: Vec::new(),
            track: [0.; 4],
        }
    }

    pub fn hit(&self, p: Vec2) -> Action {
        self.hits
            .iter()
            .rev()
            .find_map(|(action, r)| contains(*r, p).then_some(*action))
            .unwrap_or(Action::View)
    }

    pub fn size_at(&self, x: f32) -> f32 {
        let fraction = ((x - self.track[0]) / self.track[2].max(1.)).clamp(0., 1.);
        (((MIN_SIZE + (MAX_SIZE - MIN_SIZE) * fraction) * 20.).round() / 20.)
            .clamp(MIN_SIZE, MAX_SIZE)
    }

    fn button(&mut self, r: Rect, action: Action, p: Vec2) -> bool {
        self.hits.push((action, r));
        if contains(r, p) {
            self.paint.pill(r, 5., HOVER);
            true
        } else {
            false
        }
    }

    fn logo(&mut self, x: f32, y: f32) {
        let g = &mut self.paint;
        let a = [x, y - 12.];
        let b = [x + 11., y - 6.];
        let c = [x, y];
        let d = [x - 11., y - 6.];
        g.triangle(a, b, c, ACCENT);
        g.triangle(a, c, d, ACCENT);
        for side in [-1., 1.] {
            let edge = x + side * 11.;
            let middle = x + side * 1.;
            let shade = if side < 0. { PAPER } else { QUIET };
            g.triangle([edge, y - 4.], [middle, y + 1.7], [edge, y + 6.], shade);
            g.triangle([middle, y + 1.7], [middle, y + 11.6], [edge, y + 6.], shade);
        }
    }

    fn header(&mut self, s: &Status, w: f32, p: Vec2) {
        self.hits.push((Action::None, [0., 0., w, TOP]));
        let compact = w < 1000.;
        self.paint.rect(0., 0., w, TOP, BAR);
        self.button(
            [12., 9., if compact { 36. } else { 128. }, 38.],
            Action::Frame,
            p,
        );
        self.logo(31., 28.);
        if !compact {
            self.paint.text("Fracture", 53., 27., 18., true, PAPER);
        }
        let mut x = if compact { 56. } else { 152. };
        self.paint.rect(x, 15., 1., 26., LINE);
        x += if compact { 6. } else { 17. };
        for scene in Scene::ALL {
            let label = scene.name();
            let full = self.paint.width(label, 14., true) + if compact { 23. } else { 34. };
            let selected = s.scene == scene;
            let hover = self.button([x, 10., full, 36.], Action::Choose(scene), p);
            self.paint.centered(
                label,
                x + full * 0.5,
                27.,
                14.,
                true,
                if hover || selected { PAPER } else { QUIET },
            );
            if selected {
                self.paint.rect(x + 11., TOP - 3., full - 22., 3., ACCENT);
            }
            x += full + if compact { 0. } else { 3. };
        }

        let q = w - 34.;
        self.button([q - 17., 11., 34., 34.], Action::Help, p);
        self.paint.disc(q, 28., 10., LINE);
        self.paint.centered("?", q, 27.5, 14., true, PAPER);
        let x = w - 158.;
        let r = [x, 11., 94., 34.];
        self.hits.push((Action::Pause, r));
        let fill = if contains(r, p) {
            [1., 0.82, 0.50, 1.]
        } else {
            ACCENT
        };
        self.paint.pill(r, 5., fill);
        if s.paused {
            self.paint
                .triangle([x + 12., 22.], [x + 22., 28.], [x + 12., 34.], BAR);
        } else {
            self.paint.rect(x + 17., 22., 3., 12., BAR);
            self.paint.rect(x + 23., 22., 3., 12., BAR);
        }
        self.paint.text(
            if s.paused { "Resume" } else { "Pause" },
            x + if s.paused { 29. } else { 35. },
            27.,
            14.,
            true,
            BAR,
        );

        self.button([x - 76., 10., 69., 36.], Action::Step, p);
        self.paint
            .triangle([x - 67., 22.], [x - 58., 28.], [x - 67., 34.], PAPER);
        self.paint.rect(x - 57., 22., 2., 12., PAPER);
        self.paint.text("Step", x - 49., 27., 14., true, PAPER);
        self.button([x - 145., 10., 64., 36.], Action::Speed, p);
        self.paint.centered(
            ["1×", "0.5×", "0.25×", "0.1×"][s.speed],
            x - 113.,
            27.,
            14.,
            true,
            PAPER,
        );
        self.paint.rect(x - 149., 15., 1., 26., LINE);
        self.button([x - 240., 10., 83., 36.], Action::Reset, p);
        let ox = x - 222.;
        for k in 0..19 {
            let point =
                |i| (vec2(ox, 28.) + Vec2::from_angle(-2.65 + i as f32 * 0.29) * 6.5).to_array();
            self.paint.line(point(k), point(k + 1), 1.7, PAPER);
        }
        self.paint
            .triangle([ox - 8., 20.], [ox - 8., 27.], [ox - 1., 26.], PAPER);
        self.paint.text("Reset", x - 207., 27., 14., true, PAPER);
    }

    fn footer(&mut self, s: &Status, extent: Vec2, p: Vec2) {
        let (w, y) = (extent.x, extent.y - FOOT);
        self.hits.push((Action::None, [0., y, w, FOOT]));
        self.paint.rect(0., y, w, FOOT, BAR);
        let c = y + 34.;
        let compact = w < 1100.;
        let rail = if compact { 112. } else { 155. };
        let start = if compact { 138. } else { 153. };
        self.paint
            .text("Sphere size", 20., c - 1., 14., true, PAPER);
        self.button([start - 36., c - 15., 30., 30.], Action::Smaller, p);
        self.paint
            .line([start - 27., c], [start - 15., c], 1.6, QUIET);
        self.button([start + rail + 6., c - 15., 30., 30.], Action::Bigger, p);
        self.paint
            .line([start + rail + 15., c], [start + rail + 27., c], 1.6, QUIET);
        self.paint.line(
            [start + rail + 21., c - 6.],
            [start + rail + 21., c + 6.],
            1.6,
            QUIET,
        );
        self.track = [start, c - 14., rail, 28.];
        let hit = [start - 5., c - 14., rail + 10., 28.];
        self.hits.push((Action::Size, hit));
        let fill = rail * (s.size - MIN_SIZE) / (MAX_SIZE - MIN_SIZE);
        self.paint.rect(start, c - 1.5, rail, 3., LINE);
        self.paint.rect(start, c - 1.5, fill, 3., ACCENT);
        self.paint.disc(
            start + fill,
            c,
            if contains(hit, p) { 8. } else { 6.5 },
            PAPER,
        );
        let value = if (s.size * 10. - (s.size * 10.).round()).abs() < 0.0001 {
            format!("{:.1}", s.size)
        } else {
            format!("{:.2}", s.size)
        };
        self.paint
            .text(&value, start + rail + 43., c - 1., 15., true, ACCENT);
        let end = start + rail + 96.;
        let st = s.stats;
        let layout = if w < 900. {
            [92., 89., 103., 81., 56.]
        } else {
            [102., 100., 119., 98., 63.]
        };
        let mut x = w - layout.iter().sum::<f32>();
        if x - end > 283. {
            self.paint.rect(end, c - 13., 1., 26., LINE);
            let text = if w > 1330. {
                "Click to launch   ·   Drag to orbit   ·   Scroll to zoom"
            } else {
                "Click to launch   ·   Drag to orbit"
            };
            self.paint
                .centered(text, (x + end - 18.) * 0.5, c - 1., 13., false, QUIET);
        }
        self.paint.rect(x - 17., c - 13., 1., 26., LINE);
        for ((label, value), width) in [
            ("Blocks", thousands(st.total)),
            ("Fractured", thousands(st.broken)),
            ("Unsupported", thousands(st.unsupported)),
            ("Awake", thousands(st.active)),
            (
                "FPS",
                if s.fps == 0 {
                    "–".into()
                } else {
                    s.fps.to_string()
                },
            ),
        ]
        .into_iter()
        .zip(layout)
        {
            self.paint.text(label, x, c - 11., 12., false, QUIET);
            self.paint.text(&value, x, c + 10., 16., true, PAPER);
            x += width;
        }
    }

    fn help(&mut self, extent: Vec2, mouse: Vec2) {
        let w = 486.;
        let h = 384.;
        let x = (extent.x - w) * 0.5;
        let y = (extent.y - h) * 0.5;
        self.hits.push((Action::Help, [0., 0., extent.x, extent.y]));
        self.hits.push((Action::None, [x, y, w, h]));
        self.paint
            .rect(0., 0., extent.x, extent.y, [0.035, 0.04, 0.05, 0.45]);
        self.paint.pill([x, y, w, h], 10., BAR);
        self.paint
            .text("Controls", x + 24., y + 31., 19., true, PAPER);
        self.button([x + w - 54., y + 13., 36., 36.], Action::Help, mouse);
        self.paint
            .centered("×", x + w - 36., y + 30., 23., false, PAPER);
        self.paint.rect(x + 24., y + 58., w - 48., 1., LINE);
        for (i, (name, key)) in [
            ("Launch a sphere", "Click"),
            ("Orbit", "Drag or arrow keys"),
            ("Pan", "Shift + drag or middle drag"),
            ("Zoom", "Scroll or + / −"),
            ("Change sphere size", "[ and ]"),
            ("Pause / advance one step", "Space / period"),
            ("Change speed", "T"),
            ("Switch scene", "1 to 4"),
            ("Reset / reframe view", "R / F"),
            ("Hide controls / show this guide", "H / ?"),
        ]
        .iter()
        .enumerate()
        {
            let cy = y + 84. + i as f32 * 29.;
            self.paint.text(name, x + 24., cy, 14., false, QUIET);
            self.paint.text(
                key,
                x + w - 24. - self.paint.width(key, 14., true),
                cy,
                14.,
                true,
                PAPER,
            );
        }
    }

    pub fn draw(
        &mut self,
        ctx: &mut Context,
        s: &Status,
        extent: Vec2,
        mouse: Vec2,
        target: Option<RenderPass>,
    ) {
        self.hits.clear();
        if !s.hidden {
            self.header(s, extent.x, mouse);
            self.footer(s, extent, mouse);
        }
        if s.show_help {
            self.help(extent, mouse);
        }
        self.paint.submit(ctx, extent, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_keeps_a_minimum_logical_area() {
        for (w, h, dpi) in [(1440., 900., 1.), (1200., 800., 2.), (660., 400., 1.)] {
            let size = vec2(w, h);
            let logical = size / scale(size, dpi);
            assert!(logical.x >= 779.9 && logical.y >= 439.9);
        }
        assert_eq!(thousands(189390), "189,390");
    }
}
