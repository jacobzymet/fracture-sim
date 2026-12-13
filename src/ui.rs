use crate::paint::{Paint, Tint};
mod transport;
use glam::{vec2, Vec2};
use miniquad::{Context, RenderPass};
use physics_destruction_sim::{
    grid::Scene,
    sim::{Burst, Detail, Sphere, Stats},
};
pub use transport::{scrub_fraction, Transport};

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

// Validated against the generator below. Opening Scenes never constructs a
// second city just to read a label or upload another preview texture.
const BLOCKS: [usize; Scene::ALL.len()] = [
    41_568, 16_364, 9_566, 189_390, 236_020, 267_620, 301_164, 1_075_444, 131_197, 102_840,
    164_840, 43_281,
];

#[derive(Clone, Copy)]
struct Gallery {
    bounds: Rect,
    row: f32,
    column: f32,
    margin: f32,
    footer: bool,
}
impl Gallery {
    fn new(extent: Vec2) -> Self {
        let w = (extent.x - 56.).clamp(742., 1000.);
        let h = (extent.y - 64.).clamp(390., 636.);
        let x = ((extent.x - w) * 0.5).floor();
        let y = ((extent.y - h) * 0.5).floor();
        let footer = h >= 480.;
        let margin = if w > 860. { 26. } else { 22. };
        let column = ((w - margin * 2. + 12.) / 3.).floor();
        let row = ((h - 99. - if footer { 47. } else { 16. }) / 4.).floor();
        Self {
            bounds: [x, y, w, h],
            row,
            column,
            margin,
            footer,
        }
    }
    fn entry(self, index: usize) -> Rect {
        let [x, y, _, _] = self.bounds;
        [
            x + self.margin + (index / 4) as f32 * self.column,
            y + 97. + (index % 4) as f32 * self.row,
            self.column - 12.,
            self.row - 6.,
        ]
    }
}

pub fn navigate(focus: Scene, dx: isize, dy: isize) -> Scene {
    let i = focus.index() as isize;
    let col = (i / 4 + dx).rem_euclid(3);
    let row = (i % 4 + dy).rem_euclid(4);
    Scene::ALL[(col * 4 + row) as usize]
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

pub struct Hud {
    paint: Paint,
    hits: Vec<(Action, Rect)>,
    track: [Rect; 3],
    hovered: Option<(Action, std::time::Instant)>,
}

impl Hud {
    pub fn new(ctx: &mut Context) -> Self {
        Self {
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
        let compact = w < 1100.;
        let short = w < 990.;
        let tiny = w < 868.;
        let watching = s.replay.is_some();
        self.paint.rect(0., 0., w, TOP, BAR);
        let mode_x = if watching {
            self.return_button(s, p)
        } else {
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
            self.button(
                [x, 10., if tiny { 36. } else { 100. }, 36.],
                Action::Browse,
                p,
            );
            for i in 0..2 {
                for j in 0..2 {
                    self.paint
                        .rect(x + 11. + i as f32 * 8., 21. + j as f32 * 8., 6., 6., QUIET);
                }
            }
            if !tiny {
                self.paint.text("Scenes", x + 34., 27., 14., true, PAPER);
                self.paint.line([x + 84., 26.], [x + 88., 30.], 1.6, QUIET);
                self.paint.line([x + 88., 30.], [x + 92., 26.], 1.6, QUIET);
            }
            x += if tiny {
                40.
            } else if compact {
                104.
            } else {
                116.
            };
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
            x + 2. * gap + width + if short { 2. } else { 10. }
        };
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
        let reset_x = w - 398.;
        let left = mode_x + button_w;
        let limit = if watching {
            reset_x
        } else {
            self.replay_button(s, p, reset_x, left)
        };
        if limit - left > 172. {
            let hint = if s.captured {
                "Esc to free mouse"
            } else if s.first_person {
                "Click to look around"
            } else if watching {
                "Drag to orbit"
            } else {
                "WASD to fly"
            };
            self.paint.text(hint, left + 13., 27., 13., false, QUIET);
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
            if s.replay.is_some_and(|r| r.position >= r.duration) {
                "Play"
            } else if s.paused {
                "Resume"
            } else {
                "Pause"
            },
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
        self.paint.text(
            if watching { "Restart" } else { "Reset" },
            x - 207.,
            27.,
            14.,
            true,
            PAPER,
        );
    }

    fn footer(&mut self, s: &Status, extent: Vec2, p: Vec2) {
        let (w, y) = (extent.x, extent.y - FOOT);
        self.hits.push((Action::None, [0., y, w, FOOT]));
        self.paint.rect(0., y, w, FOOT, BAR);
        let c = y + 34.;
        let st = s.stats;
        let console = Console::new(w);
        let layout = if w < 1100. {
            [92., 89., 103., 81., 56.]
        } else {
            [102., 100., 119., 98., 63.]
        };
        let mut x = console.stats;
        let gap = console.gap;
        let rail = console.rail;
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
        if picker - end > 230. && s.notice.is_none() {
            let hint = if s.captured {
                "W / S follow view   ·   Q / E lift"
            } else if s.first_person {
                "Click in view to resume"
            } else {
                "Click to launch   ·   Drag to orbit"
            };
            self.paint
                .centered(hint, (end + picker) * 0.5, c - 1., 12., false, QUIET);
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
                    (x + 166., w - 13., y + 23. + (i - 3) as f32 * 21.)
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

    fn browser(
        &mut self,
        extent: Vec2,
        mouse: Vec2,
        current: Scene,
        focus: Scene,
        selection: Detail,
    ) {
        let gallery = Gallery::new(extent);
        let [x, y, w, h] = gallery.bounds;
        let pad = gallery.margin;
        self.hits
            .push((Action::Browse, [0., 0., extent.x, extent.y]));
        self.hits.push((Action::None, gallery.bounds));
        self.paint
            .rect(0., 0., extent.x, extent.y, [0.035, 0.04, 0.05, 0.50]);
        self.paint.pill(gallery.bounds, 10., BAR);
        self.paint
            .text("Scenes", x + pad, y + 31., 20., true, PAPER);
        self.paint.text(
            if selection == Detail::Fine {
                "Half-size blocks · 8× the count"
            } else {
                "Larger blocks · lighter simulation"
            },
            x + pad + 89.,
            y + 32.,
            13.,
            false,
            QUIET,
        );
        let right = x + w - pad;
        self.paint
            .text("Block size", right - 342., y + 31., 13., false, QUIET);
        self.paint.pill([right - 369., y + 21., 19., 21.], 3., LINE);
        self.paint
            .centered("B", right - 359.5, y + 31.5, 12., true, PAPER);
        let sx = right - 254.;
        self.paint
            .pill([sx, y + 12., 195., 38.], 5., [0.065, 0.076, 0.085, 1.]);
        for (detail, label, start, width) in [
            (Detail::Standard, "Standard", 2., 104.),
            (Detail::Fine, "Fine", 107., 86.),
        ] {
            let r = [sx + start, y + 14., width, 34.];
            let on = selection == detail;
            self.hits.push((Action::Detail(detail), r));
            if on || contains(r, mouse) {
                self.paint.pill(r, 4., if on { LINE } else { HOVER });
            }
            self.paint.centered(
                label,
                r[0] + width * 0.5,
                y + 31.,
                14.,
                true,
                if on { ACCENT } else { PAPER },
            );
        }
        self.button([right - 36., y + 13., 36., 36.], Action::Browse, mouse);
        for direction in [-1., 1.] {
            self.paint.line(
                [right - 24., y + 31. - direction * 6.],
                [right - 12., y + 31. + direction * 6.],
                1.7,
                PAPER,
            );
        }
        self.paint.rect(x + pad, y + 61., w - 2. * pad, 1., LINE);
        for (i, label) in ["Classics", "High-rises", "Structures"].iter().enumerate() {
            self.paint.text(
                label,
                x + pad + i as f32 * gallery.column,
                y + 81.,
                14.,
                true,
                QUIET,
            );
        }
        let compact = gallery.column < 264.;
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            let [left, top, width, height] = gallery.entry(i);
            let r = [left, top, width, height];
            self.hits.push((Action::Choose(scene), r));
            let active = scene == current;
            let over = contains(r, mouse);
            let focused = scene == focus;
            if focused {
                self.paint.pill(r, 5., ACCENT);
            }
            let fill = if over || focused {
                HOVER
            } else {
                [0.126, 0.139, 0.151, 1.]
            };
            self.paint
                .pill([left + 1.5, top + 1.5, width - 3., height - 3.], 4., fill);
            let tw = ((height - 12.) * 1.6)
                .min(width - if compact { 127. } else { 144. })
                .round();
            let cy = top + height * 0.5;
            self.paint.scene(
                i,
                [left + 7., (cy - tw / 3.2).round(), tw, (tw / 1.6).round()],
            );
            let tx = left + tw + if compact { 16. } else { 20. };
            let detail = height >= 85. && width >= 264.;
            self.paint.text(
                scene.name(),
                tx,
                cy - if detail { 19. } else { 10. },
                if compact { 14. } else { 16. },
                true,
                if active { ACCENT } else { PAPER },
            );
            let count = thousands(BLOCKS[i] * selection.multiplier());
            self.paint.text(
                &format!("{count} blocks"),
                tx,
                cy + if detail { 3. } else { 11. },
                if compact { 12. } else { 13. },
                false,
                QUIET,
            );
            if detail {
                let note = [
                    "Open floors",
                    "Raised crossing",
                    "Solid panels",
                    "Stepped floors",
                    "Vertical fins",
                    "Stepped crown",
                    "Linked towers",
                    "Nine towers",
                    "Two tiers of arches",
                    "Curved roof",
                    "Circular galleries",
                    "Stacked slabs",
                ][i];
                self.paint.text(note, tx, cy + 23., 12., false, QUIET);
            }
        }
        if gallery.footer {
            let footer_y = y + h - 24.;
            self.paint.text(
                "Arrows to browse     ·     Enter to open     ·     Esc to cancel",
                x + pad,
                footer_y,
                13.,
                false,
                QUIET,
            );
            let now = format!("Current: {}", current.name());
            self.paint.text(
                &now,
                right - self.paint.width(&now, 13., true),
                footer_y,
                13.,
                true,
                ACCENT,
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
            if let Some(replay) = s.replay {
                self.timeline(replay, extent, mouse);
            } else {
                self.footer(s, extent, mouse);
            }
            if !s.show_help && s.browsing.is_none() {
                self.guidance(s, extent, mouse);
            } else {
                self.hovered = None;
            }
            if s.captured {
                let c = extent * 0.5;
                self.paint.disc(c.x, c.y, 2.9, [0.05, 0.05, 0.08, 0.68]);
                self.paint.disc(c.x, c.y, 1.5, PAPER);
            }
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
    fn gallery_counts_and_keyboard_order_match_their_scenes() {
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            assert_eq!(BLOCKS[i], scene.build().count());
            assert_eq!(navigate(navigate(scene, 0, -1), 0, 1), scene);
            assert_eq!(navigate(navigate(scene, 1, 0), -1, 0), scene);
            assert_eq!(navigate(scene, 0, -1).index() / 4, i / 4);
            assert_eq!(navigate(scene, 1, 0).index() % 4, i % 4);
        }
    }
    #[test]
    fn gallery_layout_has_room_for_every_thumbnail() {
        for w in (780..=1450).step_by(7) {
            for h in (440..=1000).step_by(9) {
                let g = Gallery::new(vec2(w as f32, h as f32));
                let [x, y, w, h] = g.bounds;
                assert!(x >= 0. && y >= 0.);
                for i in 0..Scene::ALL.len() {
                    let [left, top, ew, eh] = g.entry(i);
                    assert!(left >= x + g.margin && left + ew <= x + w - g.margin);
                    assert!(top >= y + 95. && top + eh <= y + h - if g.footer { 45. } else { 15. });
                    assert!(ew >= 220. && eh >= 60.);
                }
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
