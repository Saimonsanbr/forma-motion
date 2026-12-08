use anyhow::{anyhow, Context, Result};
use image::{ImageBuffer, Rgba, RgbaImage};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::renderer::HeadlessRenderer;
use crate::scene::SceneDef;

pub fn save_single_frame(
    renderer: &mut HeadlessRenderer,
    scene: &SceneDef,
    t: f32,
    width: u32,
    height: u32,
    out_path: &Path,
) -> Result<()> {
    let t0 = Instant::now();
    let frame = renderer.render_frame(scene, t)?;
    let img: RgbaImage = ImageBuffer::from_raw(width, height, frame.rgba)
        .ok_or_else(|| anyhow!("failed to construct RGBA image"))?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    img.save(out_path)
        .with_context(|| format!("failed to save {}", out_path.display()))?;
    println!(
        "Rendered frame t={:.2}s ({}x{}) -> {} in {:.1} ms",
        t,
        width,
        height,
        out_path.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

pub fn render_storyboard(
    renderer: &mut HeadlessRenderer,
    scene: &SceneDef,
    tile_w: u32,
    tile_h: u32,
    cols: u32,
    rows: u32,
    out_path: &Path,
) -> Result<()> {
    let t0 = Instant::now();
    let count = (cols * rows).max(1);
    let pad = 6u32;
    let sheet_w = cols * tile_w + (cols + 1) * pad;
    let sheet_h = rows * tile_h + (rows + 1) * pad;

    let mut sheet = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([22, 24, 30, 255]));

    for idx in 0..count {
        let frac = if count == 1 {
            0.0
        } else {
            idx as f32 / (count - 1) as f32
        };
        let t = frac * scene.duration;
        let frame = renderer.render_frame(scene, t)?;
        let mut tile: RgbaImage = ImageBuffer::from_raw(tile_w, tile_h, frame.rgba)
            .ok_or_else(|| anyhow!("failed to construct tile image"))?;

        // Draw dark pill badge + timestamp label in top-left corner of tile
        let label = match &frame.camera.shot_label {
            Some(s) => format!("{:.2}s {}", t, s),
            None => format!("{:.2}s", t),
        };
        draw_badge(&mut tile, &label);

        let col = idx % cols;
        let row = idx / cols;
        let ox = pad + col * (tile_w + pad);
        let oy = pad + row * (tile_h + pad);
        image::imageops::overlay(&mut sheet, &tile, ox as i64, oy as i64);
    }

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    sheet
        .save(out_path)
        .with_context(|| format!("failed to save storyboard {}", out_path.display()))?;

    println!(
        "Storyboard {}x{} ({} frames, sheet {}x{}) -> {} in {:.1} ms",
        cols,
        rows,
        count,
        sheet_w,
        sheet_h,
        out_path.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

pub fn render_video_ffmpeg(
    renderer: &mut HeadlessRenderer,
    scene: &SceneDef,
    width: u32,
    height: u32,
    fps: u32,
    out_path: &Path,
    audio_path: Option<&Path>,
) -> Result<()> {
    let t0 = Instant::now();
    let total_frames = ((scene.duration * fps as f32).round() as u32).max(1);

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    // Use Apple VideoToolbox hardware H.264 on macOS, libx264 elsewhere
    let encoder_args: Vec<&str> = if cfg!(target_os = "macos") {
        vec!["-c:v", "h264_videotoolbox", "-b:v", "8M"]
    } else {
        vec!["-c:v", "libx264", "-preset", "fast", "-crf", "18"]
    };

    let size_arg = format!("{}x{}", width, height);
    let fps_arg = fps.to_string();

    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &size_arg,
        "-r",
        &fps_arg,
        "-i",
        "-",
    ]);

    if let Some(audio) = audio_path {
        cmd.arg("-i").arg(audio);
    }

    cmd.args(&encoder_args)
        .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"]);

    if audio_path.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
    }

    cmd.arg(out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());

    let mut child = cmd
        .spawn()
        .context("failed to spawn ffmpeg (is ffmpeg installed on PATH?)")?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("failed to open ffmpeg stdin"))?;

    for f in 0..total_frames {
        let t = f as f32 / fps as f32;
        let frame = renderer.render_frame(scene, t)?;
        stdin
            .write_all(&frame.rgba)
            .with_context(|| format!("failed to pipe frame {}/{} to ffmpeg", f + 1, total_frames))?;
    }
    drop(stdin);

    let status = child.wait()?;
    if !status.success() {
        return Err(anyhow!("ffmpeg exited with status {}", status));
    }

    let elapsed = t0.elapsed().as_secs_f64();
    println!(
        "Rendered {} frames ({}x{} @ {}fps) -> {} in {:.2}s ({:.1} fps)",
        total_frames,
        width,
        height,
        fps,
        out_path.display(),
        elapsed,
        total_frames as f64 / elapsed.max(1e-6)
    );
    Ok(())
}

// ---------------- Tiny 5x7 bitmap font for storyboard labels ----------------

fn draw_badge(img: &mut RgbaImage, text: &str) {
    let scale = 2u32;
    let char_w = 6 * scale;
    let char_h = 7 * scale;
    let pad_x = 8u32;
    let pad_y = 6u32;
    let max_chars = ((img.width().saturating_sub(pad_x * 2 + 12)) / char_w) as usize;
    let text_upper: String = text.to_uppercase().chars().take(max_chars).collect();

    let box_w = (text_upper.len() as u32 * char_w + pad_x * 2).min(img.width());
    let box_h = (char_h + pad_y * 2).min(img.height());

    for y in 6..(6 + box_h).min(img.height()) {
        for x in 6..(6 + box_w).min(img.width()) {
            let p = img.get_pixel(x, y);
            let blend = |c: u8| ((c as u16 * 35 + 12 * 65) / 100) as u8;
            img.put_pixel(x, y, Rgba([blend(p[0]), blend(p[1]), blend(p[2]), 255]));
        }
    }

    let mut cx = 6 + pad_x;
    let cy = 6 + pad_y;
    for ch in text_upper.chars() {
        let glyph = glyph_5x7(ch);
        for (row_idx, &bits) in glyph.iter().enumerate() {
            for col_idx in 0..5u32 {
                if (bits >> (4 - col_idx)) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = cx + col_idx * scale + dx;
                            let py = cy + row_idx as u32 * scale + dy;
                            if px < img.width() && py < img.height() {
                                img.put_pixel(px, py, Rgba([248, 250, 252, 255]));
                            }
                        }
                    }
                }
            }
        }
        cx += char_w;
    }
}

fn glyph_5x7(c: char) -> [u8; 7] {
    match c {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '-' | '_' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        _ => [0x00; 7],
    }
}
