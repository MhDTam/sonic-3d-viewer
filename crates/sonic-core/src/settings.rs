use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum RenderMode {
    LitPbr = 0,
    ClayMatcap = 1,
    Wireframe = 2,
    Unlit = 3,
    WorldNormals = 4,
    Metallic = 5,
    Roughness = 6,
    AmbientOcclusion = 7,
}

impl RenderMode {
    pub const ALL: [RenderMode; 8] = [
        RenderMode::LitPbr,
        RenderMode::ClayMatcap,
        RenderMode::Wireframe,
        RenderMode::Unlit,
        RenderMode::WorldNormals,
        RenderMode::Metallic,
        RenderMode::Roughness,
        RenderMode::AmbientOcclusion,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RenderMode::LitPbr => "Lit PBR",
            RenderMode::ClayMatcap => "Clay Matcap",
            RenderMode::Wireframe => "Wireframe",
            RenderMode::Unlit => "Unlit",
            RenderMode::WorldNormals => "World Normals",
            RenderMode::Metallic => "Metallic",
            RenderMode::Roughness => "Roughness",
            RenderMode::AmbientOcclusion => "Ambient Occlusion",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            RenderMode::LitPbr => "Lit",
            RenderMode::ClayMatcap => "Clay Matcap",
            RenderMode::Wireframe => "Wireframe",
            RenderMode::Unlit => "Unlit",
            RenderMode::WorldNormals => "Normals",
            RenderMode::Metallic => "Metallic",
            RenderMode::Roughness => "Roughness",
            RenderMode::AmbientOcclusion => "AO",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionMode {
    Perspective,
    Orthographic,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum StudioPreset {
    StudioLight = 0,
    NeutralCad = 1,
    WarmDaylight = 2,
    DarkDramatic = 3,
}

impl StudioPreset {
    pub const ALL: [StudioPreset; 4] = [
        StudioPreset::StudioLight,
        StudioPreset::NeutralCad,
        StudioPreset::WarmDaylight,
        StudioPreset::DarkDramatic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StudioPreset::StudioLight => "Studio Softbox",
            StudioPreset::NeutralCad => "Neutral CAD",
            StudioPreset::WarmDaylight => "Warm Daylight",
            StudioPreset::DarkDramatic => "Dark Dramatic",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum ToneMapping {
    KhronosPbrNeutral = 0,
    AcesFilmic = 1,
}

impl ToneMapping {
    pub fn label(self) -> &'static str {
        match self {
            ToneMapping::KhronosPbrNeutral => "PBR Neutral",
            ToneMapping::AcesFilmic => "ACES Filmic",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CameraPreset {
    Front,
    Back,
    Top,
    Bottom,
    Left,
    Right,
    Iso,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FrameRateLimit {
    Fps30,
    Fps60,
    Fps120,
    #[default]
    Unlimited,
}

impl FrameRateLimit {
    pub const ALL: [FrameRateLimit; 4] = [
        FrameRateLimit::Fps30,
        FrameRateLimit::Fps60,
        FrameRateLimit::Fps120,
        FrameRateLimit::Unlimited,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FrameRateLimit::Fps30 => "30",
            FrameRateLimit::Fps60 => "60",
            FrameRateLimit::Fps120 => "120",
            FrameRateLimit::Unlimited => "VSync",
        }
    }

    pub fn frame_duration(self) -> Option<std::time::Duration> {
        match self {
            FrameRateLimit::Fps30 => Some(std::time::Duration::from_secs_f64(1.0 / 30.0)),
            FrameRateLimit::Fps60 => Some(std::time::Duration::from_secs_f64(1.0 / 60.0)),
            FrameRateLimit::Fps120 => Some(std::time::Duration::from_secs_f64(1.0 / 120.0)),
            FrameRateLimit::Unlimited => None,
        }
    }

    pub fn target_fps(self) -> Option<f32> {
        match self {
            FrameRateLimit::Fps30 => Some(30.0),
            FrameRateLimit::Fps60 => Some(60.0),
            FrameRateLimit::Fps120 => Some(120.0),
            FrameRateLimit::Unlimited => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewerSettings {
    pub render_mode: RenderMode,
    pub projection: ProjectionMode,
    pub theme: ThemeMode,
    pub studio_preset: StudioPreset,
    pub tone_mapping: ToneMapping,
    pub fps_limit: FrameRateLimit,
    pub show_bounding_box: bool,
    pub show_grid: bool,
    pub show_selection_outline: bool,
    pub backface_culling: bool,
    pub show_shadows: bool,
    pub hide_all_overlays: bool,
    pub exposure: f32,
    pub env_rotation: f32,
    pub fov_degrees: f32,
    pub turntable_orbit: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            render_mode: RenderMode::LitPbr,
            projection: ProjectionMode::Perspective,
            theme: ThemeMode::Dark,
            studio_preset: StudioPreset::StudioLight,
            tone_mapping: ToneMapping::KhronosPbrNeutral,
            fps_limit: FrameRateLimit::Unlimited,
            show_bounding_box: true,
            show_grid: true,
            show_selection_outline: true,
            backface_culling: false,
            show_shadows: true,
            hide_all_overlays: false,
            exposure: 1.08,
            env_rotation: 0.45,
            fov_degrees: 38.0,
            turntable_orbit: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub mesh_count: usize,
    pub material_count: usize,
    pub draw_calls: usize,
    pub grid_spacing: f32,
    pub scene_dimensions: Vec3,
    pub selected_node: Option<usize>,
    pub selected_name: Option<String>,
    pub selected_vertices: usize,
    pub selected_triangles: usize,
    pub selected_position: Vec3,
}
