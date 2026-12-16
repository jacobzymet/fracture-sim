//! Procedural desktop audio engine: spatialized cannon launches, masonry
//! impacts, burst pops, falling air-rush, collapse rumble and tabletop clicks.
mod output;
pub mod synth;

use crate::camera::Orbit;
use glam::Vec3;
use physics_destruction_sim::sim::{MotionAudio, SoundEvent};
use std::sync::{Arc, Mutex};
use synth::{Listener, Mixer};

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    _output: Option<output::Output>,
    muted: bool,
}

impl Audio {
    /// Start native audio output if a playback device is available.
    pub fn new() -> Self {
        let mixer = Arc::new(Mutex::new(Mixer::new()));
        let _output = output::Output::start(Arc::clone(&mixer));
        Self {
            mixer,
            _output,
            muted: false,
        }
    }

    /// Headless / screenshot instance that never opens an OS audio device.
    pub fn silent() -> Self {
        Self {
            mixer: Arc::new(Mutex::new(Mixer::new())),
            _output: None,
            muted: true,
        }
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_muted(muted);
        }
    }

    pub fn toggle_mute(&mut self) -> bool {
        self.set_muted(!self.muted);
        self.muted
    }

    /// Update 3D listener pose, slow-motion time scale and continuous beds.
    pub fn sync(
        &self,
        camera: &Orbit,
        scene_span: f32,
        time_scale: f32,
        motion: MotionAudio,
        active: bool,
    ) {
        let out = camera.out();
        let right = Vec3::Y.cross(out).normalize_or_zero();
        let ref_dist = if camera.first_person() {
            45.
        } else {
            camera.distance.max(scene_span * 0.65).clamp(40., 420.)
        };
        let listener = Listener {
            eye: camera.eye(),
            right: if right.length_squared() > 0.5 {
                right
            } else {
                Vec3::X
            },
            forward: -out,
            ref_dist,
        };
        if let Ok(mut guard) = self.mixer.lock() {
            guard.set_listener(listener);
            guard.set_time_scale(time_scale);
            guard.set_motion(motion, active);
        }
    }

    pub fn silence_beds(&self) {
        if let Ok(mut guard) = self.mixer.lock() {
            guard.silence_beds();
        }
    }

    pub fn play(&self, events: impl IntoIterator<Item = SoundEvent>) {
        let mut iter = events.into_iter().peekable();
        if iter.peek().is_none() {
            return;
        }
        if let Ok(mut guard) = self.mixer.lock() {
            for event in iter {
                guard.push(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use physics_destruction_sim::sim::{Burst, SoundKind};

    #[test]
    fn native_output_opens_and_closes_cleanly() {
        let mut audio = Audio::new();
        audio.set_muted(true);
        audio.play([SoundEvent {
            position: Vec3::ZERO,
            kind: SoundKind::Launch {
                radius: 2.6,
                speed: 1.,
                weight: 1.,
                burst: Burst::Off,
            },
        }]);
        std::thread::sleep(std::time::Duration::from_millis(30));
        drop(audio);
    }
}
