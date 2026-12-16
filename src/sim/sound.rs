//! Hardware-independent sound events and continuous motion metrics emitted by
//! the physics simulations. Keeping audio cues as plain data lets tests,
//! headless benchmarks, instant replay and the live synthesizer share one
//! source of truth without touching audio devices inside simulation code.
use super::Burst;
use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundKind {
    /// Cannon firing a sphere.
    Launch {
        radius: f32,
        speed: f32,
        weight: f32,
        burst: Burst,
    },
    /// Primary fracture where a sphere shatters anchored blocks.
    Impact {
        intensity: f32,
        broken: usize,
        burst: Burst,
    },
    /// Stylized Burst 1/2/3 pop on contact with blocks, debris or the floor.
    BurstPop { burst: Burst },
    /// A large unsupported section shearing loose and starting to collapse.
    Collapse { cells: usize, height: f32 },
    /// A falling panel cracking in half on landing.
    Split { volume: f32 },
    /// Loose debris or a tabletop tile striking the floor, a wall or another block.
    BlockHit {
        intensity: f32,
        size: f32,
        tabletop: bool,
    },
    /// A solid cannonball bouncing or thudding after its initial hit.
    BallHit { intensity: f32, radius: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundEvent {
    pub position: Vec3,
    pub kind: SoundKind,
}

/// Per-tick continuous motion summary driving falling air-rush, tumbling
/// collapse rumble and fast-sphere flight whoosh beds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionAudio {
    /// Normalized 0..1 intensity of airborne descending debris.
    pub falling: f32,
    /// Normalized 0..1 aggregate collision / avalanche intensity this tick.
    pub rumble: f32,
    /// Weighted world center of active falling/tumbling debris.
    pub center: Vec3,
    /// Normalized 0..1 speed of the fastest airborne sphere.
    pub flight: f32,
    /// World position of that flying sphere.
    pub flight_pos: Vec3,
}
