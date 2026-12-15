//! Tiny one-batch HUD renderer. The two embedded fonts are rasterized once,
//! independent of which fonts are installed on the user's machine.
use fontdue::{Font, FontSettings, Metrics};
use glam::{vec2, Vec2};
use miniquad::*;
use std::collections::HashMap;

pub type Tint = [f32; 4];
const ATLAS: usize = 1024;
const PX: f32 = 30.;
const SHEET_Y: usize = 544;
const CITY_Y: usize = SHEET_Y - 160;
const TILE: [usize; 2] = [256, 160];
const LIMIT: usize = 16_000;
const WHITE: [f32; 2] = [1.5 / ATLAS as f32; 2];

#[derive(Clone, Copy)]
struct Glyph {
    rect: [f32; 4],
    shape: Metrics,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Point {
    xy: [f32; 2],
    uv: [f32; 2],
    tint: Tint,
}

pub struct Paint {
    pipeline: Pipeline,
    binding: Bindings,
    glyphs: HashMap<(bool, char), Glyph>,
    verts: Vec<Point>,
    indices: Vec<u16>,
}

fn atlas() -> (Vec<u8>, HashMap<(bool, char), Glyph>) {
    let mut pixels = vec![0; ATLAS * ATLAS * 4];
    let mut table = HashMap::new();
    // White RGB, even in the transparent gutters, keeps linear font
    // sampling clean next to the embedded RGB scene previews.
    for rgba in pixels[..ATLAS * SHEET_Y * 4].as_chunks_mut::<4>().0 {
        rgba[..3].fill(255);
    }
    for y in 0..4 {
        pixels[y * ATLAS * 4..y * ATLAS * 4 + 16].fill(255);
    }
    let (mut x, mut y, mut h) = (8, 2, 0);
    let fonts = [
        include_bytes!("../assets/OpenSans-Regular.ttf").as_slice(),
        include_bytes!("../assets/OpenSans-Semibold.ttf").as_slice(),
    ];
    for (i, bytes) in fonts.iter().enumerate() {
        let font = Font::from_bytes(*bytes, FontSettings::default()).expect("Open Sans subset");
        for ch in (' '..='~').chain("×·–—−°…".chars()) {
            let (metrics, bitmap) = font.rasterize(ch, PX);
            let (w, height) = (metrics.width, metrics.height);
            if x + w + 4 >= ATLAS {
                y += h + 4;
                x = 2;
                h = 0;
            }
            assert!(y + height + 2 < CITY_Y);
            for row in 0..height {
                for col in 0..w {
                    let offset = ((y + row) * ATLAS + col + x) * 4;
                    pixels[offset..offset + 4].copy_from_slice(&[
                        255,
                        255,
                        255,
                        bitmap[row * w + col],
                    ]);
                }
            }
            table.insert(
                (i == 1, ch),
                Glyph {
                    shape: metrics,
                    rect: [x, y, x + w, y + height].map(|p| p as f32 / ATLAS as f32),
                },
            );
            x += w + 4;
            h = h.max(height);
        }
    }
    let bytes = include_bytes!("../assets/scenes.png");
    let mut reader = png::Decoder::new(&bytes[..])
        .read_info()
        .expect("scene sheet");
    let mut sheet = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut sheet).expect("scene sheet data");
    assert_eq!(
        (info.width as usize, info.height as usize, info.color_type),
        (ATLAS, ATLAS - SHEET_Y, png::ColorType::Rgb)
    );
    for (rgb, pixel) in sheet
        .as_chunks::<3>()
        .0
        .iter()
        .zip(pixels[SHEET_Y * ATLAS * 4..].as_chunks_mut::<4>().0)
    {
        pixel[..3].copy_from_slice(rgb);
        pixel[3] = 255;
    }
    let previews = [
        include_bytes!("../assets/city.png").as_slice(),
        include_bytes!("../assets/city-play.png").as_slice(),
    ];
    for (slot, bytes) in previews.into_iter().enumerate() {
        let mut decoder = png::Decoder::new(bytes).read_info().expect("city preview");
        let mut thumbnail = vec![0; decoder.output_buffer_size()];
        let info = decoder
            .next_frame(&mut thumbnail)
            .expect("city preview pixels");
        assert_eq!(
            (info.width, info.height, info.color_type),
            (256, 160, png::ColorType::Rgb)
        );
        for (i, rgb) in thumbnail.as_chunks::<3>().0.iter().enumerate() {
            let j = ((CITY_Y + i / 256) * ATLAS + slot * 256 + i % 256) * 4;
            pixels[j..j + 3].copy_from_slice(rgb);
            pixels[j + 3] = 255;
        }
    }
    (pixels, table)
}

impl Paint {
    pub fn new(ctx: &mut Context) -> Self {
        let (pixels, glyphs) = atlas();
        let texture = ctx.new_texture_from_rgba8(ATLAS as u16, ATLAS as u16, &pixels);
        let v = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<Point>(LIMIT),
        );
        let b = ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<u16>(LIMIT * 3),
        );
        let shader = ctx
            .new_shader(
                ShaderSource::Glsl {
                    vertex: include_str!("shaders/ui.vert"),
                    fragment: include_str!("shaders/ui.frag"),
                },
                ShaderMeta {
                    images: vec!["Atlas".into()],
                    uniforms: UniformBlockLayout {
                        uniforms: vec![UniformDesc::new("Extent", UniformType::Float2)],
                    },
                },
            )
            .expect("HUD shaders");
        let pipeline = ctx.new_pipeline(
            &[BufferLayout::default()],
            &[
                VertexAttribute::new("Position", VertexFormat::Float2),
                VertexAttribute::new("UV", VertexFormat::Float2),
                VertexAttribute::new("Tint", VertexFormat::Float4),
            ],
            shader,
            PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                alpha_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::One,
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
        );
        let binding = Bindings {
            vertex_buffers: vec![v],
            index_buffer: b,
            images: vec![texture],
        };
        Self {
            pipeline,
            binding,
            glyphs,
            verts: vec![],
            indices: vec![],
        }
    }

    fn quad(&mut self, xy: [[f32; 2]; 4], uv: [[f32; 2]; 4], tint: Tint) {
        let first = self.verts.len() as u16;
        for i in 0..4 {
            self.verts.push(Point {
                xy: xy[i],
                uv: uv[i],
                tint,
            });
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    pub fn city_preview(&mut self, [x, y, w, h]: [f32; 4], playable: bool) {
        let u0 = if playable { 256. } else { 0. };
        let [u, v, r, b] = [
            u0 + 0.5,
            CITY_Y as f32 + 0.5,
            u0 + 255.5,
            SHEET_Y as f32 - 0.5,
        ]
        .map(|p| p / ATLAS as f32);
        self.quad(
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            [[u, v], [r, v], [r, b], [u, b]],
            [1.; 4],
        );
    }

    pub fn scene(&mut self, index: usize, [x, y, w, h]: [f32; 4]) {
        let [tw, th] = TILE;
        let left = index % 4 * tw;
        let top = SHEET_Y + index / 4 * th;
        // Sample the first/last texel centers, not neighboring scenes.
        let [u, v, r, b] = [
            left as f32 + 0.5,
            top as f32 + 0.5,
            (left + tw) as f32 - 0.5,
            (top + th) as f32 - 0.5,
        ]
        .map(|t| t / ATLAS as f32);
        self.quad(
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            [[u, v], [r, v], [r, b], [u, b]],
            [1.; 4],
        );
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, tint: Tint) {
        self.quad(
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            [WHITE; 4],
            tint,
        );
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, tint: Tint) {
        let (a, b) = (Vec2::from_array(a), Vec2::from_array(b));
        let off = (b - a).normalize_or_zero().perp() * width * 0.5;
        self.quad(
            [a - off, b - off, b + off, a + off].map(|p| p.to_array()),
            [WHITE; 4],
            tint,
        )
    }
    pub fn triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], tint: Tint) {
        let i = self.verts.len() as u16;
        for xy in [a, b, c] {
            self.verts.push(Point {
                xy,
                uv: WHITE,
                tint,
            });
        }
        self.indices.extend([i, i + 1, i + 2]);
    }
    pub fn disc(&mut self, x: f32, y: f32, r: f32, tint: Tint) {
        let at = |i| {
            let a = i as f32 * std::f32::consts::TAU / 24.;
            (vec2(x, y) + Vec2::from_angle(a) * r).to_array()
        };
        for i in 0..24 {
            self.triangle([x, y], at(i), at(i + 1), tint);
        }
    }
    pub fn pill(&mut self, r: [f32; 4], radius: f32, tint: Tint) {
        let [x, y, w, h] = r;
        let radius = radius.min(w * 0.5).min(h * 0.5);
        self.rect(x + radius, y, w - 2. * radius, h, tint);
        for px in [x, x + w - radius] {
            self.rect(px, y + radius, radius, h - 2. * radius, tint);
        }
        let corners = [
            vec2(x + w - radius, y + h - radius),
            vec2(x + radius, y + h - radius),
            vec2(x + radius, y + radius),
            vec2(x + w - radius, y + radius),
        ];
        for (q, corner) in corners.iter().enumerate() {
            let at = |i: usize| {
                let angle = (q * 5 + i) as f32 * std::f32::consts::FRAC_PI_2 / 5.;
                (*corner + Vec2::from_angle(angle) * radius).to_array()
            };
            for i in 0..5 {
                self.triangle(corner.to_array(), at(i), at(i + 1), tint);
            }
        }
    }

    pub fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        s.chars()
            .map(|c| self.glyphs[&(bold, c)].shape.advance_width)
            .sum::<f32>()
            * size
            / PX
    }
    pub fn text(&mut self, s: &str, x: f32, center: f32, size: f32, bold: bool, tint: Tint) {
        let scale = size / PX;
        let base = (center + size * 0.35).round();
        let mut pen = x;
        for c in s.chars() {
            let glyph = self.glyphs[&(bold, c)];
            let m = glyph.shape;
            if m.width > 0 {
                let x0 = pen + m.xmin as f32 * scale;
                let x1 = x0 + m.width as f32 * scale;
                let y1 = base - m.ymin as f32 * scale;
                let y0 = y1 - m.height as f32 * scale;
                let [u, v, r, b] = glyph.rect;
                self.quad(
                    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
                    [[u, v], [r, v], [r, b], [u, b]],
                    tint,
                );
            }
            pen += m.advance_width * scale;
        }
    }
    pub fn centered(&mut self, s: &str, x: f32, y: f32, size: f32, bold: bool, tint: Tint) {
        self.text(s, x - self.width(s, size, bold) * 0.5, y, size, bold, tint);
    }

    pub fn submit(&mut self, ctx: &mut Context, extent: Vec2, target: Option<RenderPass>) {
        if self.verts.is_empty() {
            return;
        }
        assert!(self.verts.len() <= LIMIT && self.indices.len() <= LIMIT * 3);
        ctx.buffer_update(
            self.binding.vertex_buffers[0],
            BufferSource::slice(&self.verts),
        );
        ctx.buffer_update(
            self.binding.index_buffer,
            BufferSource::slice(&self.indices),
        );
        ctx.begin_pass(target, PassAction::Nothing);
        ctx.apply_pipeline(&self.pipeline);
        ctx.apply_bindings(&self.binding);
        ctx.apply_uniforms(UniformsSource::table(&extent.to_array()));
        ctx.draw(0, self.indices.len() as i32, 1);
        ctx.end_render_pass();
        self.verts.clear();
        self.indices.clear();
    }
}
