use crate::paint::{Paint, Tint};
mod city;
mod gallery;
pub use city::CityStatus;
pub use gallery::GalleryChoice;
mod table;
mod toolbar;
mod transport;
use glam::{vec2, Vec2};
use miniquad::{Context, RenderPass};
use physics_destruction_sim::sim::gravity::Arrangement;
use physics_destruction_sim::{
    grid::Scene,
    sim::{Burst, Detail, Sphere, Stats},
};
pub use table::{table_fraction, TableStatus};
pub use transport::{scrub_fraction, Transport};

const BAR: Tint = [0.083, 0.098, 0.115, 1.];
const PAPER: Tint = [0.957, 0.960, 0.951, 1.];
const QUIET: Tint = [0.711, 0.740, 0.757, 1.];
const LINE: Tint = [0.255, 0.275, 0.285, 1.];
const HOVER: Tint = [0.178, 0.195, 0.211, 1.];
const ACCENT: Tint = [0.992, 0.752, 0.330, 1.];
const TOP: f32 = 64.;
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
    pub fn restore(self, s: &mut Sphere) {
        self.assign(s, self.read(Sphere::default()));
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
    Replay,
    Scrub,
    FirstBreak,
    Previous,
    Pause,
    Reset,
    Step,
    Speed,
    Rate(usize),
    Lab,
    City,
    Layout(Arrangement),
    Tray,
    Change(Param),
    Effect(Burst),
    Camera,
    Help,
    Frame,
}

#[derive(Clone, Copy)]
pub struct Status {
    pub stats: Stats,
    pub replay: Option<Transport>,
    pub available: bool,
    pub notice: Option<(&'static str, f32)>,
    pub scene: Scene,
    pub selection: Detail,
    pub paused: bool,
    pub sphere: Sphere,
    pub burst: Burst,
    pub first_person: bool,
    pub captured: bool,
    pub speed: usize,
    pub fps: u32,
    pub show_help: bool,
    pub browsing: Option<GalleryChoice>,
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

#[derive(Clone, Copy)]
struct Console {
    stats: f32,
    rail: f32,
    gap: f32,
    compact: bool,
}
impl Console {
    fn new(w: f32) -> Self {
        let compact = w < 965.;
        let stats = w - if compact {
            266.
        } else if w < 1100. {
            421.
        } else {
            482.
        };
        let gap = if w < 925. { 18. } else { 30. };
        let rail = ((stats - 192. - 2. * gap) / 3.).min(183.);
        Self {
            stats,
            rail,
            gap,
            compact,
        }
    }
    fn choice(self, kind: Burst, top: f32) -> Rect {
        let x = self.stats - 152.;
        let n = kind as usize as f32;
        if kind == Burst::Off {
            [x, top + 31., 38., 28.]
        } else {
            [x + 10. + 28. * n, top + 31., 28., 28.]
        }
    }
}

// The same rectangle drives painting, hover, input and the position of
// transient instructions. Cap the span on ultrawide monitors.
fn panel(extent: Vec2, folded: bool) -> Rect {
    let inset = if extent.y >= 670. && extent.x >= 820. {
        12.
    } else {
        0.
    };
    let (w, h, margin) = if folded {
        (418., 42., 12.)
    } else {
        ((extent.x - inset * 2.).min(1240.), FOOT, inset)
    };
    [((extent.x - w) * 0.5).floor(), extent.y - h - margin, w, h]
}

pub struct Hud {
    pub folded: bool,
    paint: Paint,
    hits: Vec<(Action, Rect)>,
    track: [Rect; 3],
    hovered: Option<(Action, std::time::Instant)>,
}

impl Hud {
    pub fn new(ctx: &mut Context) -> Self {
        Self {
            folded: false,
            paint: Paint::new(ctx),
            hits: Vec::new(),
            track: [[0.; 4]; 3],
            hovered: None,
        }
    }

    pub fn hit(&self, p: Vec2) -> Action {
        self.hits
            .iter()
            .rev()
            .find_map(|(action, r)| contains(*r, p).then_some(*action))
            .unwrap_or(Action::View)
    }

    pub fn startup_sphere() -> Sphere {
        let mut sphere = Sphere::default();
        for kind in Param::ALL {
            kind.assign(&mut sphere, kind.range().1);
        }
        sphere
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

    fn footer(&mut self, s: &Status, extent: Vec2, p: Vec2) {
        let frame = panel(extent, self.folded);
        let [left, y, width, h] = frame;
        let c = y + h * 0.5;
        let st = s.stats;
        let toggle = if self.folded {
            frame
        } else {
            [left + width - 43., c - 18., 36., 36.]
        };
        let hovered = contains(toggle, p);
        self.hits.push((Action::None, frame));
        self.hits.push((Action::Tray, toggle));
        self.paint.pill(
            frame,
            if left > 0. { 10. } else { 0. },
            if self.folded && hovered { HOVER } else { BAR },
        );
        if !self.folded && hovered {
            self.paint.pill(toggle, 6., HOVER);
        }
        let direction = if self.folded { -1. } else { 1. };
        let arrow = left + width - 25.;
        for dx in [-5., 5.] {
            self.paint.line(
                [arrow + dx, c - 2. * direction],
                [arrow, c + 2. * direction],
                1.8,
                if hovered { ACCENT } else { PAPER },
            );
        }
        if self.folded {
            self.paint.text("Controls", left + 16., c, 14., true, PAPER);
            self.keycap("C", left + 94., c);
            self.paint.rect(left + 120., c - 10., 1., 20., LINE);
            let summary = format!(
                "{} blocks   ·   {} awake",
                thousands(st.total),
                thousands(st.active)
            );
            self.paint.text(&summary, left + 137., c, 13., true, QUIET);
            return;
        }
        let w = width - 44.;
        let mut console = Console::new(w);
        console.stats += left;
        let layout = if w < 1100. {
            [92., 89., 103., 81., 56.]
        } else {
            [102., 100., 119., 98., 63.]
        };
        let mut x = console.stats;
        let gap = console.gap;
        let rail = console.rail;
        for (i, kind) in Param::ALL.into_iter().enumerate() {
            let start = left + 20. + i as f32 * (rail + gap);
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
        let picker = x - 152.;
        self.paint.text("Burst", picker, y + 19., 13., true, PAPER);
        self.paint
            .pill([picker + 104., y + 10., 18., 19.], 3., LINE);
        self.paint
            .centered("B", picker + 113., y + 19., 11., true, PAPER);
        self.paint.pill([picker, y + 31., 122., 28.], 4., HOVER);
        for kind in Burst::ALL {
            let r = console.choice(kind, y);
            self.hits.push((Action::Effect(kind), r));
            let selected = s.burst == kind;
            let on = selected && kind != Burst::Off;
            if selected || contains(r, p) {
                self.paint.pill(
                    [r[0] + 1., r[1] + 1., r[2] - 2., r[3] - 2.],
                    4.,
                    if on { ACCENT } else { LINE },
                );
            }
            self.paint.centered(
                kind.label(),
                r[0] + r[2] * 0.5,
                y + 44.5,
                13.,
                true,
                if on {
                    BAR
                } else if selected || contains(r, p) {
                    PAPER
                } else {
                    QUIET
                },
            );
        }
        self.paint.rect(x - 17., c - 13., 1., 26., LINE);
        let numbers = [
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
        ];
        if console.compact {
            // Keep every counter at small sizes without squeezing the sliders.
            for (i, (label, value)) in numbers.iter().enumerate() {
                let (left, right, cy) = if i < 3 {
                    (x, x + 151., y + 15. + i as f32 * 19.)
                } else {
                    (x + 166., left + w - 13., y + 23. + (i - 3) as f32 * 21.)
                };
                self.paint.text(label, left, cy, 12., false, QUIET);
                self.paint.text(
                    value,
                    right - self.paint.width(value, 12., true),
                    cy,
                    12.,
                    true,
                    PAPER,
                );
            }
            return;
        }
        for ((label, value), width) in numbers.into_iter().zip(layout) {
            self.paint.text(label, x, c - 11., 12., false, QUIET);
            self.paint.text(&value, x, c + 10., 16., true, PAPER);
            x += width;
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
        // A modal owns the entire input surface. Keep the paused scene
        // behind it without dimmed buttons poking through at its edges.
        if !s.hidden && !s.show_help && s.browsing.is_none() {
            self.header(s, extent.x, mouse);
            if s.scene == Scene::Skyline && s.replay.is_none() && !s.captured {
                self.city_link(mouse);
            }
            if let Some(replay) = s.replay {
                self.timeline(replay, extent, mouse);
            } else {
                self.footer(s, extent, mouse);
            }
            self.guidance(s, extent, mouse);
            if s.captured {
                let c = extent * 0.5;
                self.paint.disc(c.x, c.y, 2.9, [0.05, 0.05, 0.08, 0.68]);
                self.paint.disc(c.x, c.y, 1.5, PAPER);
            }
        } else {
            self.hovered = None;
        }
        if let Some(focus) = s.browsing {
            self.browser(extent, mouse, s.scene, focus, s.selection);
        } else if s.show_help {
            self.help(extent, mouse, s.replay.is_some());
        }
        self.paint.submit(ctx, extent, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_four_impact_options_clear_the_sliders_and_counters() {
        for width in 780..=2880 {
            let layout = Console::new(width as f32);
            assert!(layout.rail >= 90.);
            let mut edge = 20. + layout.rail * 3. + layout.gap * 2.;
            for mode in Burst::ALL {
                let r = layout.choice(mode, 0.);
                assert!(r[0] >= edge - 0.01 && r[2] >= 28.);
                edge = r[0] + r[2];
            }
            assert!(layout.stats - edge >= 26.);
        }
    }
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
    fn startup_controls_use_existing_slider_endpoints() {
        let values = Hud::startup_sphere();
        for kind in Param::ALL {
            assert_eq!(kind.read(values), kind.range().1);
        }
    }

    #[test]
    fn panel_stays_in_view_and_collapses_even_on_small_displays() {
        for w in 780..=4096 {
            for h in [440., 560., 800., 2160.] {
                let size = vec2(w as f32, h);
                let [x, y, width, height] = panel(size, false);
                assert!(x >= 0. && x + width <= size.x);
                assert!(y >= TOP && y + height <= size.y);
                assert!(width <= 1240.);
                let [left, top, compact, height] = panel(size, true);
                assert!(left > x && compact < width && left + compact <= size.x);
                assert!(top > y && top + height <= size.y);
            }
        }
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
