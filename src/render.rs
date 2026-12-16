//! Native OpenGL renderer, shared across Apple and Windows desktop builds.
//! Anchored masonry is uploaded once per fracture, not once per frame.
use crate::{camera::Orbit, replay::Sample};
use glam::{vec3, Mat4, Quat, Vec3};
use miniquad::*;
use physics_destruction_sim::{
    grid::noise,
    sim::{
        gravity::{Arrangement, Table},
        Sandbox, Stats, MAX_RUBBLE,
    },
};
use std::io::{BufWriter, Write};

const SHADOW: u32 = 2048;
const VERTEX: &str = include_str!("shaders/block.vert");
const FRAGMENT: &str = include_str!("shaders/block.frag");
const SKY_VERT: &str = include_str!("shaders/sky.vert");
const SKY_FRAG: &str = include_str!("shaders/sky.frag");
const DUST_VERT: &str = include_str!("shaders/dust.vert");
const DUST_FRAG: &str = include_str!("shaders/dust.frag");
const MAX_DUST: usize = 384;

#[derive(Clone, Copy)]
#[repr(C)]
struct DustInstance {
    sphere: [f32; 4],
    meta: [f32; 4],
}

#[repr(C)]
struct SkyUniforms {
    inv_view_proj: [f32; 16],
    eye: [f32; 4],
    sun: [f32; 4],
}

#[repr(C)]
struct DustUniforms {
    view_proj: [f32; 16],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_fwd: [f32; 4],
    eye: [f32; 4],
    lot: [f32; 4],
    sun: [f32; 4],
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Vertex {
    point: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Instance {
    placement: [f32; 4],
    size: [f32; 4],
    rotation: [f32; 4],
}

impl Instance {
    pub fn intersects(self, lo: Vec3, hi: Vec3) -> bool {
        let center = Vec3::from_slice(&self.placement);
        let half = Vec3::from_slice(&self.size) * 0.5;
        (center + half).cmpge(lo).all() && (center - half).cmple(hi).all()
    }
    fn blend(self, next: Self, t: f32) -> Self {
        if t == 0. {
            return self;
        }
        let p = Vec3::from_slice(&self.placement).lerp(Vec3::from_slice(&next.placement), t);
        let q = Quat::from_array(self.rotation).lerp(Quat::from_array(next.rotation), t);
        Self {
            placement: p.extend(self.placement[3]).to_array(),
            rotation: q.to_array(),
            size: self.size,
        }
    }

    fn new(center: Vec3, size: Vec3, rotation: Quat, kind: f32, shade: f32) -> Self {
        Self {
            placement: center.extend(kind).to_array(),
            size: size.extend(shade).to_array(),
            rotation: rotation.to_array(),
        }
    }
}

fn cube() -> (Vec<Vertex>, Vec<u16>) {
    let mut v = vec![];
    let mut idx = vec![];
    for (u, w) in [
        (Vec3::X, Vec3::Y),
        (-Vec3::X, Vec3::Y),
        (Vec3::Y, Vec3::Z),
        (-Vec3::Y, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (-Vec3::Z, Vec3::X),
    ] {
        let n = u.cross(w);
        let base = v.len() as u16;
        for [x, y] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
            let p = 0.5 * n + (x - 0.5) * u + (y - 0.5) * w;
            v.push(Vertex {
                point: p.to_array(),
                normal: n.to_array(),
                uv: [x, y],
            });
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (v, idx)
}

// Keep each triangle comfortably inside the clipping range of Apple's
// software rasterizer. One screen-spanning triangle can be clipped away
// when its vertices sit on different sides of the camera's far plane.
fn ground_tile() -> (Vec<Vertex>, Vec<u16>) {
    let points = [
        [-0.5, 0., -0.5],
        [-0.5, 0., 0.5],
        [0.5, 0., 0.5],
        [0.5, 0., -0.5],
    ];
    let vertices = points
        .into_iter()
        .map(|point| Vertex {
            point,
            normal: [0., 1., 0.],
            uv: [0., 0.],
        })
        .collect();
    (vertices, vec![0, 1, 2, 0, 2, 3])
}

fn sphere() -> (Vec<Vertex>, Vec<u16>) {
    const BANDS: u16 = 20;
    const SLICES: u16 = 32;
    let mut vertices = vec![];
    let mut idx = vec![];
    for i in 0..=BANDS {
        let (s, c) = (std::f32::consts::PI * i as f32 / BANDS as f32).sin_cos();
        for j in 0..SLICES {
            let (sz, cx) = (std::f32::consts::TAU * j as f32 / SLICES as f32).sin_cos();
            let n = vec3(cx * s, c, sz * s);
            vertices.push(Vertex {
                point: (n * 0.5).to_array(),
                normal: n.to_array(),
                uv: [0., 0.],
            });
            if i < BANDS {
                let a = i * SLICES + j;
                let b = i * SLICES + (j + 1) % SLICES;
                idx.extend([a, b, b + SLICES, a, b + SLICES, a + SLICES]);
            }
        }
    }
    (vertices, idx)
}

struct Batch {
    instances: Vec<Instance>,
    capacity: usize,
    elements: i32,
    bindings: Bindings,
    depth: Bindings,
}

impl Batch {
    fn new(
        ctx: &mut Context,
        shape: (Vec<Vertex>, Vec<u16>),
        shadow: TextureId,
        capacity: usize,
    ) -> Self {
        let (v, i) = shape;
        let mesh = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&v),
        );
        let index = ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&i),
        );
        let stream = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<Instance>(capacity),
        );
        let depth = Bindings {
            vertex_buffers: vec![mesh, stream],
            index_buffer: index,
            images: vec![],
        };
        let mut bindings = depth.clone();
        bindings.images.push(shadow);
        Self {
            instances: Vec::with_capacity(capacity),
            capacity,
            elements: i.len() as i32,
            bindings,
            depth,
        }
    }

    fn upload(&mut self, ctx: &mut Context) {
        if self.instances.is_empty() {
            return;
        }
        if self.instances.len() > self.capacity {
            ctx.delete_buffer(self.bindings.vertex_buffers[1]);
            self.capacity = self.instances.len().next_power_of_two();
            let v = ctx.new_buffer(
                BufferType::VertexBuffer,
                BufferUsage::Stream,
                BufferSource::empty::<Instance>(self.capacity),
            );
            self.bindings.vertex_buffers[1] = v;
            self.depth.vertex_buffers[1] = v;
        }
        ctx.buffer_update(
            self.bindings.vertex_buffers[1],
            BufferSource::slice(&self.instances),
        );
    }

    fn draw(&self, ctx: &mut Context, depth_only: bool) {
        if !self.instances.is_empty() {
            ctx.apply_bindings(if depth_only {
                &self.depth
            } else {
                &self.bindings
            });
            ctx.draw(0, self.elements, self.instances.len() as i32);
        }
    }
}

fn make_pipeline(ctx: &mut Context, shadow: bool) -> Pipeline {
    let mut uniforms = vec![UniformDesc::new("ViewProj", UniformType::Mat4)];
    let mut images = Vec::new();
    if !shadow {
        uniforms.push(UniformDesc::new("LightProj", UniformType::Mat4));
        uniforms.push(UniformDesc::new("Eye", UniformType::Float4));
        uniforms.push(UniformDesc::new("Lot", UniformType::Float4));
        uniforms.push(UniformDesc::new("Sun", UniformType::Float4));
        images.push("SunDepth".to_owned());
    }
    let shader = ctx
        .new_shader(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: if shadow {
                    "#version 150\nvoid main() {}"
                } else {
                    FRAGMENT
                },
            },
            ShaderMeta {
                uniforms: UniformBlockLayout { uniforms },
                images,
            },
        )
        .expect("desktop block shaders");
    ctx.new_pipeline(
        &[
            BufferLayout {
                stride: std::mem::size_of::<Vertex>() as i32,
                ..Default::default()
            },
            BufferLayout {
                step_func: VertexStep::PerInstance,
                stride: std::mem::size_of::<Instance>() as i32,
                ..Default::default()
            },
        ],
        &[
            VertexAttribute::new("Position", VertexFormat::Float3),
            VertexAttribute::new("Normal", VertexFormat::Float3),
            VertexAttribute::new("Face", VertexFormat::Float2),
            VertexAttribute::with_buffer("Placement", VertexFormat::Float4, 1),
            VertexAttribute::with_buffer("Size", VertexFormat::Float4, 1),
            VertexAttribute::with_buffer("Rotation", VertexFormat::Float4, 1),
        ],
        shader,
        PipelineParams {
            depth_write: true,
            depth_test: Comparison::LessOrEqual,
            color_write: (!shadow, !shadow, !shadow, !shadow),
            cull_face: if shadow {
                CullFace::Front
            } else {
                CullFace::Back
            },
            ..Default::default()
        },
    )
}

fn make_sky_pipeline(ctx: &mut Context) -> (Pipeline, Bindings) {
    let shader = ctx
        .new_shader(
            ShaderSource::Glsl {
                vertex: SKY_VERT,
                fragment: SKY_FRAG,
            },
            ShaderMeta {
                uniforms: UniformBlockLayout {
                    uniforms: vec![
                        UniformDesc::new("InvViewProj", UniformType::Mat4),
                        UniformDesc::new("Eye", UniformType::Float4),
                        UniformDesc::new("Sun", UniformType::Float4),
                    ],
                },
                images: vec![],
            },
        )
        .expect("desktop sky shaders");
    let pipeline = ctx.new_pipeline(
        &[BufferLayout {
            stride: 8,
            ..Default::default()
        }],
        &[VertexAttribute::new("Corner", VertexFormat::Float2)],
        shader,
        PipelineParams {
            depth_write: false,
            depth_test: Comparison::Always,
            cull_face: CullFace::Nothing,
            ..Default::default()
        },
    );
    let verts: [[f32; 2]; 3] = [[-1., -1.], [3., -1.], [-1., 3.]];
    let idx: [u16; 3] = [0, 1, 2];
    let bindings = Bindings {
        vertex_buffers: vec![ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&verts),
        )],
        index_buffer: ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&idx),
        ),
        images: vec![],
    };
    (pipeline, bindings)
}

fn make_dust_pipeline(ctx: &mut Context) -> (Pipeline, Bindings) {
    let shader = ctx
        .new_shader(
            ShaderSource::Glsl {
                vertex: DUST_VERT,
                fragment: DUST_FRAG,
            },
            ShaderMeta {
                uniforms: UniformBlockLayout {
                    uniforms: vec![
                        UniformDesc::new("ViewProj", UniformType::Mat4),
                        UniformDesc::new("CamRight", UniformType::Float4),
                        UniformDesc::new("CamUp", UniformType::Float4),
                        UniformDesc::new("CamFwd", UniformType::Float4),
                        UniformDesc::new("Eye", UniformType::Float4),
                        UniformDesc::new("Lot", UniformType::Float4),
                        UniformDesc::new("Sun", UniformType::Float4),
                    ],
                },
                images: vec![],
            },
        )
        .expect("desktop dust shaders");
    let pipeline = ctx.new_pipeline(
        &[
            BufferLayout {
                stride: 8,
                ..Default::default()
            },
            BufferLayout {
                step_func: VertexStep::PerInstance,
                stride: std::mem::size_of::<DustInstance>() as i32,
                ..Default::default()
            },
        ],
        &[
            VertexAttribute::new("Corner", VertexFormat::Float2),
            VertexAttribute::with_buffer("Sphere", VertexFormat::Float4, 1),
            VertexAttribute::with_buffer("Meta", VertexFormat::Float4, 1),
        ],
        shader,
        PipelineParams {
            depth_write: false,
            depth_test: Comparison::LessOrEqual,
            cull_face: CullFace::Nothing,
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::Value(BlendValue::SourceAlpha),
                BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
            )),
            ..Default::default()
        },
    );
    let quad: [[f32; 2]; 4] = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
    let idx: [u16; 6] = [0, 1, 2, 0, 2, 3];
    let bindings = Bindings {
        vertex_buffers: vec![
            ctx.new_buffer(
                BufferType::VertexBuffer,
                BufferUsage::Immutable,
                BufferSource::slice(&quad),
            ),
            ctx.new_buffer(
                BufferType::VertexBuffer,
                BufferUsage::Stream,
                BufferSource::empty::<DustInstance>(MAX_DUST),
            ),
        ],
        index_buffer: ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&idx),
        ),
        images: vec![],
    };
    (pipeline, bindings)
}

#[repr(C)]
struct Uniforms {
    view_proj: [f32; 16],
    light_proj: [f32; 16],
    eye: [f32; 4],
    lot: [f32; 4],
    sun: [f32; 4],
}

pub fn fixed_instances(sim: &Sandbox) -> Vec<Instance> {
    let mut out = vec![];
    for b in sim.grid.render_boxes() {
        out.push(Instance::new(
            b.center(sim.grid.origin) * sim.detail.cell_size(),
            b.size.as_vec3() * sim.detail.cell_size(),
            Quat::IDENTITY,
            sim.grid.get(b.min) as f32,
            0.995,
        ));
    }
    out
}
fn fragment(
    sim: &Sandbox,
    block: physics_destruction_sim::grid::BlockBox,
    center: Vec3,
    rotation: Quat,
) -> Instance {
    let seed = block.min.x + 911 * block.min.y + 17_471 * block.min.z;
    let tint = (0.955 + noise(seed as u32) * 0.05) * if block.material == 2 { 0.81 } else { 1. };
    Instance::new(
        center,
        (block.size.as_vec3() - 0.02) * sim.detail.cell_size(),
        rotation,
        if block.material == 5 { 5. } else { 3. },
        tint,
    )
}
pub fn moving_instances(sim: &Sandbox, pieces: &mut Vec<Instance>, balls: &mut Vec<Instance>) {
    pieces.clear();
    sim.for_rigid(|block, center, rotation| {
        pieces.push(fragment(sim, block, center, rotation));
    });
    balls.clear();
    sim.for_spheres(|center, radius, mode| {
        balls.push(Instance::new(
            center,
            Vec3::splat(radius * 2.),
            Quat::IDENTITY,
            4.,
            1. + mode as usize as f32,
        ))
    });
}
fn interpolated(dst: &mut Vec<Instance>, before: &[Instance], after: &[Instance], mix: f32) {
    dst.clear();
    if mix == 0. {
        dst.extend_from_slice(before);
    } else {
        dst.extend(before.iter().zip(after).map(|(&a, &b)| a.blend(b, mix)));
    }
}

/// Only display data crosses the fixed-step boundary. Never feed blended
/// transforms back to the engine, to picking, or into a recording.
#[derive(Default)]
struct BlockMotion {
    from: Vec<Instance>,
    stamp: Option<Stats>,
}

impl BlockMotion {
    fn fraction(&self, now: Stats, phase: f32) -> f32 {
        // A split or a batch moving into the lightweight mesh can change
        // the order of the pieces. Draw that tick intact instead of
        // interpolating across unrelated tiles. The next pair is safe again.
        let same_layout = self.stamp.is_some_and(|s| {
            s.ticks + 1 == now.ticks
                && s.splits == now.splits
                && s.carried == now.carried
                && s.broken == now.broken
        });
        if same_layout && now.moving() && (!self.from.is_empty() || now.carried != 0) {
            phase.clamp(0., 1.)
        } else {
            1.
        }
    }

    fn blend(&self, blocks: &mut [Instance], phase: f32) {
        if phase < 1. && blocks.len() == self.from.len() {
            for (dst, old) in blocks.iter_mut().zip(&self.from) {
                *dst = old.blend(*dst, phase);
            }
        }
    }
}

pub struct DrawTime<'a> {
    pub sample: Option<Sample<'a>>,
    pub sub_tick: f32,
}

struct View {
    dim: Vec3,
    density: f32,
    changed: bool,
}

// Cache untouched shadow casters when the fixed mesh is substantial.
// The combined shadow map retains the original depth format and shader.
struct FixedShadow {
    pass: RenderPass,
    framebuffer: u32,
    ready: bool,
}

impl FixedShadow {
    fn new(ctx: &mut Context) -> Self {
        let params = TextureParams {
            width: SHADOW,
            height: SHADOW,
            min_filter: FilterMode::Nearest,
            mag_filter: FilterMode::Nearest,
            ..Default::default()
        };
        let color = ctx.new_render_texture(params);
        let depth = ctx.new_render_texture(TextureParams {
            format: TextureFormat::Depth,
            ..params
        });
        let pass = ctx.new_render_pass(color, Some(depth));
        ctx.begin_pass(Some(pass), PassAction::Nothing);
        let mut framebuffer = 0i32;
        // The renderer runs on desktop OpenGL. The pass owns this FBO
        // for its lifetime; read the name without changing any binding.
        unsafe { gl::glGetIntegerv(gl::GL_FRAMEBUFFER_BINDING, &mut framebuffer) };
        ctx.end_render_pass();
        Self {
            pass,
            framebuffer: framebuffer as u32,
            ready: false,
        }
    }

    fn restore(&self) {
        // Called inside the combined shadow pass: keep its draw binding,
        // restore the read binding so miniquad sees its usual GL state.
        unsafe {
            let mut draw = 0i32;
            gl::glGetIntegerv(gl::GL_FRAMEBUFFER_BINDING, &mut draw);
            gl::glBindFramebuffer(gl::GL_READ_FRAMEBUFFER, self.framebuffer);
            let n = SHADOW as i32;
            gl::glBlitFramebuffer(
                0,
                0,
                n,
                n,
                0,
                0,
                n,
                n,
                gl::GL_DEPTH_BUFFER_BIT,
                gl::GL_NEAREST,
            );
            gl::glBindFramebuffer(gl::GL_READ_FRAMEBUFFER, draw as u32);
        }
    }
}

pub struct Renderer {
    fixed_shadow: Option<FixedShadow>,
    table_key: Option<(Arrangement, usize, f32)>,
    motion: BlockMotion,
    ground: Batch,
    static_blocks: Batch,
    chunks: Batch,
    balls: Batch,
    shadow_pass: RenderPass,
    shadow_pipe: Pipeline,
    scene_pipe: Pipeline,
    sky_pipe: Pipeline,
    sky_bind: Bindings,
    dust_pipe: Pipeline,
    dust_bind: Bindings,
    dust: Vec<DustInstance>,
    cached: Option<(usize, usize)>,
    old_tick: u64,
    old_mix: (f32, f32),
    old_moving: bool,
    old_launches: usize,
    old_bodies: usize,
}

impl Renderer {
    pub fn new(ctx: &mut Context) -> Self {
        let info = ctx.info();
        println!("Graphics: {}", info.gl_version_string);
        assert!(
            info.features.instancing,
            "An OpenGL driver with instancing is required."
        );
        let shadow_pipe = make_pipeline(ctx, true);
        let scene_pipe = make_pipeline(ctx, false);
        let (sky_pipe, sky_bind) = make_sky_pipeline(ctx);
        let (dust_pipe, dust_bind) = make_dust_pipeline(ctx);
        let params = TextureParams {
            width: SHADOW,
            height: SHADOW,
            min_filter: FilterMode::Nearest,
            mag_filter: FilterMode::Nearest,
            ..Default::default()
        };
        let dummy = ctx.new_render_texture(params);
        let shadow = ctx.new_render_texture(TextureParams {
            format: TextureFormat::Depth,
            ..params
        });
        let shadow_pass = ctx.new_render_pass(dummy, Some(shadow));
        let mut ground = Batch::new(ctx, ground_tile(), shadow, 40 * 40);
        for z in -20..20 {
            for x in -20..20 {
                ground.instances.push(Instance::new(
                    vec3(x as f32 + 0.5, 0., z as f32 + 0.5) * 96.,
                    vec3(96., 1., 96.),
                    Quat::IDENTITY,
                    0.,
                    1.,
                ));
            }
        }
        ground.upload(ctx);
        Self {
            ground,
            static_blocks: Batch::new(ctx, cube(), shadow, 1),
            chunks: Batch::new(ctx, cube(), shadow, MAX_RUBBLE),
            balls: Batch::new(ctx, sphere(), shadow, 1),
            shadow_pass,
            fixed_shadow: None,
            shadow_pipe,
            scene_pipe,
            sky_pipe,
            sky_bind,
            dust_pipe,
            dust_bind,
            dust: Vec::with_capacity(MAX_DUST),
            cached: None,
            old_tick: 0,
            motion: BlockMotion {
                from: Vec::with_capacity(MAX_RUBBLE),
                stamp: None,
            },
            table_key: None,
            old_mix: (0., 1.),
            old_moving: false,
            old_launches: 0,
            old_bodies: 0,
        }
    }

    pub fn invalidate(&mut self) {
        self.cached = None;
        self.table_key = None;
        self.snap_blocks();
    }

    pub fn snap_blocks(&mut self) {
        self.motion.stamp = None;
    }

    pub fn remember_blocks(&mut self, sim: &Sandbox) {
        self.motion.from.clear();
        self.motion.stamp = sim.stats.moving().then_some(sim.stats);
        if self.motion.stamp.is_some() {
            sim.for_rigid(|block, p, q| {
                self.motion.from.push(fragment(sim, block, p, q));
            });
        }
    }

    pub fn current_surface(&self, sim: &Sandbox) -> Option<&[Instance]> {
        (self.cached == Some((sim.stats.total, sim.stats.broken)))
            .then_some(&self.static_blocks.instances)
    }

    fn anchored(&mut self, ctx: &mut Context, sim: &Sandbox, sample: Option<Sample<'_>>) {
        if let Some(view) = sample {
            self.static_blocks.instances.clear();
            self.static_blocks
                .instances
                .extend_from_slice(&view.frame.fixed);
        } else {
            self.static_blocks.instances = fixed_instances(sim);
        }
        self.static_blocks.upload(ctx);
        if let Some(shadow) = self.fixed_shadow.as_mut() {
            shadow.ready = false;
        }
    }
    fn moving(&mut self, ctx: &mut Context, sim: &Sandbox, sample: Option<Sample<'_>>, phase: f32) {
        // A large batch of loose pieces can include many lightweight tiles.
        // Reserve for the whole frame before filling either portion, avoiding
        // repeated copies as the instance list grows.
        let stats = sample.map_or(sim.stats, |s| s.frame.stats);
        self.chunks.instances.clear();
        self.chunks.instances.reserve(stats.bodies + stats.carried);
        if let Some(view) = sample {
            interpolated(
                &mut self.chunks.instances,
                &view.frame.pieces,
                &view.next.pieces,
                view.mix,
            );
            interpolated(
                &mut self.balls.instances,
                &view.frame.balls,
                &view.next.balls,
                view.mix,
            );
        } else {
            moving_instances(sim, &mut self.chunks.instances, &mut self.balls.instances);
        }
        self.motion.blend(&mut self.chunks.instances, phase);
        // Visual spill is append-only. Reconstruct its recorded transform
        // from the clock rather than storing it hundreds of times.
        let partial = sample.map_or(0., |s| {
            (s.next.stats.ticks - s.frame.stats.ticks) as f32 * s.mix
        });
        let (block_stats, block_time) = if phase < 1. {
            (self.motion.stamp.expect("adjacent block poses"), phase)
        } else {
            (stats, partial)
        };
        sim.for_carried(block_stats, block_time, |b, p, q| {
            self.chunks.instances.push(fragment(sim, b, p, q))
        });
        // Warm tile flecks are a short, deterministic material accent.
        // The same tick drives the effect in live play and when rewinding.
        sim.for_pops(stats.ticks, partial, |center, style, t| {
            let tier = style as u32;
            let count = 18 + tier * 12;
            for i in 0..count {
                let seed = i * 257 + tier * 37;
                let ray = vec3(
                    noise(seed) - 0.5,
                    noise(seed + 1) - 0.36,
                    noise(seed + 2) - 0.5,
                )
                .normalize_or_zero();
                let spread = (1.5 + (2. * t - t * t) * (5. + tier as f32 * 3.5))
                    * (0.6 + 0.7 * noise(seed + 3));
                let pos = center + ray * spread - Vec3::Y * (2.5 * t * t);
                let size = (0.18 + noise(seed + 4) * 0.24) * (1. - t * t);
                if pos.y > 0. && size > 0.01 {
                    self.chunks.instances.push(Instance::new(
                        pos,
                        vec3(size, size, size * 1.75),
                        Quat::from_rotation_arc(Vec3::Z, ray),
                        6.,
                        1. - t,
                    ));
                }
            }
        });
        self.chunks.upload(ctx);
        self.balls.upload(ctx);
    }

    pub fn draw(
        &mut self,
        ctx: &mut Context,
        sim: &Sandbox,
        camera: &Orbit,
        time: DrawTime<'_>,
        aspect: f32,
        target: Option<RenderPass>,
    ) {
        let sample = time.sample;
        let stats = sample.map_or(sim.stats, |s| s.frame.stats);
        let phase = self.motion.fraction(stats, time.sub_tick);
        let mix = (sample.map_or(0., |s| s.mix), phase);
        let key = (stats.total, stats.broken);
        let rebuild = self.cached != Some(key);
        if rebuild {
            self.anchored(ctx, sim, sample);
            self.cached = Some(key);
        }
        let changed = rebuild
            || self.old_mix != mix
            || (self.old_tick != stats.ticks && (self.old_moving || stats.moving()))
            || self.old_bodies != stats.bodies
            || self.old_launches != stats.launches
            || self.old_moving != stats.moving();
        self.old_mix = mix;
        self.old_tick = stats.ticks;
        self.old_moving = stats.moving();
        self.old_launches = stats.launches;
        self.old_bodies = stats.bodies;

        if changed {
            self.moving(ctx, sim, sample, phase);
        }
        // Populate volumetric dust & smoke plumes at this live or replay time,
        // sorted back-to-front for clean alpha blending.
        let partial = sample.map_or(if phase < 1. { phase } else { 0. }, |s| {
            (s.next.stats.ticks - s.frame.stats.ticks) as f32 * s.mix
        });
        let plume_tick = if sample.is_none() && phase < 1. {
            self.motion.stamp.map_or(stats.ticks, |s| s.ticks)
        } else {
            stats.ticks
        };
        let eye = camera.eye();
        self.dust.clear();
        sim.for_plumes(plume_tick, partial, |pos, radius, age, kind, seed| {
            if self.dust.len() < MAX_DUST {
                let kind_id = kind as u8 as f32;
                let norm_seed = (seed & 0xFFFF) as f32 / 65535.;
                self.dust.push(DustInstance {
                    sphere: [pos.x, pos.y, pos.z, radius],
                    meta: [age, kind_id, norm_seed, 0.],
                });
            }
        });
        if !self.dust.is_empty() {
            self.dust.sort_unstable_by(|a, b| {
                let da = (vec3(a.sphere[0], a.sphere[1], a.sphere[2]) - eye).length_squared();
                let db = (vec3(b.sphere[0], b.sphere[1], b.sphere[2]) - eye).length_squared();
                db.total_cmp(&da)
            });
            ctx.buffer_update(
                self.dust_bind.vertex_buffers[1],
                BufferSource::slice(&self.dust),
            );
        }
        self.draw_scene(
            ctx,
            camera,
            aspect,
            target,
            View {
                dim: sim.dimensions(),
                density: sim.detail.cell_size().recip(),
                changed,
            },
        );
    }

    pub fn draw_table(
        &mut self,
        ctx: &mut Context,
        camera: &Orbit,
        table: &Table,
        phase: f32,
        aspect: f32,
        target: Option<RenderPass>,
    ) {
        let key = (table.arrangement, table.tick(), phase);
        let changed = self.table_key != Some(key);
        if changed {
            self.table_key = Some(key);
            self.cached = None;
            self.balls.instances.clear();
            self.static_blocks.instances.clear();
            self.chunks.instances.clear();
            self.dust.clear();
            table.visit(phase, |p, s, q, w| {
                self.chunks
                    .instances
                    .push(Instance::new(p, s, q, 7. + w as f32, 1.))
            });
            self.chunks.upload(ctx);
        }
        self.draw_scene(
            ctx,
            camera,
            aspect,
            target,
            View {
                dim: table.arrangement.dimensions(),
                density: 1.,
                changed,
            },
        );
    }

    fn draw_scene(
        &mut self,
        ctx: &mut Context,
        camera: &Orbit,
        aspect: f32,
        target: Option<RenderPass>,
        view: View,
    ) {
        let View {
            dim,
            density,
            changed,
        } = view;
        let reach = dim.length() * 0.74 + 13.;
        let focus = vec3(0., dim.y * 0.37, 0.);
        let sun = vec3(-0.55, 0.88, 0.56).normalize();
        let light = Mat4::orthographic_rh_gl(-reach, reach, -reach, reach, 1., reach * 4.)
            * Mat4::look_at_rh(focus + sun * (2. * reach), focus, Vec3::Y);
        if changed {
            let light = light.to_cols_array();
            // For a handful of boxes, drawing is cheaper than copying a
            // full depth image. Keep the ordinary one-pass path there.
            if self.static_blocks.instances.len() >= 1024 {
                let fixed = self
                    .fixed_shadow
                    .get_or_insert_with(|| FixedShadow::new(ctx));
                if !fixed.ready {
                    ctx.begin_pass(
                        Some(fixed.pass),
                        PassAction::Clear {
                            color: None,
                            depth: Some(1.),
                            stencil: None,
                        },
                    );
                    ctx.apply_pipeline(&self.shadow_pipe);
                    ctx.apply_uniforms(UniformsSource::table(&light));
                    self.static_blocks.draw(ctx, true);
                    ctx.end_render_pass();
                    fixed.ready = true;
                }
                ctx.begin_pass(Some(self.shadow_pass), PassAction::Nothing);
                fixed.restore();
                ctx.apply_pipeline(&self.shadow_pipe);
                ctx.apply_uniforms(UniformsSource::table(&light));
            } else {
                ctx.begin_pass(
                    Some(self.shadow_pass),
                    PassAction::Clear {
                        color: None,
                        depth: Some(1.),
                        stencil: None,
                    },
                );
                ctx.apply_pipeline(&self.shadow_pipe);
                ctx.apply_uniforms(UniformsSource::table(&light));
                self.static_blocks.draw(ctx, true);
            }
            self.chunks.draw(ctx, true);
            self.balls.draw(ctx, true);
            ctx.end_render_pass();
        }
        // Restore color writes before clearing the next framebuffer;
        // OpenGL clears honor the pipeline's current write mask.
        ctx.apply_pipeline(&self.scene_pipe);
        ctx.begin_pass(target, PassAction::clear_color(0.792, 0.827, 0.841, 1.));
        let vp = camera.view_proj(aspect);
        let eye = camera.eye();
        // Atmospheric daylight sky dome first (depth write off).
        ctx.apply_pipeline(&self.sky_pipe);
        ctx.apply_bindings(&self.sky_bind);
        let sky_u = SkyUniforms {
            inv_view_proj: vp.inverse().to_cols_array(),
            eye: eye.extend(1.).to_array(),
            sun: sun.extend(0.).to_array(),
        };
        ctx.apply_uniforms(UniformsSource::table(&sky_u));
        ctx.draw(0, 3, 1);

        // Opaque masonry, debris, cannonballs and ground.
        ctx.apply_pipeline(&self.scene_pipe);
        let lot_vec = [
            dim.x * 0.5,
            dim.z * 0.5,
            camera.distance.max(dim.length() * 0.68),
            density,
        ];
        let u = Uniforms {
            view_proj: vp.to_cols_array(),
            light_proj: light.to_cols_array(),
            eye: eye.extend(1.).to_array(),
            lot: lot_vec,
            sun: sun.extend(0.).to_array(),
        };
        ctx.apply_uniforms(UniformsSource::table(&u));
        self.static_blocks.draw(ctx, false);
        self.chunks.draw(ctx, false);
        self.balls.draw(ctx, false);
        self.ground.draw(ctx, false);

        // Alpha-blended volumetric dust, smoke and impact flashes.
        if !self.dust.is_empty() {
            let out = camera.out();
            let right = Vec3::Y.cross(out).normalize_or_zero();
            let right = if right.length_squared() > 0.5 {
                right
            } else {
                Vec3::X
            };
            let up = out.cross(right).normalize_or_zero();
            let dust_u = DustUniforms {
                view_proj: vp.to_cols_array(),
                cam_right: right.extend(0.).to_array(),
                cam_up: up.extend(0.).to_array(),
                cam_fwd: (-out).extend(0.).to_array(),
                eye: eye.extend(1.).to_array(),
                lot: lot_vec,
                sun: sun.extend(0.).to_array(),
            };
            ctx.apply_pipeline(&self.dust_pipe);
            ctx.apply_bindings(&self.dust_bind);
            ctx.apply_uniforms(UniformsSource::table(&dust_u));
            ctx.draw(0, 6, self.dust.len() as i32);
        }
        ctx.end_render_pass();
    }
}

pub fn capture(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (w, h) = window::screen_size();
    let (w, h) = (w as usize, h as usize);
    let mut image = vec![0u8; w * h * 4];
    // SAFETY: desktop OpenGL context on the draw thread, before swap. RGBA8
    // rows are a multiple of GL's default pack alignment and the allocation
    // above holds exactly w*h pixels. No PBO is bound by this renderer.
    unsafe {
        gl::glReadPixels(
            0,
            0,
            w as i32,
            h as i32,
            gl::GL_RGBA,
            gl::GL_UNSIGNED_BYTE,
            image.as_mut_ptr().cast(),
        );
    }
    save(path, w, h, image)
}

pub fn save(
    path: &str,
    w: usize,
    h: usize,
    mut image: Vec<u8>,
) -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(image.len(), w * h * 4);
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    for y in 0..h / 2 {
        let (a, b) = image.split_at_mut((h - 1 - y) * w * 4);
        a[y * w * 4..(y + 1) * w * 4].swap_with_slice(&mut b[..w * 4]);
    }
    writer.write_image_data(&image)?;
    writer.finish()?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod visual_motion {
    use super::*;

    fn tile(x: f32, angle: f32) -> Instance {
        Instance::new(Vec3::X * x, Vec3::ONE, Quat::from_rotation_z(angle), 3., 1.)
    }

    #[test]
    fn adjacent_tile_poses_turn_and_translate_continuously() {
        let motion = BlockMotion {
            from: vec![tile(0., 0.)],
            stamp: None,
        };
        for i in 0..=16 {
            let t = i as f32 / 16.;
            let mut out = [tile(8., 0.4)];
            motion.blend(&mut out, t);
            assert!((out[0].placement[0] - 8. * t).abs() < 1e-5);
            let rotation = Quat::from_array(out[0].rotation);
            assert!(rotation.is_normalized());
            assert!(rotation.abs_diff_eq(Quat::from_rotation_z(0.4 * t), 0.001));
        }
    }

    #[test]
    fn discontinuities_never_morph_one_block_into_another() {
        let first = Stats {
            active: 1,
            ..Stats::default()
        };
        let motion = BlockMotion {
            from: vec![tile(0., 0.)],
            stamp: Some(first),
        };
        let second = Stats { ticks: 1, ..first };
        assert_eq!(motion.fraction(second, 0.5), 0.5);
        assert_eq!(motion.fraction(second, 2.), 1.);
        for state in [
            first,
            Stats { ticks: 4, ..second },
            Stats {
                active: 0,
                ..second
            },
            Stats {
                splits: 1,
                ..second
            },
            Stats {
                broken: 1,
                ..second
            },
            Stats {
                carried: 1,
                ..second
            },
        ] {
            assert_eq!(motion.fraction(state, 0.5), 1.);
        }
        let mut more = [tile(4., 0.), tile(5., 0.)];
        motion.blend(&mut more, 0.2);
        assert_eq!(more[0].placement[0], 4.);
        assert_eq!(more[1].placement[0], 5.);
    }
}
