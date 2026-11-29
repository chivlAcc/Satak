use crate::{cli::BlendMode, input::Frame};
use anyhow::{anyhow, Context, Result};
use image::{codecs::jpeg::JpegEncoder, ImageBuffer, ImageFormat, Rgb, RgbImage};
use indicatif::{ProgressBar, ProgressStyle};
use std::{fs::File, io::BufWriter, path::Path};

pub fn stack(frames: &[Frame], output: &Path, mode: BlendMode, decay: f32, quality: u8, skip_errors: bool) -> Result<()> {
    anyhow::ensure!(decay.is_finite() && decay > 0.0 && decay <= 1.0, "--decay must be finite and in (0, 1]");
    anyhow::ensure!((1..=100).contains(&quality), "--quality must be in 1..=100");
    let format = output_format(output)?;
    let mut dims = None;
    let mut acc: Vec<f32> = Vec::new();
    let mut blended = 0usize;
    let bar = ProgressBar::new(frames.len() as u64);
    bar.set_style(ProgressStyle::with_template("[{pos}/{len}] {bar:40.cyan/blue} ETA {eta} {msg}")?);
    for frame in frames {
        bar.set_message(frame.key.clone());
        let decoded = decode_frame(frame);
        let img = match decoded {
            Ok(img) => img,
            Err(e) if skip_errors => { eprintln!("warning: {e:#}; skipped"); bar.inc(1); continue; },
            Err(e) => return Err(e),
        };
        let (w, h) = (img.width(), img.height());
        if let Some((expected_w, expected_h)) = dims {
            if (w, h) != (expected_w, expected_h) {
                let e = anyhow!("dimension mismatch for {}: got {}x{}, expected {}x{}", frame.key, w, h, expected_w, expected_h);
                if skip_errors { eprintln!("warning: {e}; skipped"); bar.inc(1); continue; }
                return Err(e);
            }
        } else {
            let len = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(3)).ok_or_else(|| anyhow!("image dimensions overflow addressable memory for {}x{}", w, h))?;
            acc.try_reserve_exact(len).map_err(|e| anyhow!("cannot allocate {len} accumulator channels for {}x{} image: {e}; reduce image dimensions or available workload", w, h))?;
            acc.resize(len, 0.0);
            dims = Some((w, h));
        }
        let pixels = img.into_raw();
        for (a, px) in acc.iter_mut().zip(pixels) {
            *a = match mode { BlendMode::Lighten => a.max(px), BlendMode::Comet => (*a * decay).max(px) };
        }
        blended += 1;
        bar.inc(1);
    }
    bar.finish_and_clear();
    anyhow::ensure!(blended > 0, "no frames could be blended; all frames were invalid or skipped");
    let (w, h) = dims.ok_or_else(|| anyhow!("no frame established output dimensions"))?;
    let mut rgb8 = Vec::new();
    let mut rgb16 = Vec::new();
    if matches!(format, ImageFormat::Tiff) {
        rgb16.try_reserve_exact(acc.len()).map_err(|e| anyhow!("cannot allocate 16-bit output: {e}"))?;
        rgb16.extend(acc.iter().map(|v| (soft_highlight_rolloff(*v).clamp(0.0, 1.0) * 65535.0).round() as u16));
        let image: ImageBuffer<Rgb<u16>, Vec<u16>> = ImageBuffer::<Rgb<u16>, _>::from_raw(w, h, rgb16).ok_or_else(|| anyhow!("could not construct TIFF output image"))?;
        image.save_with_format(output, ImageFormat::Tiff).with_context(|| format!("failed encoding TIFF {}", output.display()))?;
    } else {
        rgb8.try_reserve_exact(acc.len()).map_err(|e| anyhow!("cannot allocate 8-bit output: {e}"))?;
        rgb8.extend(acc.iter().map(|v| (soft_highlight_rolloff(*v).clamp(0.0, 1.0) * 255.0).round() as u8));
        let image: RgbImage = ImageBuffer::<Rgb<u8>, _>::from_raw(w, h, rgb8).ok_or_else(|| anyhow!("could not construct output image"))?;
        if matches!(format, ImageFormat::Jpeg) {
            let file = File::create(output).with_context(|| format!("cannot create output {}", output.display()))?;
            JpegEncoder::new_with_quality(BufWriter::new(file), quality).encode_image(&image).with_context(|| format!("failed encoding JPEG {}", output.display()))?;
        } else {
            image.save_with_format(output, format).with_context(|| format!("failed encoding output {}", output.display()))?;
        }
    }
    Ok(())
}

fn decode_frame(frame: &Frame) -> Result<image::Rgb32FImage> {
    let extension = frame.key.rsplit("::").next().unwrap_or(&frame.key)
        .rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if extension == "dng" {
        crate::dng::decode(&frame.path)
    } else {
        image::open(&frame.path)
            .map(image::DynamicImage::into_rgb32f)
            .with_context(|| format!("failed to decode image {}; the file may be corrupt or unsupported", frame.key))
    }
}

/// A soft shoulder affects only values above the knee. It preserves black and
/// shadow values, but rolls off bright values smoothly before integer encoding.
fn soft_highlight_rolloff(value: f32) -> f32 {
    const KNEE: f32 = 0.68;
    const SHOULDER: f32 = 0.28;
    if !value.is_finite() { return 0.0; }
    let value = value.max(0.0);
    if value <= KNEE { value }
    else { KNEE + SHOULDER * (1.0 - (-(value - KNEE) / SHOULDER).exp()) }
}

pub fn validate_output(path: &Path) -> Result<()> {
    output_format(path).map(|_| ())
}

fn output_format(path: &Path) -> Result<ImageFormat> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg"|"jpeg" => Ok(ImageFormat::Jpeg), "png" => Ok(ImageFormat::Png),
        "tif"|"tiff" => Ok(ImageFormat::Tiff), "webp" => Ok(ImageFormat::WebP), "bmp" => Ok(ImageFormat::Bmp),
        _ => Err(anyhow!("unsupported output extension for {}; use jpg, jpeg, png, tif, tiff, webp, or bmp", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_extensions_case_insensitively() {
        for (name, expected) in [
            ("x.JPG", ImageFormat::Jpeg), ("x.png", ImageFormat::Png),
            ("x.TIFF", ImageFormat::Tiff), ("x.webp", ImageFormat::WebP),
            ("x.bmp", ImageFormat::Bmp),
        ] {
            assert_eq!(output_format(Path::new(name)).unwrap(), expected);
        }
    }

    #[test]
    fn rejects_unknown_output_extension() {
        assert!(output_format(Path::new("out.raw")).is_err());
        assert!(output_format(Path::new("output")).is_err());
    }

    #[test]
    fn highlight_shoulder_leaves_shadows_and_black_unchanged() {
        for value in [0.0, 0.01, 0.25, 0.68] {
            assert_eq!(soft_highlight_rolloff(value), value);
        }
    }

    #[test]
    fn highlight_shoulder_is_monotonic_and_reduces_peak_without_hard_clipping() {
        let knee = soft_highlight_rolloff(0.68);
        let bright = soft_highlight_rolloff(0.90);
        let peak = soft_highlight_rolloff(1.0);
        assert!(bright > knee && peak > bright);
        assert!(peak < 1.0 && peak > 0.8);
    }
}
