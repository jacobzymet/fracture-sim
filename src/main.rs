mod camera;
mod display;
mod paint;
mod render;
mod ui;

use camera::Orbit;
use glam::{vec2, Vec2, Vec3};
use miniquad::*;
use physics_destruction_sim::{
    grid::Scene,
    sim::{self, Sandbox, DEFAULT_SIZE, DT, MAX_SIZE, MIN_SIZE},
};
use render::Renderer;
use std::time::Instant;
use ui::{Action, Hud, Status, SPEEDS};

struct Options {
    scene: Scene,
    screenshot: Option<String>,
    demo: bool,
    ticks: u32,
    width: i32,
    height: i32,
    clean: bool,
    offscreen: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut opt = Options {
        scene: Scene::Atrium,
        screenshot: None,
        demo: false,
        ticks: 64,
        width: 1280,
        height: 800,
        clean: false,
        offscreen: false,
    };
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let missing = || format!("Missing value for {a}");
        match a.as_str() {
            "--smoke" => {
                sim::smoke();
                return Ok(None);
            }
            "--screenshot" => opt.screenshot = Some(args.next().ok_or_else(missing)?),
            "--scene" => {
                let name = args.next().ok_or_else(missing)?;
                opt.scene = Scene::parse(&name)
                    .ok_or_else(|| format!("Unknown scene '{name}'. Try --help."))?;
            }
            "--demo" => opt.demo = true,
            "--clean" => opt.clean = true,
            "--offscreen" => opt.offscreen = true,
            "--ticks" => {
                opt.ticks = args
                    .next()
                    .ok_or_else(missing)?
                    .parse()
                    .map_err(|_| "Expected an integer tick count")?;
                if opt.ticks > 10_000 {
                    return Err("Maximum 10000 starting ticks".into());
                }
            }
            "--window" => {
                let arg = args.next().ok_or_else(missing)?;
                let (w, h) = arg
                    .split_once('x')
                    .ok_or("Expected a window such as 1280x800")?;
                opt.width = w.parse().map_err(|_| "Expected numeric width")?;
                opt.height = h.parse().map_err(|_| "Expected numeric height")?;
                if !(480..=7680).contains(&opt.width) || !(320..=4320).contains(&opt.height) {
                    return Err("Requested window outside 480x320 to 7680x4320".into());
                }
            }
            "--help" | "-h" => {
                let ids = Scene::ALL.map(|s| s.id()).join("|");
                println!("Physics Destruction Sim\n  --scene {ids}\n  --window 1280x800\n  --clean (hide controls)\n  --demo [--ticks N] (start after an example impact)\n  --screenshot PATH.png (draw one frame, save and exit)\n  --offscreen (write a fixed-size framebuffer with --screenshot)\n  --smoke (exercise every preset without a display)");
                return Ok(None);
            }
            _ if a.starts_with("-psn_") => {} // Some macOS launch services provide a process serial.
            _ => return Err(format!("Unknown option {a}; try --help.")),
        }
    }
    if opt.offscreen && opt.screenshot.is_none() {
        return Err("--offscreen requires --screenshot PATH.png".into());
    }
    Ok(Some(opt))
}

#[derive(Clone, Copy)]
enum Drag {
    Idle,
    Pending(Vec2),
    Orbit,
    Pan,
    Size,
}

struct App {
    ctx: Box<Context>,
    renderer: Renderer,
    hud: Hud,
    camera: Orbit,
    game: Sandbox,
    screenshot: Option<String>,
    offscreen: Option<(u32, u32)>,
    previous: Instant,
    fps_start: Instant,
    frames: u32,
    fps: u32,
    accumulator: f32,
    speed: usize,
    paused: bool,
    help: bool,
    browsing: Option<Scene>,
    hidden: bool,
    radius: f32,
    drag: Drag,
    mouse: Vec2,
    cursor: CursorIcon,
    shift: bool,
    arrow: [bool; 4],
}

fn physical() -> Vec2 {
    let (w, h) = window::screen_size();
    vec2(w, h).max(Vec2::ONE)
}
fn scale() -> f32 {
    ui::scale(physical(), window::dpi_scale())
}
fn extent() -> Vec2 {
    physical() / scale()
}
impl App {
    fn new(opt: Options, mut ctx: Box<Context>, viewport: Vec2) -> Self {
        let renderer = Renderer::new(ctx.as_mut());
        let hud = Hud::new(ctx.as_mut());
        let mut game = Sandbox::new(opt.scene);
        let camera = Orbit::frame(&game, viewport);
        if opt.demo {
            game.example_launch();
            for _ in 0..opt.ticks {
                game.advance();
            }
            game.validate();
        }
        let now = Instant::now();
        Self {
            ctx,
            renderer,
            hud,
            camera,
            game,
            screenshot: opt.screenshot,
            offscreen: opt
                .offscreen
                .then_some((opt.width as u32, opt.height as u32)),
            previous: now,
            fps_start: now,
            frames: 0,
            fps: 0,
            accumulator: 0.,
            speed: 0,
            paused: false,
            help: false,
            browsing: None,
            hidden: opt.clean,
            radius: DEFAULT_SIZE,
            drag: Drag::Idle,
            mouse: Vec2::splat(-1.),
            cursor: CursorIcon::Default,
            shift: false,
            arrow: [false; 4],
        }
    }

    fn draw_to(&mut self, size: Vec2, target: Option<RenderPass>) {
        // Refit on DPI changes and window resizes until the user takes
        // camera control. A deliberate close-up must survive resizing.
        if self.camera.fitted.is_some_and(|v| v != size) {
            self.camera = Orbit::frame(&self.game, size);
        }
        self.renderer.draw(
            self.ctx.as_mut(),
            &self.game,
            &self.camera,
            size.x / size.y,
            target,
        );
        let state = Status {
            stats: self.game.stats,
            scene: self.game.scene,
            paused: self.paused,
            size: self.radius,
            speed: self.speed,
            fps: self.fps,
            show_help: self.help,
            browsing: self.browsing,
            hidden: self.hidden,
        };
        self.hud
            .draw(self.ctx.as_mut(), &state, size, self.mouse, target);
    }

    // Use actual scene shaders, geometry and HUD even without a window drawable.
    fn capture_offscreen(&mut self, w: u32, h: u32) -> Result<(), Box<dyn std::error::Error>> {
        let params = TextureParams {
            width: w,
            height: h,
            ..Default::default()
        };
        let color = self.ctx.new_render_texture(params);
        let depth = self.ctx.new_render_texture(TextureParams {
            format: TextureFormat::Depth,
            ..params
        });
        let target = self.ctx.new_render_pass(color, Some(depth));
        let size = vec2(w as f32, h as f32);
        self.draw_to(size / ui::scale(size, 1.), Some(target));
        let mut pixels = vec![0; (w * h * 4) as usize];
        self.ctx.texture_read_pixels(color, &mut pixels);
        let path = self.screenshot.as_deref().ok_or("missing capture path")?;
        render::save(path, w as usize, h as usize, pixels)?;
        println!("Saved {path}");
        Ok(())
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Browse => {
                self.browsing = if self.browsing.is_some() {
                    None
                } else {
                    Some(self.game.scene)
                };
                self.drag = Drag::Idle;
                self.arrow = [false; 4];
                self.help = false;
            }
            Action::Choose(scene) => {
                self.browsing = None;
                self.drag = Drag::Idle;
                if scene != self.game.scene {
                    self.game = Sandbox::new(scene);
                    self.camera = Orbit::frame(&self.game, extent());
                    self.renderer.invalidate();
                    self.accumulator = 0.;
                }
            }
            Action::Pause => {
                self.paused = !self.paused;
                self.accumulator = 0.;
            }
            Action::Step => {
                self.paused = true;
                self.accumulator = 0.;
                self.game.advance();
            }
            Action::Speed => self.speed = (self.speed + 1) % SPEEDS.len(),
            Action::Reset => {
                self.game = Sandbox::new(self.game.scene);
                self.renderer.invalidate();
                self.accumulator = 0.;
            }
            Action::Frame => {
                self.camera = Orbit::frame(&self.game, extent());
            }
            Action::Size => {
                self.radius = self.hud.size_at(self.mouse.x);
                self.drag = Drag::Size;
            }
            Action::Smaller => self.radius = (self.radius - 0.25).max(MIN_SIZE),
            Action::Bigger => self.radius = (self.radius + 0.25).min(MAX_SIZE),
            Action::Help => {
                self.browsing = None;
                self.help = !self.help;
                self.drag = Drag::Idle;
            }
            Action::View | Action::None => {}
        }
    }

    fn launch(&mut self, p: Vec2) {
        let direction = self.camera.ray(p, extent());
        let eye = self.camera.eye();
        // Start ahead of the lens, never beyond the near side of the test volume.
        let lo = self.game.grid.origin - self.radius;
        let hi = self.game.grid.origin + self.game.grid.dim.as_vec3() + self.radius;
        let entry = ((lo - eye) / direction)
            .min((hi - eye) / direction)
            .max_element();
        let advance = (entry - 13.)
            .max(0.)
            .min((self.camera.distance - 48.).max(self.camera.distance * 0.72));
        let origin = eye + direction * advance;
        if origin.is_finite() && direction != Vec3::ZERO {
            self.game.launch(origin, direction, self.radius);
        }
    }

    fn handle_drag(&mut self, delta: Vec2) {
        match self.drag {
            Drag::Pending(start) if self.mouse.distance_squared(start) > 16. => {
                self.drag = Drag::Orbit;
                self.camera.rotate(self.mouse - start);
            }
            Drag::Orbit => self.camera.rotate(delta),
            Drag::Pan => self.camera.pan(delta, extent().y),
            Drag::Size => self.radius = self.hud.size_at(self.mouse.x),
            _ => {}
        }
    }

    fn refresh_cursor(&mut self) {
        let cursor = match self.drag {
            Drag::Size => CursorIcon::EWResize,
            Drag::Pan | Drag::Orbit => CursorIcon::Move,
            _ => match self.hud.hit(self.mouse) {
                Action::View => CursorIcon::Crosshair,
                Action::None => CursorIcon::Default,
                Action::Size => CursorIcon::EWResize,
                _ => CursorIcon::Pointer,
            },
        };
        if self.cursor != cursor {
            window::set_mouse_cursor(cursor);
            self.cursor = cursor;
        }
    }
}

impl EventHandler for App {
    fn update(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.previous).as_secs_f32().min(0.1);
        self.previous = now;
        if self.help || self.browsing.is_some() || self.screenshot.is_some() {
            return;
        }
        if self.arrow.iter().any(|&v| v) {
            let [left, right, up, down] = self.arrow.map(|v| if v { 1. } else { 0. });
            self.camera
                .rotate(vec2(left - right, up - down) * dt * 160.);
        }
        if !self.paused {
            self.accumulator += dt * SPEEDS[self.speed];
            while self.accumulator >= DT {
                self.game.advance();
                self.accumulator -= DT;
            }
        }
    }

    fn draw(&mut self) {
        if let Some((w, h)) = self.offscreen {
            if let Err(err) = self.capture_offscreen(w, h) {
                eprintln!("Offscreen rendering failed: {err}");
                std::process::exit(1);
            }
            window::order_quit();
            return;
        }
        self.draw_to(extent(), None);
        self.refresh_cursor();
        if let Some(path) = self.screenshot.take() {
            if let Err(err) = render::capture(&path) {
                eprintln!("Could not save {path}: {err}");
                std::process::exit(1);
            }
            println!("Saved {path}");
            window::order_quit();
        }
        self.ctx.commit_frame();
        self.frames += 1;
        let delta = self.fps_start.elapsed().as_secs_f32();
        if delta >= 0.5 {
            self.fps = (self.frames as f32 / delta).round() as u32;
            self.frames = 0;
            self.fps_start = Instant::now();
        }
    }

    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        let before = self.mouse;
        self.mouse = vec2(x, y) / scale();
        self.handle_drag(self.mouse - before);
    }
    fn mouse_button_down_event(&mut self, btn: MouseButton, x: f32, y: f32) {
        self.mouse = vec2(x, y) / scale();
        let action = self.hud.hit(self.mouse);
        if action != Action::View {
            if btn == MouseButton::Left {
                self.action(action);
            }
        } else if !self.help && self.browsing.is_none() {
            self.drag = match btn {
                MouseButton::Middle => Drag::Pan,
                MouseButton::Left | MouseButton::Right if self.shift => Drag::Pan,
                MouseButton::Left => Drag::Pending(self.mouse),
                MouseButton::Right => Drag::Orbit,
                _ => Drag::Idle,
            };
        }
    }
    fn mouse_button_up_event(&mut self, btn: MouseButton, x: f32, y: f32) {
        self.mouse = vec2(x, y) / scale();
        if let Drag::Pending(start) = self.drag {
            if btn == MouseButton::Left
                && !self.help
                && self.browsing.is_none()
                && self.hud.hit(self.mouse) == Action::View
                && start.distance_squared(self.mouse) <= 16.
            {
                self.launch(self.mouse);
            }
        }
        self.drag = Drag::Idle;
    }
    fn mouse_wheel_event(&mut self, _: f32, y: f32) {
        if self.help || self.browsing.is_some() {
            return;
        }
        let ticks = if cfg!(target_os = "windows") {
            y / 120.
        } else if cfg!(target_os = "macos") {
            y * 0.20
        } else {
            y
        };
        if self.hud.hit(self.mouse) == Action::Size {
            self.radius = (self.radius + ticks * 0.25).clamp(MIN_SIZE, MAX_SIZE);
        } else {
            self.camera.zoom(ticks.clamp(-6., 6.));
        }
    }
    fn key_down_event(&mut self, key: KeyCode, mods: KeyMods, repeat: bool) {
        use KeyCode::*;
        self.shift = mods.shift || matches!(key, LeftShift | RightShift);
        if key == Escape {
            if self.browsing.is_some() {
                self.action(Action::Browse);
            } else if self.help {
                self.action(Action::Help);
            } else {
                self.hidden = false;
                self.drag = Drag::Idle;
            }
            return;
        }
        if matches!(key, Slash | F1) && !repeat {
            self.action(Action::Help);
            return;
        }
        if self.help {
            return;
        }
        if key == S && !repeat {
            self.action(Action::Browse);
            return;
        }
        if !repeat {
            let shortcuts = [Key1, Key2, Key3, Key4, Key5, Key6, Key7, Key8, Key9, Key0];
            if let Some(i) = shortcuts.iter().position(|&k| k == key) {
                self.action(Action::Choose(Scene::ALL[i]));
                return;
            }
        }
        if let Some(focus) = self.browsing {
            match key {
                Left => self.browsing = Some(focus.offset(-4)),
                Right => self.browsing = Some(focus.offset(4)),
                Up => self.browsing = Some(focus.offset(-1)),
                Down => self.browsing = Some(focus.offset(1)),
                Enter | KpEnter if !repeat => self.action(Action::Choose(focus)),
                _ => {}
            }
            return;
        }
        match key {
            Left => self.arrow[0] = true,
            Right => self.arrow[1] = true,
            Up => self.arrow[2] = true,
            Down => self.arrow[3] = true,
            LeftBracket => self.action(Action::Smaller),
            RightBracket => self.action(Action::Bigger),
            Equal | KpAdd => self.camera.zoom(1.),
            Minus | KpSubtract => self.camera.zoom(-1.),
            _ if repeat => {}
            PageUp => self.action(Action::Choose(self.game.scene.offset(-1))),
            PageDown => self.action(Action::Choose(self.game.scene.offset(1))),
            Space => self.action(Action::Pause),
            Period => self.action(Action::Step),
            T => self.action(Action::Speed),
            R => self.action(Action::Reset),
            F => self.action(Action::Frame),
            H => self.hidden = !self.hidden,
            _ => {}
        }
    }
    fn key_up_event(&mut self, key: KeyCode, mods: KeyMods) {
        self.shift = mods.shift && !matches!(key, KeyCode::LeftShift | KeyCode::RightShift);
        for (i, k) in [KeyCode::Left, KeyCode::Right, KeyCode::Up, KeyCode::Down]
            .iter()
            .enumerate()
        {
            if *k == key {
                self.arrow[i] = false;
            }
        }
    }
    fn window_minimized_event(&mut self) {
        self.drag = Drag::Idle;
        self.arrow = [false; 4];
        self.shift = false;
    }
    fn window_restored_event(&mut self) {
        self.previous = Instant::now();
    }
}

fn main() {
    let opt = match parse(std::env::args().skip(1)) {
        Ok(Some(o)) => o,
        Ok(None) => return,
        Err(s) => {
            eprintln!("{s}");
            std::process::exit(2);
        }
    };
    let sample_count = match display::sample_count() {
        Ok(n) => n,
        #[cfg(target_os = "macos")]
        Err(_) if opt.screenshot.is_some() => {
            if let Err(e) = display::mac_capture(opt) {
                eprintln!("CGL capture failed: {e}");
                std::process::exit(1);
            }
            return;
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let conf = conf::Conf {
        window_title: "Physics Destruction Sim".into(),
        window_width: opt.width,
        window_height: opt.height,
        window_resizable: true,
        high_dpi: true,
        sample_count,
        platform: conf::Platform {
            swap_interval: Some(1),
            linux_wm_class: "physics-destruction-sim",
            ..Default::default()
        },
        icon: None,
        ..Default::default()
    };
    start(conf, move || {
        Box::new(App::new(opt, window::new_rendering_backend(), extent()))
    });
}
