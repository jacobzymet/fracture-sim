use glam::{vec2, vec3, Mat4, Vec2, Vec3};
use physics_destruction_sim::{grid::Scene, sim::Sandbox};

const FOV: f32 = 34_f32.to_radians();
pub const NEAR: f32 = 0.6;
pub const FAR: f32 = 1800.;

#[derive(Clone, Copy)]
pub struct Orbit {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    home: f32,
}

impl Orbit {
    pub fn frame(game: &Sandbox, aspect: f32) -> Self {
        let size = game.grid.dim.as_vec3();
        let (yaw, pitch) = match game.scene {
            Scene::Atrium => (0.58, 0.31),
            Scene::Span => (0.49, 0.27),
            Scene::Wall => (0.43, 0.23),
            Scene::District => (0.57, 0.34),
        };
        let focus = Vec3::Y * (size.y * 0.46);
        let mut orbit = Self {
            focus,
            yaw,
            pitch,
            distance: 1.,
            home: 1.,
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
                    let fit_height = p.dot(up).abs() / (tan * 0.76);
                    home = home.max(fit_width.max(fit_height) + p.dot(out));
                }
            }
        }
        orbit.distance = home;
        orbit.home = home;
        orbit
    }
    pub fn out(&self) -> Vec3 {
        let (s, c) = self.pitch.sin_cos();
        vec3(c * self.yaw.sin(), s, c * self.yaw.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.focus + self.out() * self.distance
    }
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(FOV, aspect.max(0.01), NEAR, FAR)
            * Mat4::look_at_rh(self.eye(), self.focus, Vec3::Y)
    }
    pub fn ray(&self, screen: Vec2, extent: Vec2) -> Vec3 {
        let ndc = (screen / extent * 2. - 1.) * vec2(1., -1.);
        let point = self
            .view_proj(extent.x / extent.y)
            .inverse()
            .project_point3(ndc.extend(0.));
        (point - self.eye()).normalize()
    }
    pub fn rotate(&mut self, delta: Vec2) {
        self.yaw = (self.yaw - delta.x * 0.006).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + delta.y * 0.006).clamp(0.015, 1.53);
    }
    pub fn pan(&mut self, delta: Vec2, viewport_height: f32) {
        let right = Vec3::Y.cross(self.out()).normalize();
        let up = self.out().cross(right);
        self.focus += (-right * delta.x + up * delta.y)
            * (2. * self.distance * (FOV / 2.).tan() / viewport_height);
        self.focus = self
            .focus
            .clamp(vec3(-160., 0., -160.), vec3(160., 140., 160.));
    }
    pub fn zoom(&mut self, ticks: f32) {
        self.distance =
            (self.distance * (-0.105 * ticks).exp()).clamp(8., (self.home * 2.4).min(390.));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_ray_round_trip() {
        let sim = Sandbox::new(Scene::Atrium);
        let extent = vec2(1440., 900.);
        let orbit = Orbit::frame(&sim, extent.x / extent.y);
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
            for aspect in [0.75, 1.6, 2.4] {
                let orbit = Orbit::frame(&sim, aspect);
                for x in [-0.5, 0.5] {
                    for y in [0., 1.] {
                        for z in [-0.5, 0.5] {
                            let ndc = orbit.view_proj(aspect).project_point3(size * vec3(x, y, z));
                            assert!(ndc.x.abs() <= 0.851 && ndc.y.abs() <= 0.761);
                        }
                    }
                }
            }
        }
    }
}
