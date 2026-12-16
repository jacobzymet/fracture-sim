//! Procedural destruction audio synthesizer and stereo mixer.
//! Synthesizes cannon launches, masonry impacts, burst pops, structural
//! collapses, falling air-rush, tumbling rubble avalanches and tabletop tile
//! clicks in pure Rust with zero external audio assets.
use glam::Vec3;
use physics_destruction_sim::sim::{Burst, MotionAudio, SoundEvent, SoundKind};
use std::f32::consts::{FRAC_PI_4, PI, TAU};

pub const SAMPLE_RATE: u32 = 44_100;
const INV_SR: f32 = 1. / SAMPLE_RATE as f32;
const MAX_VOICES: usize = 40;

#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub eye: Vec3,
    pub right: Vec3,
    pub forward: Vec3,
    pub ref_dist: f32,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            eye: Vec3::new(0., 20., 80.),
            right: Vec3::X,
            forward: -Vec3::Z,
            ref_dist: 80.,
        }
    }
}

#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }
    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// Uniform noise in `[-1, 1]`.
    #[inline]
    fn signed(&mut self) -> f32 {
        (self.next_u32() as f32 / (u32::MAX as f32 * 0.5)) - 1.
    }
    /// Uniform value in `[0, 1]`.
    #[inline]
    fn unit(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
}

/// Cytomic zero-delay-feedback state-variable filter (unconditionally stable
/// even under fast cutoff sweeps).
#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    fn process(&mut self, input: f32, cutoff: f32, q: f32) -> (f32, f32, f32) {
        let x = (PI * cutoff.clamp(22., 16_000.) * INV_SR).min(1.1);
        // Accurate small/mid-angle tan approximation without transcendental cost.
        let g = x * (1. + x * x * 0.3333);
        let k = 1. / q.max(0.5);
        let a1 = 1. / (1. + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2. * v1 - self.ic1;
        self.ic2 = 2. * v2 - self.ic2;
        (v2, v1, input - k * v1 - v2)
    }
}

#[inline]
fn stereo_gains(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1., 1.) + 1.) * FRAC_PI_4;
    (angle.cos(), angle.sin())
}

#[inline]
fn spatial(pos: Vec3, listener: Listener, close: bool) -> (f32, f32, f32, f32) {
    let delta = pos - listener.eye;
    let dist = delta.length();
    let dir = if dist > 1e-3 {
        delta / dist
    } else {
        listener.forward
    };
    let pan = dir.dot(listener.right).clamp(-1., 1.) * if close { 0.35 } else { 0.82 };
    let (l, r) = stereo_gains(pan);
    if close {
        return (l, r, 1., 0.);
    }
    let norm = dist / listener.ref_dist.max(20.);
    let atten = 1. / (1. + norm * norm * 0.42);
    let air_damp = (norm * 0.35).clamp(0., 0.72);
    (l, r, atten, air_damp)
}

#[derive(Clone, Copy)]
enum VoiceBody {
    Launch {
        size_norm: f32,
        speed: f32,
        burst_lvl: f32,
        phase: f32,
        spark_phase: f32,
        body_f: Svf,
        crack_f: Svf,
        whoosh_f: Svf,
    },
    Impact {
        intensity: f32,
        burst_lvl: f32,
        phase: f32,
        thud_f: Svf,
        crack_f: Svf,
        grit_f: Svf,
        cracks: [f32; 5],
        crack_hz: [f32; 5],
    },
    BurstPop {
        lvl: f32,
        phase: f32,
        blast_f: Svf,
        spark_f: Svf,
    },
    Collapse {
        scale: f32,
        phase1: f32,
        phase2: f32,
        rumble_f: Svf,
        crack_f: Svf,
        snaps: [f32; 6],
    },
    Split {
        scale: f32,
        phase: f32,
        m1: f32,
        m2: f32,
        f1: f32,
        f2: f32,
        crack_f: Svf,
    },
    BlockHit {
        intensity: f32,
        size: f32,
        tabletop: bool,
        p0: f32,
        p1: f32,
        p2: f32,
        f0: f32,
        sub_p: f32,
        noise_f: Svf,
    },
    BallHit {
        intensity: f32,
        radius: f32,
        sub_p: f32,
        m1: f32,
        m2: f32,
        f1: f32,
        f2: f32,
        thud_f: Svf,
    },
}

#[derive(Clone, Copy)]
struct Voice {
    priority: u8,
    delay: u32,
    t: f32,
    duration: f32,
    rate: f32,
    gain: f32,
    left: f32,
    right: f32,
    air_damp: f32,
    body: VoiceBody,
}

impl Voice {
    fn from_event(
        event: SoundEvent,
        listener: Listener,
        time_scale: f32,
        rng: &mut Rng,
        stagger: u32,
    ) -> Option<Self> {
        let rate = time_scale.clamp(0.1, 1.).powf(0.32).clamp(0.45, 1.);
        let detune = 0.88 + rng.unit() * 0.24;
        match event.kind {
            SoundKind::Launch {
                radius,
                speed,
                weight,
                burst,
            } => {
                let (left, right, _, _) = spatial(event.position, listener, true);
                let size_norm = ((radius - 0.65) / (5.5 - 0.65)).clamp(0., 1.);
                let weight_norm = ((weight - 0.25) / (4. - 0.25)).clamp(0., 1.);
                let heaviness = (size_norm * 0.6 + weight_norm * 0.4).clamp(0., 1.);
                let burst_lvl = burst as usize as f32;
                let gain = 0.62 + 0.24 * heaviness + 0.08 * speed.clamp(0.25, 2.) * 0.5;
                Some(Self {
                    priority: 4,
                    delay: 0,
                    t: 0.,
                    duration: 0.55 + 0.35 * heaviness,
                    rate,
                    gain,
                    left,
                    right,
                    air_damp: 0.,
                    body: VoiceBody::Launch {
                        size_norm: heaviness,
                        speed: speed.clamp(0.25, 2.),
                        burst_lvl,
                        phase: 0.,
                        spark_phase: 0.,
                        body_f: Svf::default(),
                        crack_f: Svf::default(),
                        whoosh_f: Svf::default(),
                    },
                })
            }
            SoundKind::Impact {
                intensity,
                broken,
                burst,
            } => {
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                if atten < 0.015 {
                    return None;
                }
                let scale = (intensity * 0.7 + (broken as f32).ln_1p() * 0.06).clamp(0.35, 1.4);
                let mut cracks = [0.; 5];
                let mut crack_hz = [0.; 5];
                for i in 0..5 {
                    cracks[i] = i as f32 * 0.018 + rng.unit() * 0.014;
                    crack_hz[i] = 1200. + rng.unit() * 2400.;
                }
                Some(Self {
                    priority: 4,
                    delay: 0,
                    t: 0.,
                    duration: 0.55 + 0.35 * scale.min(1.2),
                    rate,
                    gain: (0.65 + 0.28 * scale.min(1.2)) * atten,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::Impact {
                        intensity: scale,
                        burst_lvl: burst as usize as f32,
                        phase: 0.,
                        thud_f: Svf::default(),
                        crack_f: Svf::default(),
                        grit_f: Svf::default(),
                        cracks,
                        crack_hz,
                    },
                })
            }
            SoundKind::BurstPop { burst } => {
                if burst == Burst::Off {
                    return None;
                }
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                if atten < 0.015 {
                    return None;
                }
                let lvl = burst as usize as f32;
                Some(Self {
                    priority: 4,
                    delay: 0,
                    t: 0.,
                    duration: 0.45 + 0.24 * lvl,
                    rate,
                    gain: (0.48 + 0.16 * lvl) * atten,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::BurstPop {
                        lvl,
                        phase: 0.,
                        blast_f: Svf::default(),
                        spark_f: Svf::default(),
                    },
                })
            }
            SoundKind::Collapse { cells, height } => {
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                if atten < 0.015 {
                    return None;
                }
                let scale = ((cells as f32).ln_1p() / 10. + (height / 180.).clamp(0., 0.25))
                    .clamp(0.3, 1.3);
                let mut snaps = [0.; 6];
                for (i, slot) in snaps.iter_mut().enumerate() {
                    *slot = 0.04 + i as f32 * 0.085 + rng.unit() * 0.05;
                }
                Some(Self {
                    priority: 3,
                    delay: 0,
                    t: 0.,
                    duration: 0.95 + 1.15 * scale,
                    rate,
                    gain: (0.42 + 0.34 * scale.min(1.1)) * atten,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::Collapse {
                        scale,
                        phase1: 0.,
                        phase2: 0.,
                        rumble_f: Svf::default(),
                        crack_f: Svf::default(),
                        snaps,
                    },
                })
            }
            SoundKind::Split { volume } => {
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                if atten < 0.02 {
                    return None;
                }
                let scale = (volume.cbrt() / 4.).clamp(0.35, 1.2);
                let base = (480. / scale.powf(0.65)) * detune;
                Some(Self {
                    priority: 2,
                    delay: stagger,
                    t: 0.,
                    duration: 0.20 + 0.10 * scale,
                    rate,
                    gain: (0.30 + 0.16 * scale) * atten,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::Split {
                        scale,
                        phase: 0.,
                        m1: 0.,
                        m2: 0.,
                        f1: base,
                        f2: base * 1.71,
                        crack_f: Svf::default(),
                    },
                })
            }
            SoundKind::BlockHit {
                intensity,
                size,
                tabletop,
            } => {
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                let gain = (0.14 + 0.30 * intensity.clamp(0., 1.)) * atten;
                if gain < 0.008 {
                    return None;
                }
                let f0 = if tabletop {
                    (1150. / size.clamp(0.35, 4.).powf(0.62)) * detune
                } else {
                    (660. / size.clamp(0.45, 8.).powf(0.72)) * detune
                };
                let duration = if tabletop {
                    0.075 + 0.04 * size.clamp(0.35, 3.) * 0.33
                } else {
                    0.09 + 0.18 * (size / 6.).clamp(0., 1.)
                };
                Some(Self {
                    priority: if tabletop { 2 } else { 1 },
                    delay: stagger,
                    t: 0.,
                    duration,
                    rate,
                    gain,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::BlockHit {
                        intensity: intensity.clamp(0., 1.),
                        size: size.clamp(0.3, 12.),
                        tabletop,
                        p0: 0.,
                        p1: 0.,
                        p2: 0.,
                        f0,
                        sub_p: 0.,
                        noise_f: Svf::default(),
                    },
                })
            }
            SoundKind::BallHit { intensity, radius } => {
                let (left, right, atten, air_damp) = spatial(event.position, listener, false);
                let gain = (0.26 + 0.34 * intensity.clamp(0., 1.)) * atten;
                if gain < 0.01 {
                    return None;
                }
                let base = (440. / (radius / 2.6).clamp(0.3, 2.5).powf(0.65)) * detune;
                Some(Self {
                    priority: 3,
                    delay: 0,
                    t: 0.,
                    duration: 0.28 + 0.08 * (radius / 5.5).clamp(0., 1.),
                    rate,
                    gain,
                    left,
                    right,
                    air_damp,
                    body: VoiceBody::BallHit {
                        intensity: intensity.clamp(0., 1.),
                        radius,
                        sub_p: 0.,
                        m1: 0.,
                        m2: 0.,
                        f1: base,
                        f2: base * 1.69,
                        thud_f: Svf::default(),
                    },
                })
            }
        }
    }

    /// Remaining audible weight used when stealing a quiet tail voice.
    fn weight(&self) -> f32 {
        let progress = (self.t / self.duration).clamp(0., 1.);
        (self.priority as f32 * 0.6 + self.gain) * (1. - progress)
    }

    #[inline]
    fn sample(&mut self, rng: &mut Rng) -> Option<(f32, f32)> {
        if self.delay > 0 {
            self.delay -= 1;
            return Some((0., 0.));
        }
        if self.t >= self.duration {
            return None;
        }
        let dt = INV_SR * self.rate;
        let t = self.t;
        self.t += dt;
        let hf_scale = 1. - self.air_damp * 0.65;
        let n = rng.signed();
        let mono = match &mut self.body {
            VoiceBody::Launch {
                size_norm,
                speed,
                burst_lvl,
                phase,
                spark_phase,
                body_f,
                crack_f,
                whoosh_f,
            } => {
                let s = *size_norm;
                // 1. Sub-bass pressure punch with fast downward pitch sweep.
                let f_hi = 165. - 55. * s;
                let f_lo = 34. - 10. * s;
                let freq = f_lo + (f_hi - f_lo) * (-t / (0.052 + 0.036 * s)).exp();
                *phase = (*phase + TAU * freq * dt) % TAU;
                let atk = (t / 0.002).min(1.);
                let sub_env = atk * (-t / (0.085 + 0.085 * s)).exp();
                let sub = (phase.sin() * 1.45).tanh() * sub_env * 0.72;

                // 2. Crisp muzzle blast crack.
                let (_, crack_bp, _) = crack_f.process(n, 950. + 550. * *speed, 1.1);
                let crack = crack_bp * (t / 0.001).min(1.) * (-t / 0.026).exp() * 1.25;

                // 3. Cannon barrel resonance / low boom tail.
                let body_cut = 125. + (980. - 220. * s) * (-t / (0.09 + 0.07 * s)).exp();
                let (body_lp, _, _) = body_f.process(n, body_cut, 1.45);
                let body = body_lp * (t / 0.004).min(1.) * (-t / (0.12 + 0.11 * s)).exp() * 1.55;

                // 4. Air-rip whoosh immediately following muzzle exit.
                let wt = (t - 0.018).max(0.);
                let whoosh_env = (wt / 0.035).min(1.) * (-wt / (0.14 + 0.06 * *speed * 0.5)).exp();
                let whoosh_hz = 280. + (900. * *speed) * (-wt / 0.11).exp();
                let (_, whoosh_bp, _) = whoosh_f.process(n, whoosh_hz, 1.7);
                let whoosh = whoosh_bp * whoosh_env * 0.72;

                // 5. Subtle mechanical/charge accent when Burst is armed.
                let charge = if *burst_lvl > 0. {
                    let cf = 560. + 180. * *burst_lvl;
                    *spark_phase = (*spark_phase + TAU * cf * dt) % TAU;
                    let c_env = (-t / (0.022 + 0.008 * *burst_lvl)).exp();
                    (spark_phase.sin() * 0.25 + crack_bp * 0.35)
                        * c_env
                        * (0.18 + 0.08 * *burst_lvl)
                } else {
                    0.
                };

                (sub + crack + body + whoosh + charge) * 0.75
            }
            VoiceBody::Impact {
                intensity,
                burst_lvl,
                phase,
                thud_f,
                crack_f,
                grit_f,
                cracks,
                crack_hz,
            } => {
                let k = *intensity;
                // Heavy concussive masonry thud.
                let freq = 26. + 92. * (-t / 0.065).exp();
                *phase = (*phase + TAU * freq * dt) % TAU;
                let thud_env = (t / 0.002).min(1.) * (-t / (0.11 + 0.08 * k)).exp();
                let (sub_n, _, _) = thud_f.process(n, (230. + 140. * k) * hf_scale, 1.1);
                let thud = (phase.sin() * 1.35).tanh() * thud_env * 0.62
                    + sub_n * (-t / (0.13 + 0.09 * k)).exp() * 0.65;

                // Staggered stone-fracture snaps.
                let mut snap_env = 0.0_f32;
                let mut snap_hz = 1800.;
                for i in 0..5 {
                    let lt = t - cracks[i];
                    if (0. ..0.06).contains(&lt) {
                        let e = (-lt / 0.013).exp();
                        if e > snap_env {
                            snap_env = e;
                            snap_hz = crack_hz[i];
                        }
                    }
                }
                let (_, snap_bp, _) = crack_f.process(n, snap_hz * hf_scale, 2.0);
                let snaps = snap_bp * snap_env * (0.72 + 0.14 * *burst_lvl);

                // Debris spray & masonry grit tail.
                let (_, grit_bp, _) =
                    grit_f.process(n, (1150. * (-t / 0.28).exp() + 340.) * hf_scale, 0.9);
                let grit_env = (t / 0.012).min(1.) * (-t / (0.17 + 0.14 * k)).exp();
                let grit = grit_bp * grit_env * 0.45;

                (thud + snaps + grit) * 0.72
            }
            VoiceBody::BurstPop {
                lvl,
                phase,
                blast_f,
                spark_f,
            } => {
                let l = *lvl;
                let freq = 20. + (115. + 18. * l) * (-t / (0.055 + 0.035 * l)).exp();
                *phase = (*phase + TAU * freq * dt) % TAU;
                let sub = (phase.sin() * 1.8).tanh()
                    * (t / 0.0015).min(1.)
                    * (-t / (0.12 + 0.11 * l)).exp();

                let cut = (150. + 2200. * (-t / (0.07 + 0.05 * l)).exp()) * hf_scale;
                let (blast_lp, _, _) = blast_f.process(n, cut, 1.35);
                let blast = blast_lp * (t / 0.002).min(1.) * (-t / (0.11 + 0.10 * l)).exp();

                // Amber-fleck sparkle crackle tail.
                let (_, sp_bp, _) = spark_f.process(n, (2900. + 500. * l) * hf_scale, 2.2);
                let gate = if rng.unit() > 0.91 { 1. } else { 0.18 };
                let sparkle = sp_bp * gate * (t / 0.018).min(1.) * (-t / (0.09 + 0.08 * l)).exp();

                (sub * 0.62 + blast * 0.75 + sparkle * 0.34) * 0.78
            }
            VoiceBody::Collapse {
                scale,
                phase1,
                phase2,
                rumble_f,
                crack_f,
                snaps,
            } => {
                let sc = *scale;
                // Slow-building deep structural groan & shear rumble.
                let env = (t / 0.11).min(1.) * (-t / (0.55 + 0.65 * sc)).exp();
                let sag = 1. - 0.16 * (t / self.duration).min(1.);
                *phase1 = (*phase1 + TAU * (52. * sag) * dt) % TAU;
                *phase2 = (*phase2 + TAU * (81. * sag) * dt) % TAU;
                let groan = (phase1.sin() * 0.55 + phase2.sin() * 0.35) * env * 0.38;

                let cut = (70. + 150. * (-t / 0.85).exp()) * hf_scale;
                let (r_lp, _, _) = rumble_f.process(n, cut, 1.25);
                let rumble = r_lp * env * 2.1;

                // Tearing stone bonds across the collapsing section.
                let mut snap_env = 0.0_f32;
                for &s in snaps.iter() {
                    let lt = t - s;
                    if (0. ..0.055).contains(&lt) {
                        snap_env = snap_env.max((-lt / 0.014).exp());
                    }
                }
                let (_, s_bp, _) = crack_f.process(n, 1650. * hf_scale, 1.8);
                let tearing = s_bp * snap_env * 0.72;

                (groan + rumble + tearing) * 0.72
            }
            VoiceBody::Split {
                scale,
                phase,
                m1,
                m2,
                f1,
                f2,
                crack_f,
            } => {
                let freq = 52. + 105. * (-t / 0.032).exp();
                *phase = (*phase + TAU * freq * dt) % TAU;
                *m1 = (*m1 + TAU * *f1 * dt) % TAU;
                *m2 = (*m2 + TAU * *f2 * dt) % TAU;
                let thud = phase.sin() * (-t / (0.048 + 0.025 * *scale)).exp() * 0.42;
                let modes = (m1.sin() * 0.55 + m2.sin() * 0.32) * (-t / 0.028).exp() * 0.34;
                let (_, bp, _) = crack_f.process(n, 1900. * hf_scale, 1.6);
                let snap = bp * (-t / 0.017).exp() * 0.72;
                (thud + modes + snap) * 0.75
            }
            VoiceBody::BlockHit {
                intensity,
                size,
                tabletop,
                p0,
                p1,
                p2,
                f0,
                sub_p,
                noise_f,
            } => {
                let base = *f0;
                *p0 = (*p0 + TAU * base * dt) % TAU;
                *p1 = (*p1 + TAU * (base * 1.68) * dt) % TAU;
                *p2 = (*p2 + TAU * (base * 2.74) * dt) % TAU;
                if *tabletop {
                    // Crisp wooden/ceramic tile click.
                    let tau = 0.014 + 0.014 * (*size / 3.).clamp(0., 1.);
                    let m_env = (-t / tau).exp();
                    let modes = (p0.sin() * 0.55 + p1.sin() * 0.30 + p2.sin() * 0.16) * m_env;
                    let (_, click, _) = noise_f.process(n, (2200. * hf_scale).max(400.), 1.5);
                    let transient = click * (-t / 0.0045).exp() * 0.65;
                    (modes * 0.68 + transient) * (0.65 + 0.35 * *intensity)
                } else {
                    // Stone/concrete masonry chunk hit.
                    let big = ((*size - 1.5) / 4.5).clamp(0., 1.);
                    let m_tau = 0.018 + 0.040 * big;
                    let modes = (p0.sin() * 0.50 + p1.sin() * 0.28 + p2.sin() * 0.15)
                        * (-t / m_tau).exp()
                        * 0.45;
                    let n_hz = (1500. - 850. * big) * hf_scale;
                    let (_, crunch, _) = noise_f.process(n, n_hz, 1.15);
                    let grit = crunch * (-t / (0.016 + 0.042 * big)).exp() * 0.62;
                    let sub = if big > 0.05 {
                        let sf = 30. + 55. * (-t / 0.04).exp();
                        *sub_p = (*sub_p + TAU * sf * dt) % TAU;
                        sub_p.sin() * (-t / (0.055 + 0.07 * big)).exp() * big * 0.58
                    } else {
                        0.
                    };
                    (modes + grit + sub) * (0.65 + 0.35 * *intensity)
                }
            }
            VoiceBody::BallHit {
                intensity,
                radius,
                sub_p,
                m1,
                m2,
                f1,
                f2,
                thud_f,
            } => {
                let s = (*radius / 5.5).clamp(0.15, 1.);
                let sf = (32. - 6. * s) + 75. * (-t / 0.045).exp();
                *sub_p = (*sub_p + TAU * sf * dt) % TAU;
                *m1 = (*m1 + TAU * *f1 * dt) % TAU;
                *m2 = (*m2 + TAU * *f2 * dt) % TAU;
                let thud = (sub_p.sin() * 1.3).tanh() * (-t / (0.065 + 0.04 * s)).exp() * 0.62;
                let ring = (m1.sin() * 0.48 + m2.sin() * 0.28) * (-t / 0.065).exp() * 0.26;
                let (lp, _, _) = thud_f.process(n, 280. * hf_scale, 1.2);
                let dust = lp * (-t / 0.045).exp() * 0.48;
                (thud + ring + dust) * (0.6 + 0.4 * *intensity)
            }
        };
        let out = mono * self.gain;
        Some((out * self.left, out * self.right))
    }
}

/// Real-time stereo mixer combining discrete impact voices and continuous
/// falling / collapse / projectile-flight beds.
pub struct Mixer {
    voices: Vec<Voice>,
    listener: Listener,
    motion: MotionAudio,
    time_scale: f32,
    muted: bool,
    active_beds: bool,
    rng: Rng,
    // Smoothed continuous bed envelopes.
    fall_env: f32,
    rumble_env: f32,
    flight_env: f32,
    mute_gain: f32,
    lfo_phase: f32,
    // Filters for continuous beds.
    fall_bp: Svf,
    fall_lp: Svf,
    rumble_lp: Svf,
    gravel_bp: Svf,
    flight_bp: Svf,
    // Master DC blocker.
    dc_in: [f32; 2],
    dc_out: [f32; 2],
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            listener: Listener::default(),
            motion: MotionAudio::default(),
            time_scale: 1.,
            muted: false,
            active_beds: true,
            rng: Rng::new(0x51A7_E92D),
            fall_env: 0.,
            rumble_env: 0.,
            flight_env: 0.,
            mute_gain: 1.,
            lfo_phase: 0.,
            fall_bp: Svf::default(),
            fall_lp: Svf::default(),
            rumble_lp: Svf::default(),
            gravel_bp: Svf::default(),
            flight_bp: Svf::default(),
            dc_in: [0.; 2],
            dc_out: [0.; 2],
        }
    }

    pub fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    pub fn set_time_scale(&mut self, scale: f32) {
        self.time_scale = scale.clamp(0.1, 1.);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn set_motion(&mut self, motion: MotionAudio, active: bool) {
        self.motion = motion;
        self.active_beds = active;
    }

    pub fn silence_beds(&mut self) {
        self.motion = MotionAudio::default();
        self.active_beds = false;
    }

    pub fn push(&mut self, event: SoundEvent) {
        let stagger = match event.kind {
            SoundKind::BlockHit { .. } | SoundKind::Split { .. } => (self.rng.unit() * 380.) as u32,
            _ => 0,
        };
        let Some(voice) = Voice::from_event(
            event,
            self.listener,
            self.time_scale,
            &mut self.rng,
            stagger,
        ) else {
            return;
        };
        if self.voices.len() < MAX_VOICES {
            self.voices.push(voice);
            return;
        }
        // Replace the quietest lower-or-equal priority decaying tail.
        if let Some((idx, worst)) = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.priority <= voice.priority)
            .min_by(|(_, a), (_, b)| a.weight().total_cmp(&b.weight()))
        {
            if voice.weight() >= worst.weight() * 0.75 {
                self.voices[idx] = voice;
            }
        }
    }

    #[cfg(test)]
    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Render `frames` interleaved stereo `f32` samples (`out.len() == frames * 2`).
    pub fn render_f32(&mut self, out: &mut [f32]) {
        let (fall_target, rumble_target, flight_target) = if self.active_beds {
            let (_, _, atten, _) = spatial(self.motion.center, self.listener, false);
            let (_, _, f_atten, _) = spatial(self.motion.flight_pos, self.listener, false);
            (
                self.motion.falling * atten,
                self.motion.rumble * atten,
                self.motion.flight * f_atten,
            )
        } else {
            (0., 0., 0.)
        };
        let (bed_l, bed_r, _, bed_damp) = spatial(self.motion.center, self.listener, false);
        let (fl_l, fl_r, _, _) = spatial(self.motion.flight_pos, self.listener, false);
        let mute_target = if self.muted { 0. } else { 1. };
        let pitch = self.time_scale.powf(0.32).clamp(0.45, 1.);

        for frame in out.as_chunks_mut::<2>().0 {
            let mut l = 0.0_f32;
            let mut r = 0.0_f32;

            // Mix active one-shot voices.
            let mut i = 0;
            while i < self.voices.len() {
                if let Some((vl, vr)) = self.voices[i].sample(&mut self.rng) {
                    l += vl;
                    r += vr;
                    i += 1;
                } else {
                    self.voices.swap_remove(i);
                }
            }

            // Smooth continuous bed envelopes (click-free attack & release).
            let fall_a = if fall_target > self.fall_env {
                0.00035
            } else {
                0.00011
            };
            self.fall_env += (fall_target - self.fall_env) * fall_a;

            let rumb_a = if rumble_target > self.rumble_env {
                0.0008
            } else {
                0.00008
            };
            self.rumble_env += (rumble_target - self.rumble_env) * rumb_a;

            let fl_a = if flight_target > self.flight_env {
                0.0016
            } else {
                0.00035
            };
            self.flight_env += (flight_target - self.flight_env) * fl_a;

            self.mute_gain += (mute_target - self.mute_gain) * 0.0025;

            // Continuous falling air-rush bed.
            if self.fall_env > 0.002 {
                let n = self.rng.signed();
                let hz = (210. + 460. * self.fall_env) * pitch * (1. - bed_damp * 0.5);
                let (_, bp, _) = self.fall_bp.process(n, hz, 0.85);
                let (lp, _, _) = self.fall_lp.process(n, 95. * pitch, 0.9);
                let sig = (bp * 0.65 + lp * 0.55) * self.fall_env;
                l += sig * (0.35 + 0.65 * bed_l);
                r += sig * (0.35 + 0.65 * bed_r);
            }

            // Continuous collapse / rubble avalanche bed.
            if self.rumble_env > 0.002 {
                self.lfo_phase = (self.lfo_phase + TAU * (4.8 * pitch) * INV_SR) % TAU;
                let roll = 0.82 + 0.18 * self.lfo_phase.sin();
                let n = self.rng.signed();
                let cut = (115. + 140. * self.rumble_env) * pitch * (1. - bed_damp * 0.45);
                let (roar, _, _) = self.rumble_lp.process(n, cut, 1.15);
                let (_, gravel, _) = self.gravel_bp.process(
                    n,
                    (1350. * pitch * (1. - bed_damp * 0.55)).max(300.),
                    1.5,
                );
                let crackle = if self.rng.unit() > 0.96 - 0.06 * self.rumble_env {
                    1.
                } else {
                    0.15
                };
                let sig = (roar * 1.15 * roll + gravel * crackle * 0.42) * self.rumble_env;
                l += sig * (0.30 + 0.70 * bed_l);
                r += sig * (0.30 + 0.70 * bed_r);
            }

            // Fast cannonball in-flight wind whoosh.
            if self.flight_env > 0.003 {
                let n = self.rng.signed();
                let (_, bp, _) =
                    self.flight_bp
                        .process(n, (360. + 540. * self.flight_env) * pitch, 1.65);
                let sig = bp * self.flight_env * 0.46;
                l += sig * fl_l;
                r += sig * fl_r;
            }

            // Master DC blocker + smooth soft-limiter + mute fade.
            let samples = [l, r];
            for ch in 0..2 {
                let x = samples[ch];
                let dc = x - self.dc_in[ch] + 0.997 * self.dc_out[ch];
                self.dc_in[ch] = x;
                self.dc_out[ch] = dc;
                let limited = (dc * 0.85).tanh() * self.mute_gain;
                frame[ch] = limited.clamp(-1., 1.);
            }
        }
    }

    /// Render interleaved stereo `i16` PCM frames (`out.len() == frames * 2`).
    pub fn render_i16(&mut self, out: &mut [i16], scratch: &mut [f32]) {
        debug_assert_eq!(out.len(), scratch.len());
        self.render_f32(scratch);
        for (dst, &src) in out.iter_mut().zip(scratch.iter()) {
            *dst = (src * 32_767.).round().clamp(-32_768., 32_767.) as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(buf: &[f32]) -> f32 {
        let sum: f32 = buf.iter().map(|&x| x * x).sum();
        (sum / buf.len().max(1) as f32).sqrt()
    }

    #[test]
    fn every_sound_kind_renders_finite_bounded_audible_pcm() {
        let cases = [
            SoundKind::Launch {
                radius: 2.6,
                speed: 1.,
                weight: 1.,
                burst: Burst::Off,
            },
            SoundKind::Launch {
                radius: 5.5,
                speed: 2.,
                weight: 4.,
                burst: Burst::Three,
            },
            SoundKind::Impact {
                intensity: 1.1,
                broken: 420,
                burst: Burst::Off,
            },
            SoundKind::BurstPop {
                burst: Burst::Three,
            },
            SoundKind::Collapse {
                cells: 2400,
                height: 45.,
            },
            SoundKind::Split { volume: 18. },
            SoundKind::BlockHit {
                intensity: 0.75,
                size: 2.5,
                tabletop: false,
            },
            SoundKind::BlockHit {
                intensity: 0.65,
                size: 1.1,
                tabletop: true,
            },
            SoundKind::BallHit {
                intensity: 0.8,
                radius: 3.,
            },
        ];
        for kind in cases {
            let mut mixer = Mixer::new();
            mixer.push(SoundEvent {
                position: Vec3::new(5., 15., 10.),
                kind,
            });
            let mut buf = vec![0.; 8192 * 2];
            mixer.render_f32(&mut buf);
            assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.));
            assert!(rms(&buf) > 0.005, "too quiet for {kind:?}: {}", rms(&buf));
        }
    }

    #[test]
    fn stereo_panning_and_distance_attenuation_follow_listener() {
        let listener = Listener {
            eye: Vec3::ZERO,
            right: Vec3::X,
            forward: -Vec3::Z,
            ref_dist: 50.,
        };
        let mut right_mix = Mixer::new();
        right_mix.set_listener(listener);
        right_mix.push(SoundEvent {
            position: Vec3::new(40., 0., -5.),
            kind: SoundKind::Impact {
                intensity: 1.,
                broken: 200,
                burst: Burst::Off,
            },
        });
        let mut buf = vec![0.; 4096 * 2];
        right_mix.render_f32(&mut buf);
        let l_rms = rms(&buf.iter().step_by(2).copied().collect::<Vec<_>>());
        let r_rms = rms(&buf.iter().skip(1).step_by(2).copied().collect::<Vec<_>>());
        assert!(
            r_rms > l_rms * 2.,
            "expected right-panned: L={l_rms} R={r_rms}"
        );

        let mut far_mix = Mixer::new();
        far_mix.set_listener(listener);
        far_mix.push(SoundEvent {
            position: Vec3::new(0., 0., -250.),
            kind: SoundKind::Impact {
                intensity: 1.,
                broken: 200,
                burst: Burst::Off,
            },
        });
        let mut far_buf = vec![0.; 4096 * 2];
        far_mix.render_f32(&mut far_buf);
        assert!(rms(&far_buf) < rms(&buf) * 0.45);
    }

    #[test]
    fn continuous_falling_and_rumble_beds_swell_and_fade_to_silence() {
        let mut mixer = Mixer::new();
        mixer.set_motion(
            MotionAudio {
                falling: 0.85,
                rumble: 0.9,
                center: Vec3::new(0., 20., 0.),
                flight: 0.6,
                flight_pos: Vec3::new(0., 25., 10.),
            },
            true,
        );
        let mut active = vec![0.; 16_384 * 2];
        mixer.render_f32(&mut active);
        assert!(rms(&active) > 0.015, "beds too quiet: {}", rms(&active));

        mixer.silence_beds();
        let mut tail = vec![0.; 65_536 * 2];
        mixer.render_f32(&mut tail);
        let end = rms(&tail[tail.len() - 4096..]);
        assert!(end < 0.0005, "beds did not decay cleanly: {end}");
    }

    #[test]
    fn polyphony_cap_and_mute_stay_bounded_under_heavy_collapse() {
        let mut mixer = Mixer::new();
        for i in 0..200 {
            mixer.push(SoundEvent {
                position: Vec3::new((i % 10) as f32, 10., 0.),
                kind: SoundKind::BlockHit {
                    intensity: 0.9,
                    size: 2.,
                    tabletop: false,
                },
            });
        }
        assert!(mixer.active_voices() <= MAX_VOICES);
        let mut buf = vec![0.; 4096 * 2];
        mixer.render_f32(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.));

        mixer.set_muted(true);
        let mut muted = vec![0.; 16_384 * 2];
        mixer.render_f32(&mut muted);
        assert!(rms(&muted[muted.len() - 2048..]) < 0.0002);
    }
}
