use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use anyhow::{anyhow, Context, Result};
use std::path::Path;

use crate::scene::OverlayDef;

pub struct OverlayEngine {
    font: FontVec,
}

impl OverlayEngine {
    pub fn new(custom_font: Option<&str>, base_dir: &Path) -> Result<Self> {
        let font_bytes = if let Some(rel) = custom_font {
            let p = if Path::new(rel).is_absolute() {
                Path::new(rel).to_path_buf()
            } else {
                base_dir.join(rel)
            };
            std::fs::read(&p).with_context(|| format!("failed to read font {}", p.display()))?
        } else {
            load_system_bold_font()?
        };

        let font = FontVec::try_from_vec(font_bytes)
            .map_err(|_| anyhow!("failed to parse TrueType font"))?;
        Ok(Self { font })
    }

    pub fn draw_overlays(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        overlays: &[OverlayDef],
        t: f32,
    ) {
        for ov in overlays {
            match ov {
                OverlayDef::Badge {
                    text,
                    x,
                    y,
                    font_size,
                    bg,
                    fg,
                    pulse_dot,
                    start,
                    end,
                } => {
                    if !is_active(t, *start, *end) {
                        continue;
                    }
                    let px_size = (font_size * h as f32).max(10.0);
                    let text_w = self.measure_text_width(text, px_size);
                    let pad_x = (px_size * 0.45).round() as i32;
                    let pad_y = (px_size * 0.28).round() as i32;
                    let dot_space = if *pulse_dot {
                        (px_size * 0.72).round() as i32
                    } else {
                        0
                    };
                    let box_w = text_w.ceil() as i32 + pad_x * 2 + dot_space;
                    let box_h = px_size.ceil() as i32 + pad_y * 2;
                    let bx = (*x * w as f32).round() as i32;
                    let by = (*y * h as f32).round() as i32;

                    fill_rect(rgba, w, h, bx, by, box_w, box_h, to_rgba(*bg, 0.95));

                    if *pulse_dot {
                        let pulse = 0.55 + 0.45 * (t * 6.0).sin();
                        let dot_r = (px_size * 0.24).max(3.0);
                        let cx = bx as f32 + pad_x as f32 + dot_r;
                        let cy = by as f32 + box_h as f32 * 0.5;
                        fill_circle(rgba, w, h, cx, cy, dot_r, to_rgba(*fg, pulse));
                    }

                    let tx = bx + pad_x + dot_space;
                    let ty = by + pad_y;
                    self.draw_text(rgba, w, h, text, tx as f32, ty as f32, px_size, to_rgba(*fg, 1.0), None);
                }

                OverlayDef::Banner {
                    text,
                    y,
                    height,
                    font_size,
                    bg,
                    fg,
                    tag,
                    tag_bg,
                    tag_fg,
                    start,
                    end,
                } => {
                    if !is_active(t, *start, *end) {
                        continue;
                    }
                    let by = (*y * h as f32).round() as i32;
                    let bh = (*height * h as f32).round().max(16.0) as i32;
                    let px_size = (font_size * h as f32).max(10.0);

                    fill_rect(rgba, w, h, 0, by, w as i32, bh, to_rgba(*bg, 0.96));

                    let mut text_x = (w as f32 * 0.035).round() as i32;
                    if let Some(tag_str) = tag {
                        let tag_px = (px_size * 0.95).max(10.0);
                        let tag_w = self.measure_text_width(tag_str, tag_px).ceil() as i32;
                        let pad = (tag_px * 0.5).round() as i32;
                        let box_w = tag_w + pad * 2;
                        fill_rect(rgba, w, h, 0, by, box_w, bh, to_rgba(*tag_bg, 1.0));
                        let tag_ty = by as f32 + (bh as f32 - tag_px) * 0.5;
                        self.draw_text(
                            rgba,
                            w,
                            h,
                            tag_str,
                            pad as f32,
                            tag_ty,
                            tag_px,
                            to_rgba(*tag_fg, 1.0),
                            None,
                        );
                        text_x = box_w + (w as f32 * 0.028).round() as i32;
                    }

                    let ty = by as f32 + (bh as f32 - px_size) * 0.5;
                    self.draw_text(
                        rgba,
                        w,
                        h,
                        text,
                        text_x as f32,
                        ty,
                        px_size,
                        to_rgba(*fg, 1.0),
                        None,
                    );
                }

                OverlayDef::Ticker {
                    text,
                    y,
                    height,
                    font_size,
                    bg,
                    fg,
                    speed,
                    clock,
                    clock_bg,
                    start,
                    end,
                } => {
                    if !is_active(t, *start, *end) {
                        continue;
                    }
                    let by = (*y * h as f32).round() as i32;
                    let bh = (*height * h as f32).round().max(16.0) as i32;
                    let px_size = (font_size * h as f32).max(10.0);

                    // Background bar
                    fill_rect(rgba, w, h, 0, by, w as i32, bh, to_rgba(*bg, 0.94));

                    // Compute seamless scrolling marquee
                    let loop_text = format!("{}   •   ", text.trim());
                    let seg_w = self.measure_text_width(&loop_text, px_size).max(32.0);
                    let scroll_px = (t * speed * w as f32).rem_euclid(seg_w);
                    let ty = by as f32 + (bh as f32 - px_size) * 0.5;

                    let mut cur_x = -scroll_px;
                    while cur_x < w as f32 + seg_w {
                        self.draw_text(
                            rgba,
                            w,
                            h,
                            &loop_text,
                            cur_x,
                            ty,
                            px_size,
                            to_rgba(*fg, 1.0),
                            None,
                        );
                        cur_x += seg_w;
                    }

                    // Optional fixed clock box on the left (drawn on top of ticker text so text slides under it!)
                    if let Some(clk) = clock {
                        let clk_w = self.measure_text_width(clk, px_size).ceil() as i32;
                        let pad = (px_size * 0.48).round() as i32;
                        let box_w = clk_w + pad * 2;
                        fill_rect(rgba, w, h, 0, by, box_w, bh, to_rgba(*clock_bg, 1.0));
                        self.draw_text(
                            rgba,
                            w,
                            h,
                            clk,
                            pad as f32,
                            ty,
                            px_size,
                            [255, 255, 255, 255],
                            None,
                        );
                    }
                }

                OverlayDef::Caption {
                    text,
                    y,
                    font_size,
                    fg,
                    outline,
                    start,
                    end,
                } => {
                    if !is_active(t, *start, *end) {
                        continue;
                    }
                    let px_size = (font_size * h as f32).max(12.0);
                    let tw = self.measure_text_width(text, px_size);
                    let tx = (w as f32 - tw) * 0.5;
                    let ty = *y * h as f32;
                    self.draw_text(
                        rgba,
                        w,
                        h,
                        text,
                        tx,
                        ty,
                        px_size,
                        to_rgba(*fg, 1.0),
                        Some(to_rgba(*outline, 1.0)),
                    );
                }
            }
        }
    }

    pub fn draw_pip_label(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        text: &str,
        pip_x: i32,
        pip_y: i32,
        pip_w: i32,
        pip_h: i32,
    ) {
        let px_size = (pip_h as f32 * 0.068).clamp(9.0, 22.0);
        let bar_h = (px_size * 1.45).round() as i32;
        let by = pip_y + pip_h - bar_h;
        fill_rect(rgba, w, h, pip_x, by, pip_w, bar_h, [10, 12, 16, 175]);
        let tx = pip_x as f32 + px_size * 0.4;
        let ty = by as f32 + (bar_h as f32 - px_size) * 0.5;
        self.draw_text(rgba, w, h, text, tx, ty, px_size, [242, 246, 250, 255], None);
    }

    fn measure_text_width(&self, text: &str, px_size: f32) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(px_size));
        let mut width = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(p) = prev {
                width += scaled.kern(p, gid);
            }
            width += scaled.h_advance(gid);
            prev = Some(gid);
        }
        width
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        text: &str,
        x: f32,
        y: f32,
        px_size: f32,
        color: [u8; 4],
        outline: Option<[u8; 4]>,
    ) {
        if let Some(out_col) = outline {
            let r = (px_size * 0.075).max(1.5);
            let offsets = [
                (-r, 0.0),
                (r, 0.0),
                (0.0, -r),
                (0.0, r),
                (-r * 0.7, -r * 0.7),
                (r * 0.7, -r * 0.7),
                (-r * 0.7, r * 0.7),
                (r * 0.7, r * 0.7),
            ];
            for (ox, oy) in offsets {
                self.draw_text_pass(rgba, w, h, text, x + ox, y + oy, px_size, out_col);
            }
        }
        self.draw_text_pass(rgba, w, h, text, x, y, px_size, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_pass(
        &self,
        rgba: &mut [u8],
        w: u32,
        h: u32,
        text: &str,
        x: f32,
        y: f32,
        px_size: f32,
        color: [u8; 4],
    ) {
        let scaled = self.font.as_scaled(PxScale::from(px_size));
        let baseline_y = y + scaled.ascent();
        let mut caret_x = x;
        let mut prev = None;

        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(p) = prev {
                caret_x += scaled.kern(p, gid);
            }
            let glyph = gid.with_scale_and_position(
                PxScale::from(px_size),
                ab_glyph::point(caret_x, baseline_y),
            );
            if let Some(outlined) = self.font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                        blend_pixel(rgba, w, px as u32, py as u32, color, cov);
                    }
                });
            }
            caret_x += scaled.h_advance(gid);
            prev = Some(gid);
        }
    }
}

fn load_system_bold_font() -> Result<Vec<u8>> {
    let candidates = [
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "C:\\Windows\\Fonts\\arialbd.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Ok(bytes);
        }
    }
    Err(anyhow!(
        "No system TrueType font found; please set \"font\": \"path/to/font.ttf\" in your scene JSON"
    ))
}

fn is_active(t: f32, start: Option<f32>, end: Option<f32>) -> bool {
    start.map_or(true, |s| t >= s) && end.map_or(true, |e| t <= e)
}

fn to_rgba(c: [f32; 3], a: f32) -> [u8; 4] {
    [
        (c[0].clamp(0.0, 1.0) * 255.0) as u8,
        (c[1].clamp(0.0, 1.0) * 255.0) as u8,
        (c[2].clamp(0.0, 1.0) * 255.0) as u8,
        (a.clamp(0.0, 1.0) * 255.0) as u8,
    ]
}

fn blend_pixel(rgba: &mut [u8], w: u32, x: u32, y: u32, src: [u8; 4], cov: f32) {
    let sa = (src[3] as f32 / 255.0) * cov.clamp(0.0, 1.0);
    if sa <= 1e-4 {
        return;
    }
    let idx = ((y * w + x) * 4) as usize;
    let inv = 1.0 - sa;
    rgba[idx] = (src[0] as f32 * sa + rgba[idx] as f32 * inv).clamp(0.0, 255.0) as u8;
    rgba[idx + 1] = (src[1] as f32 * sa + rgba[idx + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
    rgba[idx + 2] = (src[2] as f32 * sa + rgba[idx + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
    rgba[idx + 3] = 255;
}

pub fn fill_rect(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    x: i32,
    y: i32,
    rw: i32,
    rh: i32,
    col: [u8; 4],
) {
    let x0 = x.max(0).min(w as i32) as u32;
    let x1 = (x + rw).max(0).min(w as i32) as u32;
    let y0 = y.max(0).min(h as i32) as u32;
    let y1 = (y + rh).max(0).min(h as i32) as u32;
    for py in y0..y1 {
        for px in x0..x1 {
            blend_pixel(rgba, w, px, py, col, 1.0);
        }
    }
}

fn fill_circle(rgba: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, col: [u8; 4]) {
    let x0 = (cx - r - 1.5).max(0.0) as u32;
    let x1 = (cx + r + 1.5).min(w as f32 - 1.0) as u32;
    let y0 = (cy - r - 1.5).max(0.0) as u32;
    let y1 = (cy + r + 1.5).min(h as f32 - 1.0) as u32;
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = (px as f32 - cx).hypot(py as f32 - cy) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(rgba, w, px, py, col, cov);
            }
        }
    }
}

/// Blits a rendered PiP RGBA image onto the main frame with an optional colored border.
#[allow(clippy::too_many_arguments)]
pub fn composite_pip(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
    ox: i32,
    oy: i32,
    border: u32,
    border_color: [f32; 3],
) {
    if border > 0 {
        let b = border as i32;
        fill_rect(
            dst,
            dst_w,
            dst_h,
            ox - b,
            oy - b,
            src_w as i32 + b * 2,
            src_h as i32 + b * 2,
            to_rgba(border_color, 1.0),
        );
    }

    for sy in 0..src_h {
        let dy = oy + sy as i32;
        if dy < 0 || dy >= dst_h as i32 {
            continue;
        }
        for sx in 0..src_w {
            let dx = ox + sx as i32;
            if dx < 0 || dx >= dst_w as i32 {
                continue;
            }
            let s_idx = ((sy * src_w + sx) * 4) as usize;
            let d_idx = ((dy as u32 * dst_w + dx as u32) * 4) as usize;
            dst[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
        }
    }
}
