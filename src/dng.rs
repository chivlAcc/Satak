use anyhow::{anyhow, Context, Result};
use image::{ImageBuffer, Rgb, Rgb32FImage};
use rawloader::{RawImage, RawImageData};
use std::path::Path;

pub fn decode(path: &Path) -> Result<Rgb32FImage> {
    let raw = rawloader::decode_file(path)
        .with_context(|| format!("DNG decode failed for {}; check file integrity and whether this DNG variant is supported", path.display()))?;
    let width = u32::try_from(raw.width).context("DNG width exceeds supported image dimensions")?;
    let height = u32::try_from(raw.height).context("DNG height exceeds supported image dimensions")?;
    anyhow::ensure!(width > 0 && height > 0, "DNG {} has zero dimensions", path.display());
    let pixel_count = raw.width.checked_mul(raw.height).ok_or_else(|| anyhow!("DNG dimensions overflow addressable memory"))?;
    let sample_count = pixel_count.checked_mul(raw.cpp).ok_or_else(|| anyhow!("DNG sample count overflows addressable memory"))?;

    match &raw.data {
        RawImageData::Integer(samples) => {
            anyhow::ensure!(samples.len() == sample_count, "DNG {} metadata declares {sample_count} samples but decoder returned {}", path.display(), samples.len());
            convert_samples(&raw, samples, width, height)
        }
        RawImageData::Float(samples) => {
            anyhow::ensure!(samples.len() == sample_count, "DNG {} metadata declares {sample_count} samples but decoder returned {}", path.display(), samples.len());
            convert_samples(&raw, samples, width, height)
        }
    }
}

trait SensorSample: Copy {
    fn to_f32(self) -> f32;
}
impl SensorSample for u16 { fn to_f32(self) -> f32 { self as f32 } }
impl SensorSample for f32 { fn to_f32(self) -> f32 { self } }

fn convert_samples<T: SensorSample>(raw: &RawImage, samples: &[T], width: u32, height: u32) -> Result<Rgb32FImage> {
    anyhow::ensure!(raw.cpp == 1 || raw.cpp == 3, "DNG has unsupported {}-component pixel data; expected Bayer (1) or RGB (3)", raw.cpp);
    let capacity = (raw.width as usize).checked_mul(raw.height as usize).and_then(|n| n.checked_mul(3))
        .ok_or_else(|| anyhow!("DNG RGB output dimensions overflow addressable memory"))?;
    let mut output = Vec::new();
    output.try_reserve_exact(capacity).map_err(|e| anyhow!("cannot allocate DNG RGB output: {e}; reduce image size or available workload"))?;
    let gains = normalized_white_balance(raw);

    if raw.cpp == 3 {
        for pixel in samples.chunks_exact(3) {
            for channel in 0..3 {
                output.push(normalize(pixel[channel].to_f32(), raw.blacklevels[channel], raw.whitelevels[channel]) * gains[channel]);
            }
        }
    } else {
        anyhow::ensure!(raw.cfa.width == 2 && raw.cfa.height == 2,
            "DNG CFA pattern {}x{} is not a 2x2 Bayer layout; this Satak release only converts 2x2 CFA RAW data",
            raw.cfa.width, raw.cfa.height);
        anyhow::ensure!(raw.width >= 2 && raw.height >= 2, "DNG Bayer image must be at least 2x2 pixels");
        for y in 0..raw.height {
            for x in 0..raw.width {
                for channel in 0..3 {
                    let mut sum = 0.0f32;
                    let mut count = 0u32;
                    let y0 = y.saturating_sub(1);
                    let y1 = (y + 1).min(raw.height - 1);
                    let x0 = x.saturating_sub(1);
                    let x1 = (x + 1).min(raw.width - 1);
                    for sy in y0..=y1 {
                        for sx in x0..=x1 {
                            let color = raw.cfa.color_at(sy, sx);
                            let mapped = if color == 3 { 1 } else { color };
                            if mapped == channel {
                                let idx = sy * raw.width + sx;
                                let black = raw.blacklevels[color.min(3)];
                                let white = raw.whitelevels[color.min(3)];
                                sum += normalize(samples[idx].to_f32(), black, white);
                                count += 1;
                            }
                        }
                    }
                    // Very small/edge crops may have no neighbor of a requested channel;
                    // use the current sensor value rather than generating NaN or black.
                    let value = if count == 0 {
                        let idx = y * raw.width + x;
                        let color = raw.cfa.color_at(y, x).min(3);
                        normalize(samples[idx].to_f32(), raw.blacklevels[color], raw.whitelevels[color])
                    } else { sum / count as f32 };
                    output.push(value * gains[channel]);
                }
            }
        }
        apply_camera_color_matrix(raw, &mut output)?;
    }
    ImageBuffer::<Rgb<f32>, _>::from_raw(width, height, output)
        .ok_or_else(|| anyhow!("could not construct RGB image from decoded DNG {}", raw.model))
}

fn normalize(value: f32, black: u16, white: u16) -> f32 {
    let span = white.saturating_sub(black).max(1) as f32;
    ((value - black as f32) / span).clamp(0.0, 1.0)
}

fn normalized_white_balance(raw: &RawImage) -> [f32; 3] {
    let source = raw.wb_coeffs;
    let maximum = source[..3].iter().copied().filter(|v| v.is_finite() && *v > 0.0).fold(0.0f32, f32::max);
    if maximum == 0.0 { return [1.0; 3]; }
    let mut result = [1.0; 3];
    for channel in 0..3 {
        let gain = source[channel];
        if gain.is_finite() && gain > 0.0 { result[channel] = gain / maximum; }
    }
    result
}

fn apply_camera_color_matrix(raw: &RawImage, rgb: &mut [f32]) -> Result<()> {
    let matrix = raw.cam_to_xyz_normalized();
    anyhow::ensure!(matrix.iter().flatten().all(|v| v.is_finite()),
        "DNG {} has invalid color-matrix metadata", raw.model);
    for pixel in rgb.chunks_exact_mut(3) {
        let camera = [pixel[0], pixel[1], pixel[2], 0.0];
        let xyz: [f32; 3] = std::array::from_fn(|row| {
            (0..4).map(|col| matrix[row][col] * camera[col]).sum()
        });
        // CIE XYZ D65 to linear sRGB. Clamp only negative out-of-gamut values;
        // positive highlights remain above 1.0 for the stacker's soft shoulder.
        let srgb = [
            3.2406 * xyz[0] - 1.5372 * xyz[1] - 0.4986 * xyz[2],
            -0.9689 * xyz[0] + 1.8758 * xyz[1] + 0.0415 * xyz[2],
            0.0557 * xyz[0] - 0.2040 * xyz[1] + 1.0570 * xyz[2],
        ];
        anyhow::ensure!(srgb.iter().all(|v| v.is_finite()),
            "DNG {} color conversion produced invalid pixel values", raw.model);
        pixel.copy_from_slice(&srgb.map(|v| v.max(0.0)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn black_level_maps_to_black_and_white_level_to_full_scale() {
        assert_eq!(normalize(64.0, 64, 4095), 0.0);
        assert_eq!(normalize(4095.0, 64, 4095), 1.0);
    }
}
