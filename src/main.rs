mod anim;
mod geometry;
mod output;
mod overlay;
mod renderer;
mod scene;
mod texture;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

use crate::renderer::HeadlessRenderer;
use crate::scene::SceneDef;

#[derive(Parser)]
#[command(
    name = "forma-motion",
    version,
    about = "Lightweight headless 3D animation & rendering engine (wgpu) for AI agents"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Render a single frame at time `t` to PNG
    Frame {
        scene: PathBuf,
        #[arg(short, long, default_value = "frame.png")]
        out: PathBuf,
        #[arg(short, long, default_value_t = 0.0)]
        time: f32,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
    },
    /// Render a multi-frame storyboard contact sheet PNG for rapid AI inspection
    Storyboard {
        scene: PathBuf,
        #[arg(short, long, default_value = "storyboard.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 3)]
        cols: u32,
        #[arg(long, default_value_t = 3)]
        rows: u32,
        /// Per-tile width in pixels (default: 360 for 9:16 Shorts)
        #[arg(long, default_value_t = 360)]
        width: u32,
        /// Per-tile height in pixels (default: 640 for 9:16 Shorts)
        #[arg(long, default_value_t = 640)]
        height: u32,
    },
    /// Render full animation directly to MP4 via ffmpeg pipe (zero intermediate PNGs)
    Render {
        scene: PathBuf,
        #[arg(short, long, default_value = "output.mp4")]
        out: PathBuf,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        fps: Option<u32>,
        /// Optional audio file (mp3/wav/m4a) to mux into the output MP4
        #[arg(long)]
        audio: Option<PathBuf>,
    },
}

fn load_scene(path: &Path) -> Result<(SceneDef, PathBuf)> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read scene file {}", path.display()))?;
    let def: SceneDef = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse scene JSON {}", path.display()))?;
    let base_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    Ok((def, base_dir))
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Frame {
            scene: scene_path,
            out,
            time,
            width,
            height,
        } => {
            let (def, base_dir) = load_scene(&scene_path)?;
            let w = width.unwrap_or(def.width);
            let h = height.unwrap_or(def.height);
            let mut renderer = HeadlessRenderer::new(&def, &base_dir, w, h)?;
            output::save_single_frame(&mut renderer, &def, time, w, h, &out)?;
        }
        Commands::Storyboard {
            scene: scene_path,
            out,
            cols,
            rows,
            width,
            height,
        } => {
            let (def, base_dir) = load_scene(&scene_path)?;
            let mut renderer = HeadlessRenderer::new(&def, &base_dir, width, height)?;
            output::render_storyboard(&mut renderer, &def, width, height, cols, rows, &out)?;
        }
        Commands::Render {
            scene: scene_path,
            out,
            width,
            height,
            fps,
            audio,
        } => {
            let (def, base_dir) = load_scene(&scene_path)?;
            let w = width.unwrap_or(def.width);
            let h = height.unwrap_or(def.height);
            let f = fps.unwrap_or(def.fps);
            let resolved_audio: Option<PathBuf> = audio.or_else(|| {
                def.audio.as_ref().map(|a| {
                    let p = Path::new(a);
                    if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        base_dir.join(p)
                    }
                })
            });
            let mut renderer = HeadlessRenderer::new(&def, &base_dir, w, h)?;
            output::render_video_ffmpeg(
                &mut renderer,
                &def,
                w,
                h,
                f,
                &out,
                resolved_audio.as_deref(),
            )?;
        }
    }

    Ok(())
}
