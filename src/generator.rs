use anyhow::{anyhow, Context, Result};
use image::{ImageBuffer, Rgb};
use std::{fs, path::Path};

pub fn generate(out_dir: &Path, frames: usize, width: u32, height: u32) -> Result<()> {
    anyhow::ensure!(frames > 0, "--frames must be greater than zero");
    anyhow::ensure!(width > 0 && height > 0, "--width and --height must be greater than zero");
    anyhow::ensure!(width <= i32::MAX as u32 && height <= i32::MAX as u32, "--width and --height must not exceed {}", i32::MAX);
    let pixels = (width as usize).checked_mul(height as usize).ok_or_else(|| anyhow!("frame dimensions overflow addressable memory"))?;
    pixels.checked_mul(3).ok_or_else(|| anyhow!("frame allocation size overflow"))?;
    fs::create_dir_all(out_dir).with_context(|| format!("cannot create output directory {}", out_dir.display()))?;
    let stars: Vec<Star> = (0..150).map(|i| {
        let mut seed = (i as u64).wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(0xD1B54A32D192ED03);
        let x = unit(&mut seed) * width as f32;
        let y = unit(&mut seed) * (height as f32 * 0.72);
        let angle = unit(&mut seed) * std::f32::consts::TAU;
        let radius = 5.0 + unit(&mut seed) * width.min(height) as f32 * 0.35;
        let color = match i % 5 { 0 => [255, 222, 174], 1 => [180, 210, 255], 2 => [255, 184, 160], _ => [230, 238, 255] };
        Star { x, y, angle, radius, color }
    }).collect();
    for frame in 0..frames {
        let mut image = ImageBuffer::from_fn(width, height, |x, y| {
            let noise = (x.wrapping_mul(73).wrapping_add(y.wrapping_mul(151)).wrapping_add(frame as u32 * 17) % 13) as u8;
            let horizon = (height as f32 * 0.8) as u32;
            if y >= horizon {
                let ridge = mountain_height(x, width, height);
                if y >= ridge { Rgb([4, 7, 12]) } else { Rgb([noise, noise, noise.saturating_add(2)]) }
            } else { Rgb([2u8.saturating_add(noise), 4u8.saturating_add(noise), 10u8.saturating_add(noise)]) }
        });
        let rotation = (frame as f32 / frames.max(1) as f32) * 0.18;
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.35;
        for star in &stars {
            let angle = star.angle + rotation;
            let sx = cx + star.radius * angle.cos();
            let sy = cy + star.radius * angle.sin();
            let x = (sx + star.x * 0.12).round() as i32;
            let y = (sy + star.y * 0.12).round() as i32;
            if x >= 0 && y >= 0 && x < width as i32 && y < height as i32 {
                let strength = 0.55 + (star.radius % 11.0) / 25.0;
                let c = star.color.map(|v| (v as f32 * strength).min(255.0) as u8);
                image.put_pixel(x as u32, y as u32, Rgb(c));
            }
        }
        let name = out_dir.join(format!("frame_{:04}.png", frame + 1));
        image.save(&name).with_context(|| format!("failed writing synthetic frame {}", name.display()))?;
    }
    Ok(())
}

struct Star { x: f32, y: f32, angle: f32, radius: f32, color: [u8; 3] }
fn unit(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u32 << 24) as f32
}
fn mountain_height(x: u32, width: u32, height: u32) -> u32 {
    let wave = ((x as f32 / width.max(1) as f32 * 19.0).sin() * 0.035 + (x as f32 / width.max(1) as f32 * 47.0).cos() * 0.018) * height as f32;
    ((height as f32 * 0.82 - wave).max(height as f32 * 0.72)) as u32
}
