use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use std::path::Path;

pub const FACE_NAMES: &[&str] = &[
    "neutral",
    "happy",
    "surprised",
    "scared",
    "angry",
    "sad",
    "talking",
];

pub fn load_png_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let img = image::open(path)
        .with_context(|| format!("failed to load texture {}", path.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Ok((w, h, img.into_raw()))
}

pub fn make_white_1x1() -> (u32, u32, Vec<u8>) {
    (1, 1, vec![255, 255, 255, 255])
}

/// Generates a crisp 256x256 transparent cartoon face decal (eyes, pupils, eyebrows, mouth).
/// Works cleanly on blocky characters (Video 1) and 2.5D stickman heads (Video 2).
pub fn generate_face_decal(expr: &str) -> (u32, u32, Vec<u8>) {
    let size = 256u32;
    let mut img = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));

    let white = Rgba([250, 250, 252, 255]);
    let black = Rgba([20, 20, 24, 255]);
    let dark_red = Rgba([165, 38, 42, 255]);
    let blush = Rgba([245, 130, 140, 140]);

    let lx = 84.0f32;
    let rx = 172.0f32;
    let ey = 104.0f32;

    match expr {
        "happy" => {
            // Big bright eyes with shiny highlights
            fill_circle(&mut img, lx, ey, 28.0, black);
            fill_circle(&mut img, lx, ey, 22.0, white);
            fill_circle(&mut img, lx + 2.0, ey + 2.0, 10.0, black);
            fill_circle(&mut img, lx + 6.0, ey - 4.0, 4.0, white);

            fill_circle(&mut img, rx, ey, 28.0, black);
            fill_circle(&mut img, rx, ey, 22.0, white);
            fill_circle(&mut img, rx - 2.0, ey + 2.0, 10.0, black);
            fill_circle(&mut img, rx + 2.0, ey - 4.0, 4.0, white);

            // Soft blush cheeks
            fill_ellipse(&mut img, 54.0, 146.0, 18.0, 10.0, blush);
            fill_ellipse(&mut img, 202.0, 146.0, 18.0, 10.0, blush);

            // Big cheerful smile (D-shape)
            fill_smile_d(&mut img, 128.0, 156.0, 46.0, 34.0, black, dark_red, white);
        }
        "surprised" => {
            // Wide round eyes + tiny pupils
            fill_circle(&mut img, lx, ey, 33.0, black);
            fill_circle(&mut img, lx, ey, 27.0, white);
            fill_circle(&mut img, lx, ey, 8.0, black);

            fill_circle(&mut img, rx, ey, 33.0, black);
            fill_circle(&mut img, rx, ey, 27.0, white);
            fill_circle(&mut img, rx, ey, 8.0, black);

            // High raised eyebrows
            draw_thick_line(&mut img, lx - 24.0, 52.0, lx + 22.0, 46.0, 8.0, black);
            draw_thick_line(&mut img, rx - 22.0, 46.0, rx + 24.0, 52.0, 8.0, black);

            // Round "O" mouth
            fill_ellipse(&mut img, 128.0, 178.0, 22.0, 28.0, black);
            fill_ellipse(&mut img, 128.0, 184.0, 13.0, 14.0, dark_red);
        }
        "scared" => {
            // Huge wide eyes + tiny jittery pupils + worried brows + screaming teeth mouth
            fill_circle(&mut img, lx, ey, 34.0, black);
            fill_circle(&mut img, lx, ey, 28.0, white);
            fill_circle(&mut img, lx + 3.0, ey + 2.0, 7.0, black);

            fill_circle(&mut img, rx, ey, 34.0, black);
            fill_circle(&mut img, rx, ey, 28.0, white);
            fill_circle(&mut img, rx - 3.0, ey - 2.0, 7.0, black);

            // Worried eyebrows angled up toward center
            draw_thick_line(&mut img, lx - 28.0, 62.0, lx + 22.0, 44.0, 9.0, black);
            draw_thick_line(&mut img, rx - 22.0, 44.0, rx + 28.0, 62.0, 9.0, black);

            // Wide screaming rectangle mouth with white teeth bars (classic Roblox panic!)
            fill_round_rect(&mut img, 80.0, 152.0, 176.0, 214.0, 14.0, black);
            fill_round_rect(&mut img, 90.0, 160.0, 166.0, 176.0, 5.0, white);
            fill_round_rect(&mut img, 90.0, 192.0, 166.0, 206.0, 5.0, white);
        }
        "angry" => {
            // Eyes with slanted angry eyebrows
            fill_circle(&mut img, lx, ey + 4.0, 28.0, black);
            fill_circle(&mut img, lx, ey + 4.0, 22.0, white);
            fill_circle(&mut img, lx + 4.0, ey + 4.0, 10.0, black);

            fill_circle(&mut img, rx, ey + 4.0, 28.0, black);
            fill_circle(&mut img, rx, ey + 4.0, 22.0, white);
            fill_circle(&mut img, rx - 4.0, ey + 4.0, 10.0, black);

            // Sharp V-brows
            draw_thick_line(&mut img, lx - 28.0, 58.0, lx + 26.0, 78.0, 11.0, black);
            draw_thick_line(&mut img, rx + 28.0, 58.0, rx - 26.0, 78.0, 11.0, black);

            // Gritted teeth frown
            fill_round_rect(&mut img, 84.0, 166.0, 172.0, 200.0, 10.0, black);
            fill_round_rect(&mut img, 92.0, 174.0, 164.0, 192.0, 4.0, white);
            draw_thick_line(&mut img, 92.0, 183.0, 164.0, 183.0, 3.0, black);
        }
        "sad" => {
            fill_circle(&mut img, lx, ey + 6.0, 26.0, black);
            fill_circle(&mut img, lx, ey + 6.0, 20.0, white);
            fill_circle(&mut img, lx, ey + 10.0, 9.0, black);

            fill_circle(&mut img, rx, ey + 6.0, 26.0, black);
            fill_circle(&mut img, rx, ey + 6.0, 20.0, white);
            fill_circle(&mut img, rx, ey + 10.0, 9.0, black);

            draw_thick_line(&mut img, lx - 26.0, 74.0, lx + 20.0, 56.0, 8.0, black);
            draw_thick_line(&mut img, rx - 20.0, 56.0, rx + 26.0, 74.0, 8.0, black);

            // Downward sad arc
            draw_arc(&mut img, 128.0, 198.0, 30.0, -2.5, -0.64, 9.0, black);
        }
        "talking" => {
            fill_circle(&mut img, lx, ey, 27.0, black);
            fill_circle(&mut img, lx, ey, 21.0, white);
            fill_circle(&mut img, lx, ey, 10.0, black);

            fill_circle(&mut img, rx, ey, 27.0, black);
            fill_circle(&mut img, rx, ey, 21.0, white);
            fill_circle(&mut img, rx, ey, 10.0, black);

            draw_thick_line(&mut img, lx - 22.0, 62.0, lx + 20.0, 60.0, 7.0, black);
            draw_thick_line(&mut img, rx - 20.0, 60.0, rx + 22.0, 62.0, 7.0, black);

            // Open talking mouth
            fill_ellipse(&mut img, 128.0, 174.0, 30.0, 22.0, black);
            fill_ellipse(&mut img, 128.0, 182.0, 18.0, 11.0, dark_red);
        }
        _ => {
            // "neutral"
            fill_circle(&mut img, lx, ey, 26.0, black);
            fill_circle(&mut img, lx, ey, 20.0, white);
            fill_circle(&mut img, lx, ey, 9.5, black);

            fill_circle(&mut img, rx, ey, 26.0, black);
            fill_circle(&mut img, rx, ey, 20.0, white);
            fill_circle(&mut img, rx, ey, 9.5, black);

            draw_thick_line(&mut img, lx - 20.0, 64.0, lx + 20.0, 64.0, 7.0, black);
            draw_thick_line(&mut img, rx - 20.0, 64.0, rx + 20.0, 64.0, 7.0, black);

            // Slight neutral/confident smile
            draw_arc(&mut img, 128.0, 152.0, 32.0, 0.55, 2.59, 9.0, black);
        }
    }

    (size, size, img.into_raw())
}

// ---------------- Crisp SDF 2D Drawing Primitives ----------------

fn blend_px(img: &mut RgbaImage, x: u32, y: u32, src: Rgba<u8>, coverage: f32) {
    if coverage <= 0.0 || x >= img.width() || y >= img.height() {
        return;
    }
    let sa = (src[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    let dst = img.get_pixel(x, y);
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        return;
    }
    let ch = |i: usize| -> u8 {
        let sc = src[i] as f32;
        let dc = dst[i] as f32;
        ((sc * sa + dc * da * (1.0 - sa)) / out_a).clamp(0.0, 255.0) as u8
    };
    img.put_pixel(
        x,
        y,
        Rgba([ch(0), ch(1), ch(2), (out_a * 255.0).clamp(0.0, 255.0) as u8]),
    );
}

fn fill_circle(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, col: Rgba<u8>) {
    let x0 = (cx - r - 2.0).max(0.0) as u32;
    let x1 = (cx + r + 2.0).min(img.width() as f32 - 1.0) as u32;
    let y0 = (cy - r - 2.0).max(0.0) as u32;
    let y1 = (cy + r + 2.0).min(img.height() as f32 - 1.0) as u32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 - cx).hypot(y as f32 - cy)) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            blend_px(img, x, y, col, cov);
        }
    }
}

fn fill_ellipse(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, col: Rgba<u8>) {
    let x0 = (cx - rx - 2.0).max(0.0) as u32;
    let x1 = (cx + rx + 2.0).min(img.width() as f32 - 1.0) as u32;
    let y0 = (cy - ry - 2.0).max(0.0) as u32;
    let y1 = (cy + ry + 2.0).min(img.height() as f32 - 1.0) as u32;
    let min_r = rx.min(ry);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let nx = (x as f32 - cx) / rx;
            let ny = (y as f32 - cy) / ry;
            let d = (nx.hypot(ny) - 1.0) * min_r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            blend_px(img, x, y, col, cov);
        }
    }
}

fn fill_round_rect(
    img: &mut RgbaImage,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    col: Rgba<u8>,
) {
    let cx = 0.5 * (x0 + x1);
    let cy = 0.5 * (y0 + y1);
    let bx = 0.5 * (x1 - x0) - r;
    let by = 0.5 * (y1 - y0) - r;
    let px0 = (x0 - 2.0).max(0.0) as u32;
    let px1 = (x1 + 2.0).min(img.width() as f32 - 1.0) as u32;
    let py0 = (y0 - 2.0).max(0.0) as u32;
    let py1 = (y1 + 2.0).min(img.height() as f32 - 1.0) as u32;
    for y in py0..=py1 {
        for x in px0..=px1 {
            let qx = (x as f32 - cx).abs() - bx;
            let qy = (y as f32 - cy).abs() - by;
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            blend_px(img, x, y, col, cov);
        }
    }
}

fn draw_thick_line(
    img: &mut RgbaImage,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    col: Rgba<u8>,
) {
    let r = thickness * 0.5;
    let min_x = (x0.min(x1) - r - 2.0).max(0.0) as u32;
    let max_x = (x0.max(x1) + r + 2.0).min(img.width() as f32 - 1.0) as u32;
    let min_y = (y0.min(y1) - r - 2.0).max(0.0) as u32;
    let max_y = (y0.max(y1) + r + 2.0).min(img.height() as f32 - 1.0) as u32;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len2 = (dx * dx + dy * dy).max(1e-6);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let t = (((x as f32 - x0) * dx + (y as f32 - y0) * dy) / len2).clamp(0.0, 1.0);
            let px = x0 + t * dx;
            let py = y0 + t * dy;
            let d = (x as f32 - px).hypot(y as f32 - py) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            blend_px(img, x, y, col, cov);
        }
    }
}

fn draw_arc(
    img: &mut RgbaImage,
    cx: f32,
    cy: f32,
    radius: f32,
    a0: f32,
    a1: f32,
    thickness: f32,
    col: Rgba<u8>,
) {
    let steps = 28;
    for i in 0..steps {
        let t0 = a0 + (a1 - a0) * (i as f32 / steps as f32);
        let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / steps as f32);
        draw_thick_line(
            img,
            cx + radius * t0.cos(),
            cy + radius * t0.sin(),
            cx + radius * t1.cos(),
            cy + radius * t1.sin(),
            thickness,
            col,
        );
    }
}

fn fill_smile_d(
    img: &mut RgbaImage,
    cx: f32,
    top_y: f32,
    rx: f32,
    ry: f32,
    outline: Rgba<u8>,
    tongue: Rgba<u8>,
    teeth: Rgba<u8>,
) {
    let x0 = (cx - rx - 4.0).max(0.0) as u32;
    let x1 = (cx + rx + 4.0).min(img.width() as f32 - 1.0) as u32;
    let y0 = (top_y - 4.0).max(0.0) as u32;
    let y1 = (top_y + ry + 4.0).min(img.height() as f32 - 1.0) as u32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let fy = y as f32;
            if fy < top_y {
                continue;
            }
            let nx = (x as f32 - cx) / rx;
            let ny = (fy - top_y) / ry;
            let d = (nx.hypot(ny) - 1.0) * rx.min(ry);
            if d < 1.0 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let col = if fy < top_y + 11.0 && d < -5.0 {
                    teeth
                } else if fy > top_y + ry * 0.55 && d < -5.0 {
                    tongue
                } else {
                    outline
                };
                blend_px(img, x, y, col, cov);
            }
        }
    }
}
