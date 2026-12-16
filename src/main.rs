mod audio;
mod camera;
mod display;
mod drawable;
mod focus;
mod paint;
mod render;
mod replay;
mod tabletop;
mod ui;

use camera::{Orbit, Shake};
use glam::{vec2, Vec2, Vec3};
use miniquad::*;
use physics_destruction_sim::{
    grid::Scene,
    sim::{self, Burst, Detail, Sandbox, Sphere, DT},
};
use render::Renderer;
use replay::{Playback, Reel};
use std::time::{Duration, Instant};
use ui::{Action, Hud, Param, Status, SPEEDS};

struct Options {
    scene: Scene,
    detail: Detail,
    burst: Burst,
    screenshot: Option<String>,
    demo: bool,
    first_person: bool,
    ticks: u32,
    width: i32,
    height: i32,
    clean: bool,
    offscreen: bool,
    window_log: Option<String>,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut opt = Options {
        scene: Scene::Atrium,
        detail: Detail::default(),
        burst: Burst::Off,
        screenshot: None,
        demo: false,
        first_person: false,
        ticks: 64,
        width: 1280,
        height: 800,
        clean: false,
        offscreen: false,
        window_log: None,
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
            "--detail" => {
                let name = args.next().ok_or_else(missing)?;
                opt.detail = match name.as_str() {
                    "standard" => Detail::Standard,
                    "fine" => Detail::Fine,
                    _ => return Err("Choose --detail standard or --detail fine".into()),
                };
            }
            "--burst" => {
                let mode = args.next().ok_or_else(missing)?;
                opt.burst = Burst::ALL
                    .into_iter()
                    .find(|x| x.label().eq_ignore_ascii_case(&mode))
                    .ok_or("Choose --burst off|1|2|3")?;
            }
            "--demo" => opt.demo = true,
            "--first-person" => opt.first_person = true,
            "--clean" => opt.clean = true,
            "--offscreen" => opt.offscreen = true,
            "--window-log" => opt.window_log = Some(args.next().ok_or_else(missing)?),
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
                println!("Physics Destruction Sim\n  --scene {ids}\n  --detail fine|standard (default fine)\n  --window 1280x800\n  --window-log PATH (save local drawable diagnostics)\n  --first-person (start in free view)\n  --clean (hide controls)\n  --burst off|1|2|3 (default off)\n  --demo [--ticks N] (start after an example impact)\n  --screenshot PATH.png (draw one frame, save and exit)\n  --offscreen (write a fixed-size framebuffer with --screenshot)\n  --smoke (exercise every preset without a display)");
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
    Slider(Param),
    Timeline,
}

struct App {
    ctx: Box<Context>,
    renderer: Renderer,
    hud: Hud,
    camera: Orbit,
    shake: Shake,
    game: Sandbox,
    audio: audio::Audio,
    reel: Reel,
    watch: Option<Playback>,
    lab: Option<Box<tabletop::Lab>>,
    notice: Option<(&'static str, Instant)>,
    shown_flight: bool,
    return_hidden: bool,
    screenshot: Option<String>,
    offscreen: Option<(u32, u32)>,
    previous: Instant,
    minimized: bool,
    suspended: bool,
    drawable: drawable::DrawableGate,
    log: Option<std::fs::File>,
    fps_start: Instant,
    frames: u32,
    fps: u32,
    accumulator: f32,
    speed: usize,
    paused: bool,
    help: bool,
    browsing: Option<Scene>,
    selection: Detail,
    hidden: bool,
    sphere: Sphere,
    burst: Burst,
    captured: bool,
    movement: [bool; 6],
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
        let mut log =
            opt.window_log
                .as_deref()
                .and_then(|path| match std::fs::File::create(path) {
                    Ok(file) => Some(file),
                    Err(err) => {
                        eprintln!("Could not open window log: {err}");
                        None
                    }
                });
        if let Some(file) = log.as_mut() {
            use std::io::Write;
            let build = option_env!("FRACTURE_BUILD").unwrap_or("source");
            let _ = writeln!(
                file,
                "Fracture {} ({build}) · {}",
                env!("CARGO_PKG_VERSION"),
                ctx.info().gl_version_string
            );
        }
        let renderer = Renderer::new(ctx.as_mut());
        let hud = Hud::new(ctx.as_mut());
        let mut game = Sandbox::with_detail(opt.scene, opt.detail);
        let mut camera = Orbit::frame(&game, viewport);
        if opt.first_person {
            camera.toggle(&game);
        }
        let mut reel = Reel::default();
        if opt.demo {
            reel.begin(&game, None);
            game.example_with_burst(opt.burst);
            reel.record_sounds(game.stats.ticks, &game.take_sounds());
            for _ in 0..opt.ticks {
                game.advance();
                reel.record(&game, false);
                reel.record_sounds(game.stats.ticks, &game.take_sounds());
            }
            game.validate();
        }
        let audio = if opt.screenshot.is_some() {
            audio::Audio::silent()
        } else {
            audio::Audio::new()
        };
        audio.sync(
            &camera,
            game.dimensions().length(),
            SPEEDS[0],
            physics_destruction_sim::sim::MotionAudio::default(),
            false,
        );
        let now = Instant::now();
        Self {
            ctx,
            renderer,
            hud,
            camera,
            shake: Shake::default(),
            game,
            audio,
            reel,
            watch: None,
            lab: None,
            notice: (!opt.demo && !opt.first_person).then_some((
                "Click to launch     ·     Drag to orbit     ·     WASD to fly",
                now + std::time::Duration::from_secs(8),
            )),
            shown_flight: false,
            return_hidden: false,
            screenshot: opt.screenshot,
            offscreen: opt
                .offscreen
                .then_some((opt.width as u32, opt.height as u32)),
            previous: now,
            minimized: false,
            suspended: false,
            drawable: drawable::DrawableGate::default(),
            log,
            fps_start: now,
            frames: 0,
            fps: 0,
            accumulator: 0.,
            speed: 0,
            paused: false,
            help: false,
            browsing: None,
            selection: opt.detail,
            hidden: opt.clean,
            sphere: Hud::startup_sphere(),
            burst: opt.burst,
            captured: false,
            movement: [false; 6],
            drag: Drag::Idle,
            mouse: Vec2::splat(-1.),
            cursor: CursorIcon::Default,
            shift: false,
            arrow: [false; 4],
        }
    }

    fn draw_to(&mut self, size: Vec2, target: Option<RenderPass>) {
        if let Some(lab) = &self.lab {
            if self.camera.fitted.is_some_and(|v| v != size) {
                self.camera = Orbit::table(lab.world.arrangement, size);
            }
            self.renderer.draw_table(
                self.ctx.as_mut(),
                &self.camera,
                &lab.world,
                lab.phase(),
                size.x / size.y,
                target,
            );
            self.hud.draw_lab(
                self.ctx.as_mut(),
                size,
                self.mouse,
                target,
                lab.status(
                    self.hidden,
                    self.help,
                    self.audio.muted(),
                    &self.camera,
                    size,
                ),
            );
            return;
        }
        // Refit on DPI changes and window resizes until the user takes
        // camera control. A deliberate close-up must survive resizing.
        if !self.camera.first_person() && self.camera.fitted.is_some_and(|v| v != size) {
            self.camera = Orbit::frame(&self.game, size);
        }
        let replay = self.watch.as_ref().map(|w| self.reel.sample(w.position));
        let view_cam = if self.screenshot.is_some() {
            self.camera
        } else {
            self.shake.apply(self.camera)
        };
        self.renderer.draw(
            self.ctx.as_mut(),
            &self.game,
            &view_cam,
            render::DrawTime {
                sample: replay.or_else(|| self.reel.live_sample(self.game.stats)),
                sub_tick: if self.paused || self.watch.is_some() {
                    1.
                } else {
                    self.accumulator / DT
                },
            },
            size.x / size.y,
            target,
        );
        let state = Status {
            stats: replay.map_or(self.game.stats, |r| r.frame.stats),
            available: self.reel.available(),
            replay: self.watch.as_ref().map(|w| ui::Transport {
                position: w.position,
                duration: self.reel.duration(),
                first_break: self.reel.first_break(),
            }),
            notice: self.notice.and_then(|(msg, end)| {
                let remaining = end.saturating_duration_since(Instant::now()).as_secs_f32();
                (remaining > 0.).then_some((msg, (remaining * 4.).min(1.)))
            }),
            scene: self.game.scene,
            paused: self.watch.as_ref().map_or(self.paused, |w| w.paused),
            sphere: self.sphere,
            burst: self.burst,
            captured: self.captured,
            first_person: self.camera.first_person(),
            speed: self.watch.as_ref().map_or(self.speed, |w| w.speed),
            fps: self.fps,
            show_help: self.help,
            browsing: self.browsing,
            selection: self.selection,
            hidden: self.hidden,
            muted: self.audio.muted(),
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

    fn capture(&mut self, active: bool) {
        let active = active && self.camera.first_person();
        if self.captured != active {
            self.captured = active;
            window::set_cursor_grab(active);
            window::show_mouse(!active);
            if active && !self.shown_flight {
                self.shown_flight = true;
                self.cue("W / S follow your view     ·     Q / E down and up     ·     Esc releases the mouse",5.5);
            } else {
                self.notice = None;
            }
            self.mouse = Vec2::splat(-1.);
        }
        self.drag = Drag::Idle;
        self.arrow = [false; 4];
        self.movement = [false; 6];
    }
    fn cue(&mut self, text: &'static str, seconds: f32) {
        self.notice = Some((
            text,
            Instant::now() + std::time::Duration::from_secs_f32(seconds),
        ));
    }
    fn clear_window_input(&mut self) {
        self.capture(false);
        self.mouse = Vec2::splat(-1.);
        self.shift = false;
    }
    fn react_shake(&mut self, events: &[sim::SoundEvent]) {
        use sim::SoundKind;
        let eye = self.camera.eye();
        let ref_dist = if self.camera.first_person() {
            55.
        } else {
            self.camera
                .distance
                .max(self.game.dimensions().length() * 0.65)
                .clamp(45., 420.)
        };
        for event in events {
            let dist = eye.distance(event.position);
            let atten = 1. / (1. + (dist / ref_dist).powi(2) * 0.55);
            match event.kind {
                SoundKind::Launch {
                    radius,
                    speed,
                    weight,
                    ..
                } => {
                    let kick = ((radius / 5.5) * 0.35 + (weight / 4.) * 0.35 + (speed / 2.) * 0.2)
                        .clamp(0.18, 0.85);
                    self.shake.add_recoil(kick);
                }
                SoundKind::Impact { intensity, .. } => {
                    self.shake.add_trauma(0.42 * intensity.min(1.3) * atten);
                }
                SoundKind::BurstPop { burst } => {
                    let lvl = burst as usize as f32;
                    self.shake.add_trauma((0.28 + 0.18 * lvl) * atten);
                }
                SoundKind::Collapse { cells, .. } => {
                    let scale = ((cells as f32).ln_1p() / 10.).clamp(0.25, 1.);
                    self.shake.add_trauma(0.38 * scale * atten);
                }
                SoundKind::BlockHit {
                    intensity,
                    size,
                    tabletop: false,
                } if size >= 2.2 && intensity > 0.35 => {
                    self.shake
                        .add_trauma(0.08 * intensity * (size / 4.).min(1.5) * atten);
                }
                _ => {}
            }
        }
    }

    fn simulate(&mut self) {
        self.renderer.remember_blocks(&self.game);
        self.game.advance();
        let sounds = self.game.take_sounds();
        self.react_shake(&sounds);
        self.reel.record(&self.game, false);
        self.reel.record_sounds(self.game.stats.ticks, &sounds);
        self.audio.play(sounds);
    }
    fn replay(&mut self) {
        self.audio.silence_beds();
        self.shake.clear();
        if let Some(watch) = self.watch.take() {
            self.camera = watch.live_camera;
            self.hidden = self.return_hidden;
            self.capture(watch.was_captured && focus::foreground());
            self.notice = None;
            self.previous = Instant::now();
            return;
        }
        self.reel.record(&self.game, true);
        if !self.reel.available() {
            self.cue(
                if self.paused && self.game.stats.launches > 0 {
                    "Resume or step to record the launch"
                } else {
                    "Launch a sphere to record a replay"
                },
                2.6,
            );
            return;
        }
        self.watch = Some(Playback::new(self.camera, self.captured, self.speed));
        self.return_hidden = self.hidden;
        self.hidden = false;
        self.capture(false);
        self.notice = None;
        self.check_replay_view();
        self.previous = Instant::now();
    }
    fn check_replay_view(&mut self) {
        if let Some(w) = &self.watch {
            let p = self.camera.eye();
            if self.camera.first_person() && self.reel.sample(w.position).frame.blocked(p, p) {
                self.capture(false);
                self.camera = Orbit::frame(&self.game, extent());
                self.cue(
                    "Showing the whole scene · the previous view is inside a block",
                    2.5,
                );
            }
        }
    }
    fn scrub(&mut self) {
        if let Some(lab) = &mut self.lab {
            lab.seek(ui::table_fraction(extent().x, self.mouse.x));
            return;
        }
        if let Some(w) = &mut self.watch {
            w.scrub(ui::scrub_fraction(extent().x, self.mouse.x), &self.reel);
            self.check_replay_view();
        }
    }
    fn restore(&mut self) {
        self.action(Action::Reset);
        self.action(Action::Frame);
        self.sphere = Sphere::default();
        self.burst = Burst::Off;
        self.speed = 0;
        self.paused = false;
        self.hidden = false;
        self.cue("Scene, camera and settings restored", 2.);
    }
    fn switch_view(&mut self) {
        self.camera.toggle(&self.game);
        self.capture(self.camera.first_person());
    }
    fn move_key(key: KeyCode) -> Option<usize> {
        use KeyCode::*;
        [A, D, Q, E, W, S].iter().position(|&k| k == key)
    }

    fn action(&mut self, action: Action) {
        if self.lab.is_some() {
            self.table_action(action);
            return;
        }
        if let Some(w) = &mut self.watch {
            match action {
                Action::Pause => {
                    w.toggle(&self.reel);
                    self.check_replay_view();
                    return;
                }
                Action::Step | Action::Previous => {
                    w.step(action == Action::Step, &self.reel);
                    self.check_replay_view();
                    return;
                }
                Action::Reset => {
                    w.position = 0.;
                    self.check_replay_view();
                    return;
                }
                Action::Rate(speed) => {
                    w.speed = speed;
                    return;
                }
                Action::Speed => {
                    w.speed = (w.speed + 1) % SPEEDS.len();
                    return;
                }
                Action::FirstBreak => {
                    if let Some(t) = self.reel.first_break() {
                        w.paused = true;
                        w.position = t;
                        self.check_replay_view();
                    }
                    return;
                }
                Action::Scrub => {
                    self.drag = Drag::Timeline;
                    self.scrub();
                    return;
                }
                Action::Mute => {
                    let muted = self.audio.toggle_mute();
                    self.cue(if muted { "Sound muted" } else { "Sound on" }, 1.4);
                    return;
                }
                Action::Choose(_)
                | Action::Detail(_)
                | Action::Change(_)
                | Action::Effect(_)
                | Action::Browse => return,
                _ => {}
            }
        }
        match action {
            Action::Lab if self.watch.is_none() => self.open_table(),
            Action::Lab | Action::Layout(_) => {}
            Action::Tray => {
                self.hud.folded = !self.hud.folded;
                self.notice = None;
                self.drag = Drag::Idle;
            }
            Action::Replay => self.replay(),
            Action::Scrub | Action::Previous | Action::FirstBreak => {}
            Action::Effect(mode) => {
                self.burst = mode;
                self.cue(mode.hint(), 1.6);
            }
            Action::Camera => self.switch_view(),
            Action::Detail(d) => self.selection = d,
            Action::Browse => {
                self.capture(false);
                self.selection = self.game.detail;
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
                if self.browsing.is_none() {
                    self.selection = self.game.detail;
                }
                self.browsing = None;
                self.drag = Drag::Idle;
                if scene != self.game.scene || self.selection != self.game.detail {
                    let was_flying = self.camera.first_person();
                    self.reel.clear();
                    self.audio.silence_beds();
                    self.shake.clear();
                    self.notice = None;
                    self.game = Sandbox::with_detail(scene, self.selection);
                    self.camera = Orbit::frame(&self.game, extent());
                    if was_flying {
                        self.camera.toggle(&self.game);
                    }
                    self.renderer.invalidate();
                    self.accumulator = 0.;
                }
            }
            Action::Pause => {
                self.notice = None;
                self.paused = !self.paused;
                if self.paused {
                    self.audio.silence_beds();
                }
                self.renderer.snap_blocks();
                self.accumulator = 0.;
            }
            Action::Step => {
                self.notice = None;
                self.paused = true;
                self.accumulator = 0.;
                self.simulate();
            }
            Action::Rate(speed) => self.speed = speed,
            Action::Speed => self.speed = (self.speed + 1) % SPEEDS.len(),
            Action::Reset => {
                self.reel.clear();
                self.audio.silence_beds();
                self.shake.clear();
                self.notice = None;
                self.game = Sandbox::with_detail(self.game.scene, self.game.detail);
                // A reset can rebuild blocks around a camera that flew
                // through a previous opening. Never leave the viewer trapped.
                let eye = self.camera.eye();
                if self.camera.first_person() && self.game.contact(eye, eye, 0.8).is_some() {
                    self.camera = Orbit::frame(&self.game, extent());
                    self.camera.toggle(&self.game);
                }
                self.renderer.invalidate();
                self.accumulator = 0.;
            }
            Action::Frame => {
                self.capture(false);
                self.camera = Orbit::frame(&self.game, extent());
            }
            Action::Change(kind) => {
                self.hud.adjust(kind, self.mouse.x, &mut self.sphere);
                self.drag = Drag::Slider(kind);
            }
            Action::Help => {
                self.capture(false);
                self.browsing = None;
                self.help = !self.help;
                self.drag = Drag::Idle;
            }
            Action::Mute => {
                let muted = self.audio.toggle_mute();
                self.cue(if muted { "Sound muted" } else { "Sound on" }, 1.4);
            }
            Action::View | Action::None => {}
        }
    }

    fn launch(&mut self, p: Vec2) {
        if self.watch.is_some() {
            return;
        }
        self.reel
            .begin(&self.game, self.renderer.current_surface(&self.game));
        self.notice = None;
        if self.paused {
            self.cue("Paused · Space to resume or period to step", 3.);
        }
        let direction = self.camera.ray(p, extent());
        let eye = self.camera.eye();
        self.game
            .from_view_with_burst(eye, direction, self.sphere, self.burst);
        let sounds = self.game.take_sounds();
        self.react_shake(&sounds);
        self.reel.record_sounds(self.game.stats.ticks, &sounds);
        self.audio.play(sounds);
    }

    fn handle_drag(&mut self, delta: Vec2) {
        match self.drag {
            Drag::Pending(start) if self.mouse.distance_squared(start) > 16. => {
                self.drag = Drag::Orbit;
                self.camera.rotate(self.mouse - start);
            }
            Drag::Orbit => self.camera.rotate(delta),
            Drag::Pan => self.camera.pan(delta, extent().y),
            Drag::Timeline => self.scrub(),
            Drag::Slider(kind) => self.hud.adjust(kind, self.mouse.x, &mut self.sphere),
            _ => {}
        }
    }

    fn refresh_cursor(&mut self) {
        if self.captured {
            return;
        }
        let cursor = match self.drag {
            Drag::Slider(_) | Drag::Timeline => CursorIcon::EWResize,
            Drag::Pan | Drag::Orbit => CursorIcon::Move,
            _ => match self.hud.hit(self.mouse) {
                Action::View if self.watch.is_some() || self.lab.is_some() => CursorIcon::Move,
                Action::View => CursorIcon::Crosshair,
                Action::None => CursorIcon::Default,
                Action::Change(_) | Action::Scrub => CursorIcon::EWResize,
                _ => CursorIcon::Pointer,
            },
        };
        if self.cursor != cursor {
            window::set_mouse_cursor(cursor);
            self.cursor = cursor;
        }
    }
}

// Bound catch-up work, not the fixed physics step. A slow frame must not
// queue a second long stretch of simulation before the next input poll.
// No state is skipped: under sustained load game time simply runs slower.
fn pace(
    mut debt: f32,
    frame_time: f32,
    earlier_work: Duration,
    mut tick: impl FnMut() -> Duration,
) -> f32 {
    // A display running at 20 Hz normally needs four or five ticks per
    // frame. A fixed 12 ms cutoff starves it even when full speed is
    // sustainable. Allow more catch-up on slower displays, but cap stalls.
    let budget = Duration::from_secs_f32((frame_time * 0.72).clamp(0.012, 0.040));
    let slack = (budget / 8).max(Duration::from_millis(2));
    let mut previous = earlier_work;
    while debt >= DT {
        debt -= DT;
        let elapsed = tick();
        if elapsed >= budget {
            return debt.min(2. * DT);
        }
        let last_tick = elapsed.saturating_sub(previous);
        previous = elapsed;
        // Keep the final ordinary due tick and tolerate a small overshoot.
        // When catching up several steps after a stall, don't blindly start
        // another expensive one. Retain the debt unless we actually overran.
        if debt >= 2. * DT && elapsed + last_tick > budget + slack {
            return debt.min(0.1);
        }
    }
    debt
}

impl EventHandler for App {
    fn update(&mut self) {
        let now = Instant::now();
        let (w, h) = window::screen_size();
        let dims = if self.minimized || focus::minimized() {
            None
        } else {
            drawable::dimensions(w, h)
        };
        let suspended = self.screenshot.is_none() && !self.drawable.ready(dims);
        if suspended != self.suspended {
            if let Some(file) = self.log.as_mut() {
                use std::io::Write;
                let _ = writeln!(
                    file,
                    "suspended={suspended} minimized={} framebuffer={w}x{h} drawable={dims:?}",
                    self.minimized
                );
            }
            self.suspended = suspended;
            self.clear_window_input();
            self.previous = now;
            self.fps_start = now;
            self.frames = 0;
        }
        if suspended {
            self.audio.silence_beds();
            // Nonblocking backends continue delivering frames without a
            // drawable. Yield the thread instead of busy-spinning offscreen.
            std::thread::sleep(Duration::from_millis(12));
            return;
        }
        let dt = now.duration_since(self.previous).as_secs_f32().min(0.1);
        self.previous = now;
        if self.help || self.browsing.is_some() || self.screenshot.is_some() {
            self.audio.silence_beds();
            return;
        }
        if self.captured && !focus::foreground() {
            self.capture(false);
            self.shift = false;
        }
        if self.captured {
            let move_by = camera::travel(self.movement, dt, self.shift);
            if move_by != Vec3::ZERO {
                if let Some(w) = &self.watch {
                    let frame = self.reel.sample(w.position).frame;
                    self.camera.fly_with(move_by, |a, b| frame.blocked(a, b));
                } else {
                    self.camera.fly(move_by, &self.game);
                }
            }
        }
        if self.arrow.iter().any(|&v| v) {
            let [left, right, up, down] = self.arrow.map(|v| if v { 1. } else { 0. });
            self.camera
                .rotate(vec2(left - right, up - down) * dt * 160.);
        }
        if let Some(lab) = &mut self.lab {
            self.shake.clear();
            self.audio.sync(
                &self.camera,
                lab.world.arrangement.dimensions().length(),
                lab.speed_scale(),
                physics_destruction_sim::sim::MotionAudio::default(),
                false,
            );
            lab.update(dt, &self.audio);
        } else if let Some(w) = &mut self.watch {
            let before = w.position;
            w.advance(dt, &self.reel);
            let rate = SPEEDS[w.speed];
            self.shake.tick(dt, if w.paused { 0. } else { rate });
            self.audio.sync(
                &self.camera,
                self.game.dimensions().length(),
                rate,
                self.reel.motion_at(w.position),
                !w.paused,
            );
            if w.position > before {
                let events: Vec<_> = self.reel.sounds_between(before, w.position).collect();
                self.react_shake(&events);
                self.audio.play(events);
            }
        } else if !self.paused {
            let span = self.game.dimensions().length();
            let rate = SPEEDS[self.speed];
            self.shake.tick(dt, rate);
            let motion = self.game.motion_audio();
            if motion.rumble > 0.25 {
                self.shake.add_trauma(motion.rumble * dt * 0.55);
            }
            self.audio.sync(&self.camera, span, rate, motion, true);
            let due = self.accumulator + dt * rate;
            self.accumulator = pace(due, dt, now.elapsed(), || {
                self.simulate();
                now.elapsed()
            });
            self.audio
                .sync(&self.camera, span, rate, self.game.motion_audio(), true);
        } else {
            self.shake.tick(dt, 0.);
            self.audio.sync(
                &self.camera,
                self.game.dimensions().length(),
                SPEEDS[self.speed],
                physics_destruction_sim::sim::MotionAudio::default(),
                false,
            );
        }
    }

    fn draw(&mut self) {
        if self.suspended {
            return;
        }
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

    fn raw_mouse_motion(&mut self, dx: f32, dy: f32) {
        if !self.suspended && self.captured {
            self.camera.rotate(vec2(dx, dy));
        }
    }
    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        if self.suspended || self.minimized {
            return;
        }
        if self.captured {
            return;
        }
        let before = self.mouse;
        self.mouse = vec2(x, y) / scale();
        if self.browsing.is_some() && self.mouse != before {
            if let Action::Choose(focus) = self.hud.hit(self.mouse) {
                self.browsing = Some(focus);
            }
        }
        self.handle_drag(self.mouse - before);
    }
    fn mouse_button_down_event(&mut self, btn: MouseButton, x: f32, y: f32) {
        if self.suspended || self.minimized {
            return;
        }
        if self.captured {
            match btn {
                MouseButton::Left => self.launch(extent() * 0.5),
                MouseButton::Right => self.capture(false),
                _ => {}
            }
            return;
        }
        self.mouse = vec2(x, y) / scale();
        let action = self.hud.hit(self.mouse);
        if action != Action::View {
            if btn == MouseButton::Right && self.watch.is_none() {
                if let Action::Change(kind) = action {
                    kind.restore(&mut self.sphere);
                    self.cue("Default value restored", 1.45);
                }
            } else if btn == MouseButton::Left {
                if action == Action::Reset
                    && self.shift
                    && self.watch.is_none()
                    && self.lab.is_none()
                {
                    self.restore();
                } else {
                    self.action(action);
                }
            }
        } else if !self.help && self.browsing.is_none() {
            if self.camera.first_person() {
                if btn == MouseButton::Left {
                    self.capture(true);
                }
                return;
            }
            self.drag = match btn {
                MouseButton::Middle => Drag::Pan,
                MouseButton::Left | MouseButton::Right if self.shift => Drag::Pan,
                MouseButton::Left if self.watch.is_some() || self.lab.is_some() => Drag::Orbit,
                MouseButton::Left => Drag::Pending(self.mouse),
                MouseButton::Right => Drag::Orbit,
                _ => Drag::Idle,
            };
        }
    }
    fn mouse_button_up_event(&mut self, btn: MouseButton, x: f32, y: f32) {
        if self.suspended || self.minimized {
            return;
        }
        if self.captured {
            return;
        }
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
        if self.suspended || self.minimized {
            return;
        }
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
        if self.watch.is_some() || self.lab.is_some() {
            if !self.camera.first_person() {
                self.camera.zoom(ticks.clamp(-6., 6.));
            }
            return;
        }
        if let Action::Change(kind) = self.hud.hit(self.mouse) {
            kind.step(&mut self.sphere, ticks);
        } else if self.camera.first_person() {
            Param::Size.step(&mut self.sphere, ticks);
        } else {
            self.camera.zoom(ticks.clamp(-6., 6.));
        }
    }
    fn key_down_event(&mut self, key: KeyCode, mods: KeyMods, repeat: bool) {
        if self.suspended || self.minimized {
            return;
        }
        use KeyCode::*;
        self.shift = mods.shift || matches!(key, LeftShift | RightShift);
        if self.lab.is_some() {
            self.table_key(key, mods, repeat);
            return;
        }
        if key == Escape {
            if self.captured {
                self.capture(false);
            } else if self.browsing.is_some() {
                self.action(Action::Browse);
            } else if self.help {
                self.action(Action::Help);
            } else if self.watch.is_some() {
                self.replay();
            } else {
                self.notice = None;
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
        if key == G
            && !repeat
            && !mods.alt
            && !mods.logo
            && !mods.ctrl
            && self.browsing.is_none()
            && self.watch.is_none()
        {
            self.action(Action::Lab);
            return;
        }
        if key == L && !repeat && !mods.alt && !mods.logo && !mods.ctrl && self.browsing.is_none() {
            self.replay();
            return;
        }
        if self.watch.is_some()
            && matches!(
                key,
                Tab | PageUp
                    | PageDown
                    | Key1
                    | Key2
                    | Key3
                    | Key4
                    | Key5
                    | Key6
                    | Key7
                    | Key8
                    | Key9
                    | Key0
                    | J
                    | K
                    | N
                    | M
                    | LeftBracket
                    | RightBracket
                    | Backspace
            )
        {
            return;
        }
        if key == Tab && !mods.alt && !mods.logo && !repeat {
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
                B if !repeat => self.action(Action::Detail(match self.selection {
                    Detail::Fine => Detail::Standard,
                    Detail::Standard => Detail::Fine,
                })),
                Left => self.browsing = Some(ui::navigate(focus, -1, 0)),
                Right => self.browsing = Some(ui::navigate(focus, 1, 0)),
                Up => self.browsing = Some(ui::navigate(focus, 0, -1)),
                Down => self.browsing = Some(ui::navigate(focus, 0, 1)),
                Home => self.browsing = Some(Scene::Skyline),
                Enter | KpEnter if !repeat => self.action(Action::Choose(focus)),
                _ => {}
            }
            return;
        }
        if let Some(i) = Self::move_key(key) {
            if repeat || mods.alt || mods.logo || mods.ctrl {
                return;
            }
            if !self.camera.first_person() {
                self.switch_view();
            }
            if !self.captured {
                self.capture(true);
            }
            self.movement[i] = true;
            return;
        }
        match key {
            Left => self.arrow[0] = true,
            Right => self.arrow[1] = true,
            Up => self.arrow[2] = true,
            Down => self.arrow[3] = true,
            LeftBracket => Param::Size.step(&mut self.sphere, -1.),
            RightBracket => Param::Size.step(&mut self.sphere, 1.),
            J => Param::Velocity.step(&mut self.sphere, -1.),
            K => Param::Velocity.step(&mut self.sphere, 1.),
            N => Param::Weight.step(&mut self.sphere, -1.),
            M => Param::Weight.step(&mut self.sphere, 1.),
            Equal | KpAdd if !self.camera.first_person() => self.camera.zoom(1.),
            Minus | KpSubtract if !self.camera.first_person() => self.camera.zoom(-1.),
            _ if repeat => {}
            PageUp => self.action(Action::Choose(self.game.scene.offset(-1))),
            PageDown => self.action(Action::Choose(self.game.scene.offset(1))),
            V => self.switch_view(),
            C if self.watch.is_none() && !mods.ctrl && !mods.logo && !mods.alt => {
                self.action(Action::Tray)
            }
            B if !mods.ctrl && !mods.alt && !mods.logo => {
                self.action(Action::Effect(self.burst.next()))
            }
            Space => self.action(Action::Pause),
            Period => self.action(Action::Step),
            T => self.action(Action::Speed),
            R if self.shift && self.watch.is_none() => self.restore(),
            R => self.action(Action::Reset),
            Comma => self.action(Action::Previous),
            Backspace => {
                self.sphere = Sphere::default();
                self.burst = Burst::Off;
                self.cue("Sphere settings restored", 1.8);
            }
            F => self.action(Action::Frame),
            H => self.hidden = !self.hidden,
            U if !mods.ctrl && !mods.alt && !mods.logo => self.action(Action::Mute),
            _ => {}
        }
    }
    fn key_up_event(&mut self, key: KeyCode, mods: KeyMods) {
        self.shift = mods.shift && !matches!(key, KeyCode::LeftShift | KeyCode::RightShift);
        if let Some(i) = Self::move_key(key) {
            self.movement[i] = false;
        }
        for (i, k) in [KeyCode::Left, KeyCode::Right, KeyCode::Up, KeyCode::Down]
            .iter()
            .enumerate()
        {
            if *k == key {
                self.arrow[i] = false;
            }
        }
    }
    fn quit_requested_event(&mut self) {
        self.capture(false);
    }
    fn window_minimized_event(&mut self) {
        // The Win32 callback can be inside WM_SIZE. Defer input/window API
        // calls to update() after that dispatch has returned.
        self.minimized = true;
        self.drawable.reset();
    }
    fn window_restored_event(&mut self) {
        self.minimized = false;
        self.drawable.reset();
        self.previous = Instant::now();
    }
    fn resize_event(&mut self, _width: f32, _height: f32) {
        self.drawable.reset();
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

#[cfg(test)]
mod pacing_tests {
    use super::*;

    #[test]
    fn a_slow_frame_yields_to_input_and_limits_future_debt() {
        let mut steps = 0;
        let carry = pace(8.5 * DT, 0.1, Duration::ZERO, || {
            steps += 1;
            Duration::from_millis(steps * 21)
        });
        assert_eq!(steps, 2);
        assert_eq!(carry, 2. * DT);
        let remainder = pace(carry + DT * 0.25, 0.016, Duration::ZERO, || {
            steps += 1;
            Duration::from_millis(1)
        });
        assert_eq!(steps, 4);
        assert!((remainder - DT * 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_slow_display_can_advance_the_full_game_clock() {
        // One second at 20 Hz. A 6 ms tick leaves ample time to draw but a
        // fixed 12 ms cutoff would have run at less than half speed.
        let mut debt = 0.;
        let mut total_steps = 0;
        for _ in 0..20 {
            let mut work = Duration::ZERO;
            debt = pace(debt + 0.05, 0.05, Duration::ZERO, || {
                total_steps += 1;
                work += Duration::from_millis(6);
                work
            });
        }
        assert!(total_steps >= 89);
        assert!((total_steps as f32 * DT + debt - 1.).abs() < 0.0001);
        assert!(debt < DT);
    }

    #[test]
    fn predictable_overrun_yields_before_the_second_tick_and_retains_debt() {
        let mut steps = 0;
        let due = 0.10;
        let carry = pace(due, 0.10, Duration::ZERO, || {
            steps += 1;
            Duration::from_millis(26 * steps)
        });
        assert_eq!(steps, 1);
        assert!((carry - (due - DT)).abs() < 1e-6);
        let mut cheap = 0;
        let carry = pace(carry, 0.033, Duration::ZERO, || {
            cheap += 1;
            Duration::from_millis(cheap)
        });
        assert!(((steps + cheap) as f32 * DT + carry - due).abs() < 1e-6);
        assert!(carry < DT);
    }

    #[test]
    fn clock_progress_stays_exact_when_the_display_and_solver_are_sustainable() {
        for (hz, millis) in [(20, 8), (30, 8), (60, 6), (120, 5), (144, 4)] {
            for speed in SPEEDS {
                let dt = 1.0 / hz as f32;
                let mut debt = 0.;
                let mut ticks = 0;
                for _ in 0..hz * 5 {
                    let mut elapsed = Duration::ZERO;
                    debt = pace(debt + dt * speed, dt, Duration::ZERO, || {
                        ticks += 1;
                        elapsed += Duration::from_millis(millis);
                        elapsed
                    });
                }
                assert!((ticks as f32 * DT + debt - 5. * speed).abs() < 0.0005);
                assert!(debt < DT, "{hz} Hz, {speed} speed: {debt}");
            }
        }
    }

    #[test]
    fn input_cost_is_not_mistaken_for_an_expensive_physics_step() {
        let input = Duration::from_millis(18);
        let mut steps = 0;
        let debt = pace(4.2 * DT, 0.050, input, || {
            steps += 1;
            input + Duration::from_millis(2 * steps)
        });
        assert_eq!(steps, 4);
        assert!((debt - 0.2 * DT).abs() < 1e-6);
    }

    #[test]
    fn cheap_steps_preserve_the_full_clock_and_fraction() {
        let mut steps = 0;
        let remainder = pace(7.5 * DT, 0.09, Duration::ZERO, || {
            steps += 1;
            Duration::from_millis(steps)
        });
        assert_eq!(steps, 7);
        assert!((remainder - 0.5 * DT).abs() < 1e-6);
        assert_eq!(
            pace(remainder, 0.016, Duration::ZERO, || unreachable!()),
            remainder
        );
    }
}
