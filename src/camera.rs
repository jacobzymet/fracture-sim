use glam::{vec2, vec3, Mat4, Vec2, Vec3};
use physics_destruction_sim::{
    grid::Scene,
    sim::{gravity::Arrangement, Sandbox},
};

const FLIGHT_SPEED: f32 = 48.;
const BOOST: f32 = 3.25;

// Both live and replay use this input path. Movement uses wall-clock time,
// independent of simulation speed; opposing keys cancel before normalization.
pub fn travel(keys: [bool; 6], dt: f32, boost: bool) -> Vec3 {
    let [a, d, q, e, w, s] = keys.map(|v| if v { 1. } else { 0. });
    let speed = FLIGHT_SPEED * if boost { BOOST } else { 1. };
    Vec3::new(d - a, e - q, w - s).normalize_or_zero() * (dt * speed)
}

const FOV: f32 = 34_f32.to_radians();
pub const NEAR: f32 = 0.6;
pub const FAR: f32 = 2600.;

#[derive(Clone, Copy)]
struct Flight {
    eye: Vec3,
    yaw: f32,
    pitch: f32,
}

#[derive(Clone, Copy)]
pub struct Orbit {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    home: f32,
    flight: Option<Flight>,
    city: bool,
    pub fitted: Option<Vec2>,
}

impl Orbit {
    pub fn frame(game: &Sandbox, extent: Vec2) -> Self {
        let (yaw, pitch) = match game.scene {
            Scene::Atrium => (0.58, 0.31),
            Scene::Span => (0.49, 0.27),
            Scene::Wall => (0.43, 0.23),
            Scene::District => (0.57, 0.34),
            Scene::Tower => (0.59, 0.16),
            Scene::Spire => (0.68, 0.19),
            Scene::Skybridges => (0.42, 0.22),
            Scene::Skyline => (0.40, 0.30),
            Scene::Aqueduct => (0.46, 0.23),
            Scene::Hangar => (0.56, 0.34),
            Scene::Rotunda => (0.39, 0.45),
            Scene::Balance => (0.57, 0.19),
        };
        Self::fit(game.dimensions(), extent, yaw, pitch)
    }
    pub fn table(layout: Arrangement, extent: Vec2) -> Self {
        let (yaw, pitch) = match layout {
            Arrangement::Spiral => (0.12, 0.81),
            Arrangement::Balance => (0.42, 0.26),
            Arrangement::Cascade => (0.37, 0.27),
            Arrangement::Ballast => (0.11, 0.22),
            Arrangement::Drop => (0.18, 0.16),
        };
        Self::fit(layout.dimensions(), extent, yaw, pitch)
    }
    pub fn city(extent: Vec2) -> Self {
        // Frame the tall foreground cluster without treating empty air
        // above the outskirts as part of the visible silhouette.
        let mut orbit = Self::fit(
            crate::city::SIZE * vec3(0.84, 0.86, 0.84),
            extent,
            0.52,
            0.31,
        );
        orbit.city = true;
        orbit
    }
    pub fn toggle_city(&mut self) {
        self.flight = if self.flight.is_some() {
            None
        } else {
            Some(Flight {
                eye: self.eye(),
                yaw: self.yaw,
                pitch: self.pitch,
            })
        }
    }
    pub fn fly_city(&mut self, move_by: Vec3, precision: bool, boost: bool) {
        let forward = -self.out();
        let right = forward.cross(Vec3::Y).normalize();
        if let Some(view) = &mut self.flight {
            let multiplier = if precision {
                0.65
            } else if boost {
                3.1
            } else {
                2.9
            };
            let delta = (right * move_by.x + Vec3::Y * move_by.y + forward * move_by.z)
                .clamp_length_max(move_by.length());
            view.eye = (view.eye + delta * multiplier)
                .clamp(vec3(-3500., 1., -3500.), vec3(3500., 2400., 3500.));
        }
    }

    fn fit(size: Vec3, extent: Vec2, yaw: f32, pitch: f32) -> Self {
        let aspect = extent.x / extent.y;
        let vertical = crate::ui::vertical_fit(extent.y);
        let focus = Vec3::Y * (size.y * 0.46);
        let mut orbit = Self {
            focus,
            yaw,
            pitch,
            distance: 1.,
            home: 1.,
            flight: None,
            city: false,
            fitted: Some(extent),
        };
        let out = orbit.out();
        let right = Vec3::Y.cross(out).normalize();
        let up = out.cross(right);
        let tan = (FOV / 2.).tan();
        let mut home: f32 = 0.;
        for x in [-0.5, 0.5] {
            for y in [0., 1.] {
                for z in [-0.5, 0.5] {
                    let p = vec3(x, y, z) * size - focus;
                    let fit_width = p.dot(right).abs() / (tan * aspect.max(0.25) * 0.85);
                    let fit_height = p.dot(up).abs() / (tan * vertical);
                    home = home.max(fit_width.max(fit_height) + p.dot(out));
                }
            }
        }
        orbit.distance = home;
        orbit.home = home;
        orbit
    }
    pub fn first_person(&self) -> bool {
        self.flight.is_some()
    }
    pub fn toggle(&mut self, game: &Sandbox) {
        if self.flight.is_some() {
            self.flight = None;
            return;
        }
        let dim = game.dimensions();
        let setback = (dim.y * 0.63).clamp(31., 128.);
        self.flight = Some(Flight {
            eye: vec3(0., 6., dim.z * 0.5 + setback),
            yaw: 0.,
            pitch: -((dim.y * 0.40 - 6.) / setback).atan().clamp(0.08, 0.58),
        });
    }
    pub fn fly(&mut self, move_by: Vec3, game: &Sandbox) {
        self.fly_with(move_by, |start, end| {
            game.contact(start, end, 0.8).is_some()
        });
    }
    pub fn fly_with(&mut self, move_by: Vec3, blocked: impl Fn(Vec3, Vec3) -> bool) {
        // The view ray is the forward axis, including pitch. Strafing
        // remains level, and the explicit lift keys stay world-vertical.
        let forward = -self.out();
        let Some(view) = &mut self.flight else { return };
        if move_by == Vec3::ZERO {
            return;
        }
        let right = forward.cross(Vec3::Y).normalize();
        // Near vertical, lift and forward can point the same way.
        // Keep the same speed limit instead of accelerating diagonally.
        let movement = (right * move_by.x + Vec3::Y * move_by.y + forward * move_by.z)
            .clamp_length_max(move_by.length());
        // Sweep camera clearance along each axis. Sliding along an occupied
        // surface remains possible without passing through it.
        for axis in 0..3 {
            let mut end = view.eye;
            end[axis] += movement[axis];
            // Keep the near plane above ground and the play area inside
            // the far plane. There is no gravity or return-to-ground force.
            end = end.clamp(vec3(-900., 0.8, -900.), vec3(900., 1200., 900.));
            if end == view.eye {
                continue;
            }
            if !blocked(view.eye, end) {
                view.eye = end;
            } else {
                // A boosted frame can span many blocks. Reach the clear side
                // of the surface rather than stopping a whole step short.
                for _ in 0..8 {
                    let mid = (view.eye + end) * 0.5;
                    if blocked(view.eye, mid) {
                        end = mid;
                    } else {
                        view.eye = mid;
                    }
                }
            }
        }
    }
    pub fn out(&self) -> Vec3 {
        let (yaw, pitch) = self
            .flight
            .map_or((self.yaw, self.pitch), |v| (v.yaw, v.pitch));
        let (s, c) = pitch.sin_cos();
        vec3(c * yaw.sin(), s, c * yaw.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.flight
            .map_or_else(|| self.focus + self.out() * self.distance, |view| view.eye)
    }
    fn fov(&self) -> f32 {
        if self.first_person() {
            67_f32.to_radians()
        } else {
            FOV
        }
    }
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let near = if self.first_person() { 0.12 } else { NEAR };
        Mat4::perspective_rh_gl(
            self.fov(),
            aspect.max(0.01),
            near,
            if self.city { 9200. } else { FAR },
        ) * Mat4::look_to_rh(self.eye(), -self.out(), Vec3::Y)
    }
    pub fn ray(&self, screen: Vec2, extent: Vec2) -> Vec3 {
        let ndc = (screen / extent * 2. - 1.) * vec2(1., -1.);
        let out = self.out();
        let right = Vec3::Y.cross(out).normalize();
        let up = out.cross(right);
        let tangent = (self.fov() / 2.).tan();
        (-out + (right * ndc.x * (extent.x / extent.y) + up * ndc.y) * tangent).normalize()
    }
    pub fn rotate(&mut self, delta: Vec2) {
        if let Some(view) = &mut self.flight {
            view.yaw = (view.yaw - delta.x * 0.0027).rem_euclid(std::f32::consts::TAU);
            view.pitch = (view.pitch + delta.y * 0.0027).clamp(-1.54, 1.54);
            return;
        }
        self.fitted = None;
        self.yaw = (self.yaw - delta.x * 0.006).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + delta.y * 0.006).clamp(0.015, 1.53);
    }
    pub fn pan(&mut self, delta: Vec2, viewport_height: f32) {
        self.fitted = None;
        let right = Vec3::Y.cross(self.out()).normalize();
        let up = self.out().cross(right);
        self.focus += (-right * delta.x + up * delta.y)
            * (2. * self.distance * (FOV / 2.).tan() / viewport_height);
        self.focus = self
            .focus
            .clamp(vec3(-160., 0., -160.), vec3(160., 350., 160.));
    }
    pub fn zoom(&mut self, ticks: f32) {
        self.fitted = None;
        self.distance = (self.distance * (-0.105 * ticks).exp())
            .clamp(8., (self.home * 2.4).min(1250.).max(self.home));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_and_boosted_flight_cover_the_same_distance_at_different_frame_rates() {
        let game = Sandbox::new(Scene::Wall);
        for (boost, distance) in [(false, 48.), (true, 156.)] {
            for hz in [10, 30, 60, 144] {
                let mut cam = Orbit::frame(&game, vec2(1280., 800.));
                cam.toggle(&game);
                let initial = cam.eye();
                let mut keys = [false; 6];
                keys[1] = true; // strafe right
                for _ in 0..hz {
                    cam.fly(travel(keys, 1. / hz as f32, boost), &game);
                }
                assert!(cam.eye().distance(initial + Vec3::X * distance) < 0.002);
                let end = cam.eye();
                cam.fly(travel([false; 6], 0.1, boost), &game);
                assert_eq!(cam.eye(), end);
                keys[4] = true;
                assert!((travel(keys, 1., boost).length() - distance).abs() < 0.0001);
            }
        }
        assert_eq!(travel([true; 6], 0.1, true), Vec3::ZERO);
    }

    #[test]
    fn boosted_flight_cannot_cross_a_wall_on_a_long_frame() {
        let game = Sandbox::with_detail(Scene::Wall, physics_destruction_sim::sim::Detail::Fine);
        let mut cam = Orbit::frame(&game, vec2(1280., 800.));
        cam.toggle(&game);
        cam.flight.as_mut().unwrap().pitch = 0.;
        let near = game
            .contact(cam.eye(), cam.eye() - Vec3::Z * 80., 0.8)
            .unwrap();
        let step = travel([false, false, false, false, true, false], 0.1, true);
        for _ in 0..8 {
            cam.fly(step, &game);
        }
        assert!(
            cam.eye().z >= near.z - 0.001 && cam.eye().distance(near) < 0.3,
            "eye={:?} coarse contact={near:?}",
            cam.eye()
        );
        assert!(game.contact(cam.eye(), cam.eye(), 0.8).is_none());
        assert!(game
            .contact(cam.eye(), cam.eye() - Vec3::Z * 0.07, 0.8)
            .is_some());
        cam.fly(Vec3::X * 4., &game);
        assert!(cam.eye().x > 3.99);
    }

    #[test]
    fn first_person_preserves_orbit_and_respects_solid_blocks() {
        let sim = Sandbox::new(Scene::Wall);
        let extent = vec2(1280., 800.);
        let mut view = Orbit::frame(&sim, extent);
        let orbit = view.eye();
        view.toggle(&sim);
        // A level approach must stop at the wall rather than flying over it.
        view.flight.as_mut().unwrap().pitch = 0.;
        let start = view.eye();
        view.fly(vec3(0., 0., 10.), &sim);
        assert!(view.eye().z < start.z - 9.);
        for _ in 0..80 {
            view.fly(vec3(0., 0., 1.), &sim);
        }
        assert!(view.eye().z >= 2.);
        let before = view.eye();
        view.rotate(vec2(190., -140.));
        assert!(view.eye() == before && view.ray(extent * 0.5, extent).x > 0.3);
        view.fly(vec3(1., 9., 0.), &sim);
        assert!(view.eye().y > before.y + 8.);
        view.toggle(&sim);
        assert_eq!(orbit, view.eye());
    }

    #[test]
    fn flight_follows_full_view_direction_and_hovers_when_released() {
        let mut sim = Sandbox::new(Scene::Wall);
        let extent = vec2(1280., 800.);
        let mut camera = Orbit::frame(&sim, extent);
        camera.toggle(&sim);
        camera.rotate(vec2(233., -240.));
        let start = camera.eye();
        let forward = camera.ray(extent * 0.5, extent);
        camera.fly(Vec3::Z * 7., &sim);
        let climbed = camera.eye();
        assert!(climbed.y > start.y + 3.);
        assert!((climbed - start - forward * 7.).length() < 0.0001);
        for _ in 0..180 {
            sim.advance();
            camera.fly(Vec3::ZERO, &sim);
        }
        assert_eq!(camera.eye(), climbed);
        camera.fly(-Vec3::Z * 7., &sim);
        assert!((camera.eye() - start).length() < 0.0001);
        camera.rotate(vec2(0., 560.));
        camera.fly(Vec3::Z * 5., &sim);
        let descended = camera.eye();
        assert!(descended.y < start.y - 0.5);
        camera.fly(Vec3::X * 7., &sim);
        assert_eq!(camera.eye().y, descended.y);
        let strafe = camera.eye() - descended;
        assert!(strafe.dot(camera.out()).abs() < 0.0001);
        assert!((strafe.length() - 7.).abs() < 0.0001);
        camera.fly(-Vec3::Y * 100., &sim);
        assert!((camera.eye().y - 0.8).abs() < 0.0001);
        camera.fly(Vec3::Y * 8., &sim);
        assert!((camera.eye().y - 8.8).abs() < 0.0001);
    }

    #[test]
    fn steep_flight_stays_speed_limited_and_can_clear_a_structure() {
        let sim = Sandbox::new(Scene::Wall);
        let mut camera = Orbit::frame(&sim, vec2(780., 440.));
        camera.toggle(&sim);
        camera.rotate(vec2(0., -900.));
        let start = camera.eye();
        camera.fly((Vec3::Y + Vec3::Z).normalize() * 5., &sim);
        assert!((camera.eye().distance(start) - 5.).abs() < 0.001);
        camera.fly(Vec3::Z * 40., &sim);
        assert!(camera.eye().y > sim.dimensions().y);
        camera.flight.as_mut().unwrap().pitch = 0.;
        camera.fly(Vec3::Z * 60., &sim);
        assert!(camera.eye().z < -1.);
    }

    #[test]
    fn screen_ray_round_trip() {
        let sim = Sandbox::new(Scene::Atrium);
        let extent = vec2(1440., 900.);
        let orbit = Orbit::frame(&sim, extent);
        for point in [vec2(278., 212.), extent * 0.5, vec2(1347., 677.)] {
            let ray = orbit.ray(point, extent);
            let ndc = orbit
                .view_proj(extent.x / extent.y)
                .project_point3(orbit.eye() + ray * 80.);
            let back = (ndc.truncate() * vec2(1., -1.) + 1.) * extent * 0.5;
            assert!(back.distance(point) < 0.2);
        }
    }

    #[test]
    fn framing_contains_full_preset() {
        for scene in Scene::ALL {
            let sim = Sandbox::new(scene);
            let size = sim.grid.dim.as_vec3();
            for extent in [
                vec2(780., 440.),
                vec2(1028., 749.),
                vec2(900., 1200.),
                vec2(1280., 800.),
                vec2(1920., 800.),
            ] {
                let aspect = extent.x / extent.y;
                let orbit = Orbit::frame(&sim, extent);
                for x in [-0.5, 0.5] {
                    for y in [0., 1.] {
                        for z in [-0.5, 0.5] {
                            let ndc = orbit.view_proj(aspect).project_point3(size * vec3(x, y, z));
                            assert!(
                                ndc.x.abs() <= 0.851
                                    && ndc.y.abs() <= crate::ui::vertical_fit(extent.y) + 0.001
                                    && ndc.z.abs() < 1.
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod city_camera_tests {
    use super::*;
    #[test]
    fn city_flight_respects_speed_mode_and_never_moves_the_saved_view() {
        let base = Orbit::city(vec2(1280., 800.));
        let mut moved = base;
        let eye = base.eye();
        let directions = [false, false, false, false, true, false];
        for (shift, ctrl, want) in [
            (false, true, 31.2),
            (false, false, 139.2),
            (true, false, 483.6),
        ] {
            moved.toggle_city();
            moved.fly_city(travel(directions, 1., shift), ctrl, shift);
            assert!(((moved.eye() - eye).length() - want).abs() < 0.001);
            moved.toggle_city();
            assert_eq!(moved.eye(), eye);
        }
    }
}
