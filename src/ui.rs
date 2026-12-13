use crate::paint::{Paint, Tint};
use glam::{vec2, Vec2};
use miniquad::{Context, RenderPass};
use physics_destruction_sim::{
    grid::Scene,
    sim::{Detail, Sphere, Stats},
};

const BAR: Tint = [0.093, 0.105, 0.115, 1.];
const PAPER: Tint = [0.957, 0.960, 0.951, 1.];
const QUIET: Tint = [0.711, 0.740, 0.757, 1.];
const LINE: Tint = [0.255, 0.275, 0.285, 1.];
const HOVER: Tint = [0.178, 0.195, 0.211, 1.];
const ACCENT: Tint = [0.992, 0.752, 0.330, 1.];
const TOP: f32 = 56.;
const FOOT: f32 = 68.;

pub fn vertical_fit(height: f32) -> f32 {
    (1. - 2. * (FOOT.max(TOP) + 10.) / height).clamp(0.5, 0.76)
}
pub const SPEEDS: [f32; 4] = [1., 0.5, 0.25, 0.1];

type Rect = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Param {
    Size,
    Velocity,
    Weight,
}
impl Param {
    const ALL: [Param; 3] = [Param::Size, Param::Velocity, Param::Weight];
    fn range(self) -> (f32, f32) {
        match self {
            Self::Size => Sphere::SIZE,
            Self::Velocity => Sphere::SPEED,
            Self::Weight => Sphere::WEIGHT,
        }
    }
    fn read(self, s: Sphere) -> f32 {
        match self {
            Self::Size => s.radius,
            Self::Velocity => s.speed,
            Self::Weight => s.weight,
        }
    }
    fn assign(self, s: &mut Sphere, x: f32) {
        let (min, max) = self.range();
        let n = ((x * 20.).round() / 20.).clamp(min, max);
        match self {
            Self::Size => s.radius = n,
            Self::Velocity => s.speed = n,
            Self::Weight => s.weight = n,
        }
    }
    pub fn step(self, s: &mut Sphere, delta: f32) {
        self.assign(
            s,
            self.read(*s) + delta * if self == Self::Velocity { 0.05 } else { 0.1 },
        );
    }
    fn name(self) -> &'static str {
        match self {
            Self::Size => "Size",
            Self::Velocity => "Speed",
            Self::Weight => "Weight",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    View,
    None,
    Choose(Scene),
    Detail(Detail),
    Browse,
    Pause,
    Reset,
    Step,
    Speed,
    Change(Param),
    Camera,
    Help,
    Frame,
}

#[derive(Clone, Copy)]
pub struct Status {
    pub stats: Stats,
    pub scene: Scene,
    pub selection: Detail,
    pub paused: bool,
    pub sphere: Sphere,
    pub first_person: bool,
    pub captured: bool,
    pub speed: usize,
    pub fps: u32,
    pub show_help: bool,
    pub browsing: Option<Scene>,
    pub hidden: bool,
}

fn contains(r: Rect, p: Vec2) -> bool {
    p.x >= r[0] && p.y >= r[1] && p.x <= r[0] + r[2] && p.y <= r[1] + r[3]
}

fn thousands(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", thousands(n / 1000), n % 1000)
    }
}

pub fn scale(extent: Vec2, dpi: f32) -> f32 {
    dpi.min(extent.x / 780.).min(extent.y / 440.).max(0.01)
}

const ICON: usize = 36;

// Build small elevation silhouettes once from the actual block grids. Only
// the row runs and the block counts survive, not twelve spare sandboxes.
struct Preview {
    count: usize,
    runs: Vec<[f32; 3]>,
}

impl Preview {
    fn build(scene: Scene) -> Self {
        let grid = scene.build();
        let mut raster = [[false; ICON]; ICON];
        let [w, h, d] = grid.dim.to_array().map(|v| v as usize);
        let span = w.max(h);
        let (ox, oy) = ((span - w) / 2, (span - h) / 2);
        let mut count = 0;
        for (i, row) in grid.cells().chunks_exact(w).enumerate() {
            let y = (oy + i / d) * ICON / span;
            for (x, &v) in row.iter().enumerate() {
                if v == 0 {
                    continue;
                }
                count += 1;
                raster[ICON - y - 1][(ox + x) * ICON / span] = true;
            }
        }
        let mut runs = Vec::new();
        for (y, row) in raster.iter().enumerate() {
            let mut x = 0;
            while x < ICON {
                if row[x] {
                    let start = x;
                    while x < ICON && row[x] {
                        x += 1;
                    }
                    runs.push([start as f32, y as f32, (x - start) as f32]);
                } else {
                    x += 1;
                }
            }
        }
        Self { count, runs }
    }
}

fn previews() -> &'static [Preview; Scene::ALL.len()] {
    static SET: std::sync::OnceLock<[Preview; Scene::ALL.len()]> = std::sync::OnceLock::new();
    SET.get_or_init(|| Scene::ALL.map(Preview::build))
}

pub struct Hud {
    paint: Paint,
    hits: Vec<(Action, Rect)>,
    track: [Rect; 3],
}

impl Hud {
    pub fn new(ctx: &mut Context) -> Self {
        Self {
            paint: Paint::new(ctx),
            hits: Vec::new(),
            track: [[0.; 4]; 3],
        }
    }

    pub fn hit(&self, p: Vec2) -> Action {
        self.hits
            .iter()
            .rev()
            .find_map(|(action, r)| contains(*r, p).then_some(*action))
            .unwrap_or(Action::View)
    }

    pub fn adjust(&self, kind: Param, x: f32, s: &mut Sphere) {
        let track = self.track[kind as usize];
        let t = ((x - track[0]) / track[2].max(1.)).clamp(0., 1.);
        let (lo, hi) = kind.range();
        kind.assign(s, lo + (hi - lo) * t);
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
        self.button([x, 10., 100., 36.], Action::Browse, p);
        for i in 0..2 {
            for j in 0..2 {
                self.paint
                    .rect(x + 11. + i as f32 * 8., 21. + j as f32 * 8., 6., 6., QUIET);
            }
        }
        self.paint.text("Scenes", x + 34., 27., 14., true, PAPER);
        self.paint.line([x + 84., 26.], [x + 88., 30.], 1.6, QUIET);
        self.paint.line([x + 88., 30.], [x + 92., 26.], 1.6, QUIET);
        x += if compact { 104. } else { 116. };
        let short = w < 920.;
        let width = if short {
            105.
        } else if compact {
            122.
        } else {
            142.
        };
        let gap = if short { 0. } else { 35. };
        self.button([x + gap, 10., width, 36.], Action::Browse, p);
        self.paint.centered(
            s.scene.name(),
            x + gap + width * 0.5,
            27.,
            14.,
            true,
            ACCENT,
        );
        if !short {
            for (origin, step) in [(x, -1), (x + width + 35., 1)] {
                self.button(
                    [origin, 10., 35., 36.],
                    Action::Choose(s.scene.offset(step)),
                    p,
                );
                let dx = step as f32 * 2.5;
                for v in [-1., 1.] {
                    self.paint.line(
                        [origin + 17.5 - dx, 28. + v * 5.],
                        [origin + 17.5 + dx, 28.],
                        1.7,
                        QUIET,
                    );
                }
            }
        }
        let mode_x = x + 2. * gap + width + if short { 2. } else { 10. };
        let button_w = if short { 100. } else { 122. };
        self.button([mode_x, 10., button_w, 36.], Action::Camera, p);
        let mode = if s.first_person {
            "First person"
        } else {
            "Orbit"
        };
        self.paint.centered(
            mode,
            mode_x + (button_w - 21.) * 0.5,
            27.,
            if short { 12. } else { 14. },
            true,
            PAPER,
        );
        let chip = mode_x + button_w - 13.;
        self.paint.pill([chip - 9., 18., 18., 20.], 3., LINE);
        self.paint.centered("V", chip, 27.5, 11., true, PAPER);
        if w - mode_x - button_w > 570. {
            let hint = if s.captured {
                "Esc for controls"
            } else if s.first_person {
                "Click to look around"
            } else {
                "WASD to fly"
            };
            self.paint
                .text(hint, mode_x + button_w + 8., 27., 13., false, QUIET);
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
        let st = s.stats;
        let layout = if w < 900. {
            [92., 89., 103., 81., 56.]
        } else {
            [102., 100., 119., 98., 63.]
        };
        let mut x = w - layout.iter().sum::<f32>();
        let gap = if w < 925. { 18. } else { 30. };
        let rail = ((x - 58. - 2. * gap) / 3.).min(183.);
        for (i, kind) in Param::ALL.into_iter().enumerate() {
            let start = 20. + i as f32 * (rail + gap);
            let center = y + 46.;
            let (lo, hi) = kind.range();
            let raw = kind.read(s.sphere);
            let u = (raw - lo) / (hi - lo);
            let value = if kind == Param::Size {
                format!("{raw:.2}")
            } else {
                format!("{raw:.2}×")
            };
            let font = if rail < 98. { 12. } else { 13. };
            self.paint
                .text(kind.name(), start, y + 21., font, true, PAPER);
            self.paint.text(
                &value,
                start + rail - self.paint.width(&value, font, true),
                y + 21.,
                font,
                true,
                ACCENT,
            );
            self.track[i] = [start, center - 13., rail, 26.];
            let hit = [start - 6., center - 14., rail + 12., 28.];
            self.hits.push((Action::Change(kind), hit));
            self.paint.rect(start, center - 1.5, rail, 3., LINE);
            self.paint.rect(start, center - 1.5, rail * u, 3., ACCENT);
            self.paint.disc(
                start + rail * u,
                center,
                if contains(hit, p) { 7. } else { 5.5 },
                PAPER,
            );
        }
        let end = 20. + 3. * rail + 2. * gap;
        if x - end > 230. {
            let hint = if s.captured {
                "W / S follow view   ·   Q / E lift"
            } else if s.first_person {
                "Click in view to resume"
            } else {
                "Click to launch   ·   Drag to orbit"
            };
            self.paint
                .centered(hint, (end + x - 18.) * 0.5, c - 1., 12., false, QUIET);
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

    fn browser(
        &mut self,
        extent: Vec2,
        mouse: Vec2,
        current: Scene,
        focus: Scene,
        selection: Detail,
    ) {
        let (w, h) = (742., 390.);
        let x = ((extent.x - w) * 0.5).floor();
        let y = ((extent.y - h) * 0.5).floor();
        self.hits
            .push((Action::Browse, [0., 0., extent.x, extent.y]));
        self.hits.push((Action::None, [x, y, w, h]));
        self.paint
            .rect(0., 0., extent.x, extent.y, [0.035, 0.04, 0.05, 0.45]);
        self.paint.pill([x, y, w, h], 10., BAR);
        self.paint
            .text("Scenes", x + 24., y + 31., 19., true, PAPER);
        self.paint.text(
            "Select a preset to apply changes.",
            x + 111.,
            y + 32.,
            13.,
            false,
            QUIET,
        );
        self.paint
            .text("Blocks", x + 402., y + 31., 13., false, QUIET);
        for (detail, label, start, width) in [
            (Detail::Standard, "Standard", 462., 104.),
            (Detail::Fine, "Fine", 569., 87.),
        ] {
            let r = [x + start, y + 13., width, 36.];
            self.hits.push((Action::Detail(detail), r));
            let on = selection == detail;
            self.paint.pill(
                r,
                5.,
                if on {
                    LINE
                } else if contains(r, mouse) {
                    HOVER
                } else {
                    BAR
                },
            );
            self.paint.centered(
                label,
                x + start + width * 0.5,
                y + 31.,
                14.,
                true,
                if on { ACCENT } else { PAPER },
            );
        }
        self.button([x + w - 54., y + 13., 36., 36.], Action::Browse, mouse);
        self.paint
            .centered("×", x + w - 36., y + 30., 23., false, PAPER);
        self.paint.rect(x + 24., y + 59., w - 48., 1., LINE);
        let previews = previews();
        for (i, label) in ["Classics", "High-rises", "Structures"].iter().enumerate() {
            let left = x + 24. + i as f32 * 235.;
            self.paint.text(label, left, y + 84., 13., true, QUIET);
            for row in 0..4 {
                let index = i * 4 + row;
                let scene = Scene::ALL[index];
                let preview = &previews[index];
                let top = y + 103. + row as f32 * 67.;
                let r = [left, top, 224., 60.];
                self.hits.push((Action::Choose(scene), r));
                let hover = contains(r, mouse);
                let selected = scene == current;
                let fill = if hover || scene == focus {
                    HOVER
                } else {
                    [0.133, 0.147, 0.161, 1.]
                };
                self.paint.pill(r, 5., fill);
                if scene == focus {
                    self.paint.rect(left, top + 7., 2., 46., ACCENT);
                }
                let tint = if selected {
                    ACCENT
                } else if hover {
                    PAPER
                } else {
                    QUIET
                };
                for &[u, v, length] in &preview.runs {
                    self.paint
                        .rect(left + 13. + u, top + 12. + v, length, 1., tint);
                }
                self.paint.text(
                    scene.name(),
                    left + 62.,
                    top + 19.,
                    15.,
                    true,
                    if selected { ACCENT } else { PAPER },
                );
                let n = format!(
                    "{} blocks",
                    thousands(preview.count * selection.multiplier())
                );
                self.paint
                    .text(&n, left + 62., top + 41., 12., false, QUIET);
            }
        }
    }

    fn help(&mut self, extent: Vec2, mouse: Vec2) {
        let w = 558.;
        let h = 410.;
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
            ("Orbit / first person", "V"),
            ("Fly along view / strafe", "W S / A D"),
            ("Down / up / faster", "Q / E / Shift"),
            ("Release mouse / resume", "Esc / click in view"),
            ("Orbit / pan", "Drag / Shift + drag"),
            ("Zoom in orbit", "Scroll or + / −"),
            ("Size / speed / weight", "[ ] / J K / N M"),
            ("Pause / advance one step", "Space / period"),
            ("Slow time", "T"),
            ("Choose / cycle scenes", "Tab / Page Up or Down"),
            ("Reset / reframe from orbit", "R / F"),
            ("Hide controls / show this guide", "H / ?"),
        ]
        .iter()
        .enumerate()
        {
            let cy = y + 80. + i as f32 * 25.;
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
            if s.captured {
                let c = extent * 0.5;
                self.paint.disc(c.x, c.y, 2.9, [0.05, 0.05, 0.08, 0.68]);
                self.paint.disc(c.x, c.y, 1.5, PAPER);
            }
        }
        if let Some(focus) = s.browsing {
            self.browser(extent, mouse, s.scene, focus, s.selection);
        } else if s.show_help {
            self.help(extent, mouse);
        }
        self.paint.submit(ctx, extent, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sphere_controls_reach_endpoints_and_do_not_change_each_other() {
        let mut sphere = Sphere::default();
        for param in Param::ALL {
            let old = sphere;
            param.assign(&mut sphere, -3.);
            assert_eq!(param.read(sphere), param.range().0);
            param.assign(&mut sphere, 500.);
            assert_eq!(param.read(sphere), param.range().1);
            for other in Param::ALL {
                if param != other {
                    assert_eq!(other.read(sphere), other.read(old));
                }
            }
        }
    }

    #[test]
    fn browser_previews_match_their_scenes_and_fit_one_draw() {
        let mut total = 0;
        for (scene, preview) in Scene::ALL.into_iter().zip(previews()) {
            assert_eq!(preview.count, scene.build().count());
            assert!(!preview.runs.is_empty());
            total += preview.runs.len();
        }
        assert!(total < 1400, "too many preview strokes: {total}");
    }
    #[test]
    fn layout_keeps_a_minimum_logical_area() {
        for (w, h, dpi) in [(1440., 900., 1.), (1200., 800., 2.), (660., 400., 1.)] {
            let size = vec2(w, h);
            let logical = size / scale(size, dpi);
            assert!(logical.x >= 779.9 && logical.y >= 439.9);
        }
        assert_eq!(thousands(189390), "189,390");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
