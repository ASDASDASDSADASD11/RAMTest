//! Build script: draws the Windows icons, then hands over to tauri-build.
//!
//! The icons are drawn here rather than committed as binaries: a 512×512
//! "memory module" glyph is rendered into an RGBA buffer, written as PNG at
//! three sizes and packed into an .ico with the sizes Windows asks for. If the
//! drawing fails the build fails with the reason, instead of shipping an
//! executable with no icon or a bundler that stops on a missing file.

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;

const SIZE: u32 = 512;

fn main() {
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=build.rs");
    draw_icons();
    tauri_build::build();
}

fn draw_icons() {
    let dir = PathBuf::from("icons");
    std::fs::create_dir_all(&dir).expect("create icons directory");

    let canvas = render();

    for size in [512u32, 128, 32] {
        let scaled = if size == SIZE {
            canvas.clone()
        } else {
            scale(&canvas, SIZE, size)
        };
        let name = match size {
            512 => "icon.png".to_string(),
            128 => "128x128.png".to_string(),
            _ => format!("{size}x{size}.png"),
        };
        write_png(&dir.join(name), size, &scaled).expect("write png icon");
    }
    write_png(&dir.join("128x128@2x.png"), 256, &scale(&canvas, SIZE, 256)).expect("write png icon");

    write_ico(&dir.join("icon.ico"), &canvas).expect("write ico icon");
}

fn write_png(path: &std::path::Path, size: u32, rgba: &[u8]) -> std::io::Result<()> {
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
    writer
        .write_image_data(rgba)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
    Ok(())
}

fn write_ico(path: &std::path::Path, canvas: &[u8]) -> std::io::Result<()> {
    let mut directory = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [256u32, 128, 64, 48, 32, 16] {
        let rgba = scale(canvas, SIZE, size);
        let image = ico::IconImage::from_rgba_data(size, size, rgba);
        let entry = ico::IconDirEntry::encode(&image)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
        directory.add_entry(entry);
    }
    let file = File::create(path)?;
    directory
        .write(BufWriter::new(file))
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))
}

/// A near-black rounded square with a gold memory module on it.
fn render() -> Vec<u8> {
    let mut canvas = vec![0u8; (SIZE * SIZE * 4) as usize];
    let radius = 96.0f32;
    let silhouette = |x: f32, y: f32| -> bool {
        let cx = x.clamp(radius, SIZE as f32 - radius);
        let cy = y.clamp(radius, SIZE as f32 - radius);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= radius * radius
    };

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            if !silhouette(fx, fy) {
                continue;
            }
            // Background #0B0B0C with a very slight top-down lift, so the
            // icon is not a flat black square at small sizes.
            let lift = ((fy / SIZE as f32) * 6.0) as u8;
            put(&mut canvas, x, y, [11 + lift, 11 + lift, 12 + lift, 255]);
        }
    }

    // The module: six gold contacts.
    let count = 6usize;
    let bar_width = 30i32;
    let gap = 16i32;
    let total = count as i32 * bar_width + (count as i32 - 1) * gap;
    let left = (SIZE as i32 - total) / 2;
    let top = SIZE as i32 / 2 - 96;
    let height = 176i32;
    for index in 0..count {
        let x0 = left + index as i32 * (bar_width + gap);
        for y in top..(top + height) {
            let t = (y - top) as f32 / height as f32;
            // Gold, slightly warmer at the bottom.
            let red = 227u8;
            let green = (183.0 - 18.0 * t) as u8;
            let blue = (92.0 - 22.0 * t) as u8;
            for x in x0..(x0 + bar_width) {
                if x >= 0 && x < SIZE as i32 && y >= 0 && y < SIZE as i32 {
                    put(&mut canvas, x as u32, y as u32, [red, green, blue, 255]);
                }
            }
        }
    }

    // The base line under the module, same gold, thinner.
    let baseline_top = top + height + 26;
    for y in baseline_top..(baseline_top + 16) {
        for x in left..(left + total) {
            put(&mut canvas, x as u32, y as u32, [227, 183, 92, 255]);
        }
    }

    canvas
}

fn put(canvas: &mut [u8], x: u32, y: u32, rgba: [u8; 4]) {
    let index = ((y * SIZE + x) * 4) as usize;
    if index + 4 <= canvas.len() {
        canvas[index..index + 4].copy_from_slice(&rgba);
    }
}

fn scale(source: &[u8], from: u32, to: u32) -> Vec<u8> {
    let mut out = vec![0u8; (to * to * 4) as usize];
    for y in 0..to {
        for x in 0..to {
            let sx = (x as u64 * from as u64 / to as u64) as u32;
            let sy = (y as u64 * from as u64 / to as u64) as u32;
            let source_index = ((sy * from + sx) * 4) as usize;
            let target_index = ((y * to + x) * 4) as usize;
            out[target_index..target_index + 4]
                .copy_from_slice(&source[source_index..source_index + 4]);
        }
    }
    out
}
