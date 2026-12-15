//! Three rows of real previews in the same order as the numeric shortcuts.
//! Preserve the atlas aspect ratio and cap at native resolution.
use super::*;

// Validated against the generator below. Opening Scenes never constructs a
// second city just to read a label or upload another preview texture.
const BLOCKS: [usize; Scene::ALL.len()] = [
    41_568, 16_364, 9_566, 189_390, 236_020, 267_620, 301_164, 2_656_550, 131_197, 102_840,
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
    const LEFT: f32 = 104.;
    const TOP: f32 = 151.;
    const GAP: f32 = 14.;
    fn new(extent: Vec2) -> Self {
        let w = (extent.x - 36.).clamp(740., 1256.);
        let h = (extent.y - 36.).clamp(404., 820.);
        let footer = h >= 566.;
        let bottom = if footer { 44. } else { 6. };
        let margin = if w > 880. { 24. } else { 18. };
        let available = ((w - margin * 2. - Self::LEFT - 3. * Self::GAP) / 4.).floor();
        let max_row = ((h - Self::TOP - bottom) / 3.).floor();
        let photo = ((max_row - 39.) * 1.6).floor().min(available).min(256.);
        let row = (photo / 1.6).round() + 39.;
        let w = (margin * 2. + Self::LEFT + photo * 4. + Self::GAP * 3.).max(740.);
        let h = Self::TOP + row * 3. + bottom;
        Self {
            bounds: [
                ((extent.x - w) * 0.5).floor(),
                ((extent.y - h) * 0.5).floor(),
                w,
                h,
            ],
            row,
            column: photo + Self::GAP,
            margin,
            footer,
        }
    }

    fn entry(self, index: usize) -> Rect {
        let [x, y, w, _] = self.bounds;
        let width = self.column - Self::GAP;
        let left = x + w - self.margin - width * 4. - 3. * Self::GAP;
        [
            left + (index % 4) as f32 * self.column,
            y + Self::TOP + (index / 4) as f32 * self.row,
            width,
            self.row - 11.,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryChoice {
    City,
    Tile(Scene),
}

impl GalleryChoice {
    pub fn step(self, dx: isize, dy: isize) -> Self {
        match self {
            Self::City if dy > 0 => Self::Tile(Scene::ALL[0]),
            Self::City if dy < 0 => Self::Tile(Scene::ALL[11]),
            Self::City => Self::City,
            Self::Tile(s) if (dy < 0 && s.index() < 4) || (dy > 0 && s.index() >= 8) => Self::City,
            Self::Tile(s) => Self::Tile(navigate(s, dx, dy)),
        }
    }
    pub fn action(self) -> Action {
        match self {
            Self::City => Action::Choose(Scene::Skyline),
            Self::Tile(Scene::Skyline) => Action::City,
            Self::Tile(s) => Action::Choose(s),
        }
    }
}
fn navigate(focus: Scene, dx: isize, dy: isize) -> Scene {
    let i = focus.index() as isize;
    let col = (i % 4 + dx).rem_euclid(4);
    let row = (i / 4 + dy).rem_euclid(3);
    Scene::ALL[(row * 4 + col) as usize]
}
impl Hud {
    pub(super) fn browser(
        &mut self,
        extent: Vec2,
        mouse: Vec2,
        current: Scene,
        focus: GalleryChoice,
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

        let summary = match focus {
            GalleryChoice::City => format!(
                "{} blocks",
                thousands(BLOCKS[Scene::Skyline.index()] * selection.multiplier())
            ),
            GalleryChoice::Tile(Scene::Skyline) => "View-only scenery".to_owned(),
            GalleryChoice::Tile(scene) => {
                format!(
                    "{} blocks",
                    thousands(BLOCKS[scene.index()] * selection.multiplier())
                )
            }
        };
        self.paint
            .text(&summary, x + pad + 92., y + 32., 13., false, QUIET);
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

        let r = [x + pad, y + 72., w - 2. * pad, 62.];
        self.hits.push((GalleryChoice::City.action(), r));
        let focused = focus == GalleryChoice::City;
        let color = if focused {
            ACCENT
        } else if contains(r, mouse) {
            LINE
        } else {
            HOVER
        };
        let ink = if focused { BAR } else { PAPER };
        self.paint.pill(r, 7., color);
        self.paint
            .city_preview([r[0] + 4., r[1] + 4., 86., 54.], true);
        self.paint
            .text("City Skyline", r[0] + 102., r[1] + 20., 18., true, ink);
        self.paint.text(
            "Playable block sandbox · 18 towers",
            r[0] + 102.,
            r[1] + 43.,
            12.,
            false,
            if focused { BAR } else { QUIET },
        );
        self.paint
            .text("Play", right - 111., r[1] + 30., 14., true, ink);
        self.paint.pill(
            [right - 68., r[1] + 18., 54., 26.],
            5.,
            if focused { BAR } else { LINE },
        );
        self.paint
            .centered("Enter", right - 41., r[1] + 31., 13., true, PAPER);

        for (i, label) in ["Classics", "High-rises", "Structures"]
            .into_iter()
            .enumerate()
        {
            let [left, top, _, _] = gallery.entry(4 * i);
            self.paint.text(label, x + pad, top + 10., 14., true, QUIET);
            self.paint
                .rect(x + pad, top + 28., left - (x + pad) - 20., 1., LINE);
        }
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            let [left, top, width, height] = gallery.entry(i);
            let r = [left - 4., top - 4., width + 8., height + 7.];
            self.hits.push((GalleryChoice::Tile(scene).action(), r));
            let viewing = scene == Scene::Skyline;
            let active = scene == current && !viewing;
            let focused = focus == GalleryChoice::Tile(scene);
            let compact = width < 178.;
            let photos = height - 28.;
            if focused || contains(r, mouse) {
                self.paint.pill(r, 5., if focused { ACCENT } else { HOVER });
            }
            if viewing {
                self.paint.city_preview([left, top, width, photos], false);
            } else {
                self.paint.scene(i, [left, top, width, photos]);
            }
            let name_ink = if focused { BAR } else { PAPER };
            let cy = top + photos + 14.;
            let mut tx = left + 2.;
            if active {
                self.paint
                    .disc(left + 6., cy, 3.5, if focused { BAR } else { ACCENT });
                tx += 13.;
            }
            self.paint.text(
                if scene == Scene::Skyline {
                    if compact {
                        "Fly-through"
                    } else {
                        "Skyline fly-through"
                    }
                } else {
                    scene.name()
                },
                tx,
                cy,
                if compact { 12. } else { 14. },
                true,
                name_ink,
            );
            if !compact {
                let count = if viewing {
                    "View only".to_owned()
                } else {
                    thousands(BLOCKS[i] * selection.multiplier())
                };
                self.paint.text(
                    &count,
                    left + width - 3. - self.paint.width(&count, 12., true),
                    cy,
                    12.,
                    true,
                    if focused { BAR } else { QUIET },
                );
            }
        }
        if gallery.footer {
            let cy = y + h - 24.;
            self.paint.text(
                "Arrow keys to browse     ·     Enter to open     ·     Esc to cancel",
                x + pad,
                cy,
                13.,
                false,
                QUIET,
            );
            let hint = if selection == Detail::Fine {
                "Fine · half-size blocks, 8× the count"
            } else {
                "Standard · larger blocks, faster playback"
            };
            self.paint.text(
                hint,
                right - self.paint.width(hint, 13., true),
                cy,
                13.,
                true,
                PAPER,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_counts_and_keyboard_order_match_their_scenes() {
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            assert_eq!(BLOCKS[i], scene.build().count());
            assert_eq!(navigate(navigate(scene, 0, -1), 0, 1), scene);
            assert_eq!(navigate(navigate(scene, 1, 0), -1, 0), scene);
            assert_eq!(navigate(scene, 0, -1).index() % 4, i % 4);
            assert_eq!(navigate(scene, 1, 0).index() / 4, i / 4);
        }
    }
    #[test]
    fn gallery_layout_has_room_for_every_thumbnail() {
        for w in (780..=1450).step_by(7) {
            for h in (440..=1000).step_by(9) {
                let g = Gallery::new(vec2(w as f32, h as f32));
                let [x, y, width, height] = g.bounds;
                assert!(x >= 0. && x + width <= w as f32);
                assert!(y >= 0. && y + height <= h as f32);
                let (w, h) = (width, height);
                assert!(g.entry(0)[1] > y + 134.);
                assert_eq!(
                    GalleryChoice::Tile(Scene::ALL[0]).step(0, -1),
                    GalleryChoice::City
                );
                assert_eq!(
                    GalleryChoice::City.step(0, 1),
                    GalleryChoice::Tile(Scene::ALL[0])
                );
                assert_eq!(GalleryChoice::City.action(), Action::Choose(Scene::Skyline));
                assert_eq!(GalleryChoice::Tile(Scene::Skyline).action(), Action::City);
                for i in 0..Scene::ALL.len() {
                    let [left, top, ew, eh] = g.entry(i);
                    assert!(left >= x + g.margin && left + ew <= x + w - g.margin);
                    assert!(
                        top >= y + 150. && top + eh <= y + h - if g.footer { 48. } else { 14. }
                    );
                    assert!((66.0..=256.0).contains(&ew) && eh >= 69.);
                    assert!(((eh - 28.) * 1.6 - ew).abs() < 1.);
                    for j in 0..i {
                        let [px, py, pw, ph] = g.entry(j);
                        assert!(px + pw + 8. <= left || py + ph + 8. <= top);
                    }
                }
            }
        }
    }
}
