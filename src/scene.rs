use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct SceneDef {
    #[serde(default = "default_duration")]
    pub duration: f32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default)]
    pub sky: SkyDef,
    #[serde(default)]
    pub light: LightDef,
    #[serde(default)]
    pub shots: Vec<ShotDef>,
    #[serde(default)]
    pub nodes: Vec<NodeDef>,
    #[serde(default)]
    pub constraints: Vec<ConstraintDef>,
    /// Optional Picture-in-Picture sub-scenes composited onto the main frame.
    #[serde(default)]
    pub pip: Vec<PipDef>,
    /// Optional 2D broadcast/Shorts overlays (badges, banners, scrolling ticker, captions).
    #[serde(default)]
    pub overlays: Vec<OverlayDef>,
    /// Optional TrueType font path (.ttf) for overlays; auto-discovers system bold font if omitted.
    #[serde(default)]
    pub font: Option<String>,
    /// Optional audio track path to mux into MP4 output during `render`.
    #[serde(default)]
    pub audio: Option<String>,
}

fn default_duration() -> f32 {
    5.0
}
fn default_fps() -> u32 {
    30
}
fn default_width() -> u32 {
    540
}
fn default_height() -> u32 {
    960
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkyDef {
    #[serde(default = "default_sky_top")]
    pub top: [f32; 3],
    #[serde(default = "default_sky_horizon")]
    pub horizon: [f32; 3],
    #[serde(default = "default_sky_ground")]
    pub ground: [f32; 3],
}

fn default_sky_top() -> [f32; 3] {
    [0.14, 0.42, 0.88]
}
fn default_sky_horizon() -> [f32; 3] {
    [0.62, 0.82, 0.98]
}
fn default_sky_ground() -> [f32; 3] {
    [0.24, 0.22, 0.20]
}

impl Default for SkyDef {
    fn default() -> Self {
        Self {
            top: default_sky_top(),
            horizon: default_sky_horizon(),
            ground: default_sky_ground(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LightDef {
    #[serde(default = "default_sun_dir")]
    pub sun_dir: [f32; 3],
    #[serde(default = "default_sun_color")]
    pub sun_color: [f32; 3],
    #[serde(default = "default_sun_intensity")]
    pub sun_intensity: f32,
    #[serde(default = "default_ambient_intensity")]
    pub ambient_intensity: f32,
    #[serde(default = "default_shadow_extent")]
    pub shadow_extent: f32,
}

fn default_sun_dir() -> [f32; 3] {
    [0.55, 0.85, 0.45]
}
fn default_sun_color() -> [f32; 3] {
    [1.0, 0.96, 0.88]
}
fn default_sun_intensity() -> f32 {
    2.6
}
fn default_ambient_intensity() -> f32 {
    0.55
}
fn default_shadow_extent() -> f32 {
    16.0
}

impl Default for LightDef {
    fn default() -> Self {
        Self {
            sun_dir: default_sun_dir(),
            sun_color: default_sun_color(),
            sun_intensity: default_sun_intensity(),
            ambient_intensity: default_ambient_intensity(),
            shadow_extent: default_shadow_extent(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShotDef {
    pub start: f32,
    pub end: f32,
    #[serde(default)]
    pub label: Option<String>,
    pub camera: CameraDef,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CameraDef {
    Dolly {
        from: [f32; 3],
        #[serde(default)]
        to: Option<[f32; 3]>,
        target: TargetRef,
        #[serde(default)]
        target_to: Option<TargetRef>,
        #[serde(default = "default_fov")]
        fov: f32,
        #[serde(default)]
        fov_to: Option<f32>,
        #[serde(default)]
        easing: Easing,
        #[serde(default)]
        shake: f32,
    },
    Orbit {
        target: TargetRef,
        radius: f32,
        #[serde(default)]
        radius_to: Option<f32>,
        az_start: f32,
        az_end: f32,
        #[serde(default = "default_elevation")]
        el: f32,
        #[serde(default = "default_fov")]
        fov: f32,
        #[serde(default)]
        easing: Easing,
        #[serde(default)]
        shake: f32,
    },
}

fn default_fov() -> f32 {
    45.0
}
fn default_elevation() -> f32 {
    18.0
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TargetRef {
    Point([f32; 3]),
    Node {
        node: String,
        #[serde(default)]
        offset: [f32; 3],
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeDef {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub mesh: Option<MeshDef>,
    #[serde(default)]
    pub material: MaterialDef,
    #[serde(default)]
    pub position: [f32; 3],
    /// Local Euler rotation in degrees (XYZ order).
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
    /// Local pivot offset applied BEFORE rotation.
    #[serde(default)]
    pub pivot: [f32; 3],
    /// If true, node rotates around Y to always face the camera (2.5D sprites/characters).
    #[serde(default)]
    pub billboard: bool,
    #[serde(default)]
    pub anim: Vec<AnimTrackDef>,
    /// Animated procedural facial expressions (e.g., neutral -> surprised -> scared).
    #[serde(default)]
    pub face_keys: Vec<FaceKeyDef>,
}

fn default_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Debug, Clone, Deserialize)]
pub struct FaceKeyDef {
    pub t: f32,
    pub face: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MeshDef {
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
        #[serde(default = "default_segs")]
        segs: u32,
    },
    Cone {
        radius: f32,
        height: f32,
        #[serde(default = "default_segs")]
        segs: u32,
    },
    Sphere {
        radius: f32,
        #[serde(default = "default_segs")]
        segs: u32,
    },
    Plane {
        size: [f32; 2],
    },
    /// Vertical quad facing +Z (ideal for 2D face decals and 2.5D billboard sprites).
    Quad {
        size: [f32; 2],
    },
    Glb {
        path: String,
        /// Optional glTF animation clip index to play on skinned/animated GLBs.
        #[serde(default)]
        anim_clip: Option<usize>,
        #[serde(default = "default_anim_speed")]
        anim_speed: f32,
    },
}

fn default_segs() -> u32 {
    24
}
fn default_anim_speed() -> f32 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct MaterialDef {
    #[serde(default = "default_color")]
    pub color: [f32; 3],
    #[serde(default = "default_alpha")]
    pub alpha: f32,
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default)]
    pub emissive_strength: f32,
    /// Optional PNG texture path (relative to scene JSON).
    #[serde(default)]
    pub texture: Option<String>,
    /// Optional built-in procedural expression decal:
    /// "neutral" | "happy" | "surprised" | "scared" | "angry" | "sad" | "talking"
    #[serde(default)]
    pub face: Option<String>,
    /// If true, skips lighting (great for crisp 2D sprites/decals).
    #[serde(default)]
    pub unlit: bool,
}

fn default_color() -> [f32; 3] {
    [0.8, 0.8, 0.8]
}
fn default_alpha() -> f32 {
    1.0
}
fn default_roughness() -> f32 {
    0.55
}

impl Default for MaterialDef {
    fn default() -> Self {
        Self {
            color: default_color(),
            alpha: default_alpha(),
            metallic: 0.0,
            roughness: default_roughness(),
            emissive: [0.0, 0.0, 0.0],
            emissive_strength: 0.0,
            texture: None,
            face: None,
            unlit: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnimTrackDef {
    Keyframes {
        prop: AnimProp,
        keys: Vec<KeyframeDef>,
    },
    Oscillate {
        prop: AnimProp,
        axis: usize,
        amplitude: f32,
        freq: f32,
        #[serde(default)]
        phase: f32,
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnimProp {
    Position,
    Rotation,
    Scale,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KeyframeDef {
    pub t: f32,
    pub value: [f32; 3],
    #[serde(default)]
    pub easing: Easing,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    EaseOutBack,
    Step,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t * t,
            Easing::EaseOut => {
                let u = 1.0 - t;
                1.0 - u * u * u
            }
            Easing::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let u = -2.0 * t + 2.0;
                    1.0 - (u * u * u) / 2.0
                }
            }
            Easing::EaseOutBack => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                let u = t - 1.0;
                1.0 + C3 * u * u * u + C1 * u * u
            }
            Easing::Step => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// Rigging & procedural constraints evaluated on top of base animations.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConstraintDef {
    /// Aims a node's +Z forward axis toward a target point or node (great for head/eyes tracking).
    LookAt {
        node: String,
        target: TargetRef,
        #[serde(default = "default_weight")]
        weight: f32,
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
        #[serde(default = "default_blend")]
        blend_time: f32,
    },
    /// 2-Bone Analytical Inverse Kinematics (Law of Cosines).
    /// `upper` is the shoulder/hip joint node (whose local -Y points along the bone).
    /// `lower` is the elbow/knee joint node (child of `upper`, local -Y points to hand/foot).
    #[serde(rename = "ik_2bone", alias = "ik2_bone")]
    Ik2Bone {
        upper: String,
        lower: String,
        upper_len: f32,
        lower_len: f32,
        target: TargetRef,
        /// World-space pole hint direction (where the elbow/knee should point, e.g. [0, 0, -1] for elbow back).
        #[serde(default = "default_pole")]
        pole: [f32; 3],
        #[serde(default = "default_weight")]
        weight: f32,
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
        #[serde(default = "default_blend")]
        blend_time: f32,
    },
}

fn default_weight() -> f32 {
    1.0
}
fn default_blend() -> f32 {
    0.25
}
fn default_pole() -> [f32; 3] {
    [0.0, 0.0, -1.0]
}

/// Picture-in-Picture sub-scene rendered on GPU and composited into `rect` ([x, y, w, h] in 0..1).
#[derive(Debug, Clone, Deserialize)]
pub struct PipDef {
    pub scene: String,
    /// Normalized rectangle [x, y, width, height] in 0..1 screen coordinates.
    pub rect: [f32; 4],
    #[serde(default)]
    pub start: Option<f32>,
    #[serde(default)]
    pub end: Option<f32>,
    /// Optional offset added to the PiP timeline relative to `start`.
    #[serde(default)]
    pub time_offset: f32,
    #[serde(default = "default_true")]
    pub loop_video: bool,
    #[serde(default = "default_pip_border")]
    pub border: u32,
    #[serde(default = "default_white")]
    pub border_color: [f32; 3],
    /// Optional small HUD label in bottom-left of the PiP box (e.g. dashcam timestamp).
    #[serde(default)]
    pub label: Option<String>,
}

fn default_true() -> bool {
    true
}
fn default_pip_border() -> u32 {
    3
}
fn default_white() -> [f32; 3] {
    [0.95, 0.96, 0.98]
}
fn default_black() -> [f32; 3] {
    [0.06, 0.07, 0.09]
}
fn default_red() -> [f32; 3] {
    [0.86, 0.08, 0.08]
}
fn default_font_size() -> f32 {
    0.03
}
fn default_ticker_speed() -> f32 {
    0.32
}

/// 2D broadcast & Shorts overlays composited cleanly with TrueType text.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayDef {
    /// Colored badge box (e.g. pulsing red LIVE indicator).
    Badge {
        text: String,
        x: f32,
        y: f32,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_red")]
        bg: [f32; 3],
        #[serde(default = "default_white")]
        fg: [f32; 3],
        #[serde(default)]
        pulse_dot: bool,
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
    },
    /// Full-width headline bar with optional left accent tag (e.g. URGENTE / BREAKING NEWS).
    Banner {
        text: String,
        y: f32,
        height: f32,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_white")]
        bg: [f32; 3],
        #[serde(default = "default_black")]
        fg: [f32; 3],
        #[serde(default)]
        tag: Option<String>,
        #[serde(default = "default_red")]
        tag_bg: [f32; 3],
        #[serde(default = "default_white")]
        tag_fg: [f32; 3],
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
    },
    /// Scrolling news marquee ticker along the bottom of the screen.
    Ticker {
        text: String,
        y: f32,
        height: f32,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_black")]
        bg: [f32; 3],
        #[serde(default = "default_white")]
        fg: [f32; 3],
        /// Scroll speed in screen-widths per second.
        #[serde(default = "default_ticker_speed")]
        speed: f32,
        /// Optional fixed clock prefix box on the left (e.g. "14:22").
        #[serde(default)]
        clock: Option<String>,
        #[serde(default = "default_red")]
        clock_bg: [f32; 3],
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
    },
    /// Centered timed subtitle with outline stroke (TikTok/Shorts style).
    Caption {
        text: String,
        y: f32,
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_white")]
        fg: [f32; 3],
        #[serde(default = "default_black")]
        outline: [f32; 3],
        #[serde(default)]
        start: Option<f32>,
        #[serde(default)]
        end: Option<f32>,
    },
}
