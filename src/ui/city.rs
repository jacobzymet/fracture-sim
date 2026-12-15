use super::*;

pub struct CityStatus {
    pub count: usize,
    pub flying: bool,
    pub captured: bool,
    pub hidden: bool,
    pub help: bool,
}

impl Hud {
    pub(super) fn city_link(&mut self, p: Vec2) {
        let r = [12., TOP + 12., 152., 38.];
        let hover = contains(r, p);
        self.hits.push((Action::City, r));
        self.paint.pill(r, 7., if hover { HOVER } else { BAR });
        self.paint
            .text("Explore city", 25., TOP + 31., 14., true, PAPER);
        self.keycap("Y", 145., TOP + 31.);
    }
    pub fn draw_city(
        &mut self,
        ctx: &mut Context,
        size: Vec2,
        mouse: Vec2,
        target: Option<RenderPass>,
        s: CityStatus,
    ) {
        self.hits.clear();
        let w = size.x;
        if !s.hidden && !s.help {
            self.hits.push((Action::None, [0., 0., w, TOP]));
            self.paint.rect(0., 0., w, TOP, BAR);
            self.back("Sandbox", Action::City, mouse);
            self.paint
                .text("Skyline fly-through", 173., 25., 18., true, PAPER);
            let desc = format!("{} buildings  ·  Scenery only", s.count);
            self.paint.text(&desc, 173., 45., 12., false, QUIET);
            self.help_button(w, mouse);
            for (x, label, action, key) in [
                (w - 161., "Fit view", Action::Frame, "F"),
                (
                    w - 286.,
                    if s.flying { "Orbit" } else { "Fly" },
                    Action::Camera,
                    "V",
                ),
            ] {
                self.button([x, 12., 110., 40.], action, mouse);
                self.paint.text(label, x + 11., 32., 14., true, PAPER);
                self.keycap(key, x + 88., 32.);
            }
            let hint = if s.captured {
                "WASD to fly  ·  Shift to boost  ·  Ctrl for precision  ·  Esc for cursor"
            } else if s.flying {
                "Click to resume looking around"
            } else {
                "Drag to orbit  ·  Scroll to zoom  ·  WASD to fly"
            };
            let width = self.paint.width(hint, 13., true) + 34.;
            let x = ((w - width) * 0.5).floor();
            self.paint.pill([x, size.y - 53., width, 39.], 7., BAR);
            self.paint
                .centered(hint, w * 0.5, size.y - 33., 13., true, QUIET);
            self.hits
                .push((Action::None, [x, size.y - 53., width, 39.]));
        }
        if s.help {
            let x = (w - 520.) / 2.;
            let y = (size.y - 343.) / 2.;
            self.hits.push((Action::Help, [0., 0., w, size.y]));
            self.hits.push((Action::None, [x, y, 520., 343.]));
            self.paint.rect(0., 0., w, size.y, [0.03, 0.04, 0.05, 0.57]);
            self.paint.pill([x, y, 520., 343.], 10., BAR);
            self.paint
                .text("Explore City Skyline", x + 22., y + 32., 20., true, PAPER);
            self.button([x + 426., y + 12., 76., 40.], Action::Help, mouse);
            self.paint
                .text("Close", x + 443., y + 32., 14., true, PAPER);
            self.paint.text(
                "This is scenery, not a simulation. Your sandbox waits.",
                x + 22.,
                y + 68.,
                14.,
                false,
                QUIET,
            );
            for (i, (label, key)) in [
                ("Orbit / pan", "Drag / Shift + drag"),
                ("Zoom / fit", "Scroll / F"),
                ("Fly where you look", "W A S D"),
                ("Slide down / up", "Q / E"),
                ("Faster / precision", "Shift / Ctrl"),
                ("Release mouse / return", "Esc / Y"),
                ("Hide the interface", "H"),
            ]
            .into_iter()
            .enumerate()
            {
                self.shortcut(
                    label,
                    key,
                    x + 22.,
                    x + 498.,
                    y + 112. + i as f32 * 32.,
                    14.,
                );
            }
        }
        self.paint.submit(ctx, size, target);
    }
}
