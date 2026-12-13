//! Rebuild the embedded contact sheet from the actual app, never at startup.
//! cargo build --release --locked
//! cargo run --release --locked --example gallery
use physics_destruction_sim::grid::Scene;
use std::{env, fs, io, path::PathBuf, process::Command};

const TILE: [usize; 2] = [256, 160];
const WIDTH: usize = 1024;
const HEIGHT: usize = 480;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut exe = env::current_exe()?;
    exe.pop();
    exe.pop();
    exe.push(format!(
        "physics-destruction-sim{}",
        env::consts::EXE_SUFFIX
    ));
    let filename = env::temp_dir().join(format!("fracture-gallery-{}.png", std::process::id()));
    let mut sheet = vec![0u8; WIDTH * HEIGHT * 3];
    for (i, scene) in Scene::ALL.into_iter().enumerate() {
        let status = Command::new(&exe)
            .args([
                "--scene",
                scene.id(),
                "--window",
                "1200x800",
                "--offscreen",
                "--clean",
                "--screenshot",
            ])
            .arg(&filename)
            .status()?;
        if !status.success() {
            return Err(format!("Could not render {}", scene.name()).into());
        }
        let source = fs::read(&filename)?;
        fs::remove_file(&filename)?;
        let mut reader = png::Decoder::new(source.as_slice()).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels)?;
        assert_eq!(
            (info.width, info.height, info.color_type),
            (1200, 800, png::ColorType::Rgba)
        );
        // Crop the blank border and filter each 4x4 footprint once.
        for y in 0..TILE[1] {
            for x in 0..TILE[0] {
                let dst = ((i / 4 * TILE[1] + y) * WIDTH + i % 4 * TILE[0] + x) * 3;
                let mut sum = [0u16; 3];
                for dy in 0..4 {
                    for dx in 0..4 {
                        let src = ((80 + y * 4 + dy) * 1200 + 88 + x * 4 + dx) * 4;
                        for channel in 0..3 {
                            sum[channel] += pixels[src + channel] as u16;
                        }
                    }
                }
                for channel in 0..3 {
                    sheet[dst + channel] = ((sum[channel] + 8) / 16) as u8;
                }
            }
        }
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/scenes.png");
    let mut encoder = png::Encoder::new(
        io::BufWriter::new(fs::File::create(path)?),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Best);
    encoder.set_filter(png::FilterType::Paeth);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&sheet)?;
    writer.finish()?;
    Ok(())
}
