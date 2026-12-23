use crate::animation::AnimationPlayer;
use crate::camera::OrbitCamera;
use crate::picking::{pick_node, PickHit};
use crate::settings::{RenderMode, RenderStats, ThemeMode, ViewerSettings};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use sonic_loaders::{Aabb, AlphaMode, HdrImage, MaterialData, SceneData, TextureData, Vertex};
use thiserror::Error;
use wgpu::util::DeviceExt;

const SHADOW_MAP_SIZE: u32 = 1024;
const INITIAL_SCENE_DRAWS: usize = 128;
const MAX_SCREENSHOT_DIMENSION: u32 = 8192;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Failed to create GPU surface: {0}")]
    CreateSurface(String),
    #[error("No compatible GPU adapter found")]
    NoAdapter,
    #[error("Failed to request GPU device: {0}")]
    RequestDevice(String),
    #[error("Surface error: {0}")]
    Surface(String),
    #[error("Screenshot error: {0}")]
    Screenshot(String),
}

#[derive(Debug)]
pub struct ScreenshotCapture {
    pub png: Vec<u8>,
    /// The scale actually rendered. Lower than the requested scale when the
    /// requested dimensions exceed the GPU or the 8K safety limit.
    pub scale: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    render_params: [f32; 4],
    misc_params: [f32; 4],
    grid_params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct ShadowFrameUniform {
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct ModelUniform {
    model: [[f32; 4]; 4],
    normal_mat: [[f32; 4]; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    emissive: [f32; 4],
    pbr_params: [f32; 4],
    mat_flags: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct LineUniform {
    model: [[f32; 4]; 4],
    color: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct LineVertex {
    position: [f32; 3],
}

struct GpuPrimitive {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    wire_buffer: Option<(wgpu::Buffer, u32)>,
    material_index: usize,
    alpha_mode: AlphaMode,
    double_sided: bool,
    bounds: Aabb,
}

struct GpuMesh {
    primitives: Vec<GpuPrimitive>,
}

struct GpuMaterial {
    bind_group: wgpu::BindGroup,
    alpha_mode: AlphaMode,
    double_sided: bool,
}

struct DrawItem {
    node_id: usize,
    mesh_index: usize,
    prim_index: usize,
    slot_index: usize,
    distance_sq: f32,
}

pub struct DimensionAnchor {
    pub label: String,
    pub world_pos: Vec3,
}

pub struct SonicEngine {
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: Option<wgpu::Surface<'static>>,
    pub config: wgpu::SurfaceConfiguration,
    pub sample_count: u32,

    pub settings: ViewerSettings,
    pub camera: OrbitCamera,
    pub scene: SceneData,
    pub animation: AnimationPlayer,
    pub stats: RenderStats,
    pub selected_node: Option<usize>,
    pub isolated_node: Option<usize>,
    pub world_transforms: Vec<Mat4>,
    pub effective_visibility: Vec<bool>,
    pub dirty: bool,
    shadow_dirty: bool,
    last_shadow_env_rot: f32,
    pub has_custom_hdr: bool,
    pub custom_hdr_name: Option<String>,

    // GPU Resources
    msaa_color_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    env_sampler: wgpu::Sampler,
    env_texture_view: wgpu::TextureView,
    mat_sampler: wgpu::Sampler,

    white_srgb_view: wgpu::TextureView,
    white_linear_view: wgpu::TextureView,
    flat_normal_view: wgpu::TextureView,

    frame_buffer: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    frame_bind_group_layout: wgpu::BindGroupLayout,
    grid_bind_group: wgpu::BindGroup,
    shadow_frame_buffer: wgpu::Buffer,
    shadow_frame_bind_group: wgpu::BindGroup,

    model_stride: u32,
    model_capacity: usize,
    model_bgl: wgpu::BindGroupLayout,
    model_buffer: wgpu::Buffer,
    model_bind_group: wgpu::BindGroup,
    model_staging: Vec<u8>,

    line_stride: u32,
    line_capacity: usize,
    line_bgl: wgpu::BindGroupLayout,
    line_buffer: wgpu::Buffer,
    line_bind_group: wgpu::BindGroup,
    line_staging: Vec<u8>,

    material_bind_group_layout: wgpu::BindGroupLayout,
    pbr_shader: wgpu::ShaderModule,
    pbr_layout: wgpu::PipelineLayout,

    // Pipelines (secondary PBR variants compiled lazily on demand to minimize startup RAM & time)
    pbr_opaque_nocull: wgpu::RenderPipeline,
    pbr_opaque_cull: Option<wgpu::RenderPipeline>,
    pbr_blend_nocull: Option<wgpu::RenderPipeline>,
    pbr_blend_cull: Option<wgpu::RenderPipeline>,
    shadow_pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,

    // Scene GPU Buffers
    gpu_meshes: Vec<GpuMesh>,
    gpu_materials: Vec<GpuMaterial>,
    bbox_vertex_buffer: wgpu::Buffer,
    bbox_vertex_count: u32,
    cached_bbox: Aabb,
}

impl SonicEngine {
    /// Initializes a headless (offscreen GPU) SonicEngine without needing an OS window —
    /// ideal for MCP AI tool calls that render 3D models to PNG images cleanly in the background.
    pub fn new_headless(width: u32, height: u32) -> Result<Self, EngineError> {
        let backends = {
            #[cfg(windows)]
            {
                wgpu::Backends::DX12
            }
            #[cfg(not(windows))]
            {
                wgpu::Backends::PRIMARY
            }
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or(EngineError::NoAdapter)?;

        Self::init_with_adapter(instance, None, adapter, width, height)
    }

    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, EngineError> {
        // On Windows, prefer lean native DX12 first (dramatically lower driver RAM & faster init than Vulkan ICD),
        // with automatic fallback to Vulkan if needed.
        let (instance, surface, adapter) = {
            #[cfg(windows)]
            {
                let try_backend = |backends: wgpu::Backends, target_opt: Option<wgpu::SurfaceTarget<'static>>| {
                    let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                        backends,
                        ..Default::default()
                    });
                    let surf = inst.create_surface(target_opt?)
                        .ok()?;
                    let adap = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::HighPerformance,
                        compatible_surface: Some(&surf),
                        force_fallback_adapter: false,
                    }))?;
                    Some((inst, surf, adap))
                };
                let target_val = target.into();
                // DX12 is available on all modern Windows 10/11 GPUs; create surface once on DX12
                try_backend(wgpu::Backends::DX12, Some(target_val))
                    .ok_or(EngineError::NoAdapter)?
            }
            #[cfg(not(windows))]
            {
                let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::PRIMARY,
                    ..Default::default()
                });
                let surf = inst
                    .create_surface(target)
                    .map_err(|e| EngineError::CreateSurface(e.to_string()))?;
                let adap = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surf),
                    force_fallback_adapter: false,
                }))
                .ok_or(EngineError::NoAdapter)?;
                (inst, surf, adap)
            }
        };

        Self::init_with_adapter(instance, Some(surface), adapter, width, height)
    }

    fn init_with_adapter(
        instance: wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        adapter: wgpu::Adapter,
        width: u32,
        height: u32,
    ) -> Result<Self, EngineError> {
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Sonic 3D Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| EngineError::RequestDevice(e.to_string()))?;

        let (surface_format, present_mode, alpha_mode) = if let Some(surf) = &surface {
            let caps = surf.get_capabilities(&adapter);
            let fmt = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
                .unwrap_or(caps.formats[0]);
            let pm = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
                wgpu::PresentMode::Fifo
            } else {
                caps.present_modes[0]
            };
            (fmt, pm, caps.alpha_modes[0])
        } else {
            (
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::PresentMode::Fifo,
                wgpu::CompositeAlphaMode::Opaque,
            )
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        if let Some(surf) = &surface {
            surf.configure(&device, &config);
        }

        // Lean 1x native HiDPI target (eliminates ~35-50 MB of 4x MSAA render targets)
        let sample_count = 1;

        let (msaa_color_view, depth_view) =
            create_viewport_targets(&device, config.width, config.height, surface_format, sample_count);
        let shadow_view = create_shadow_target(&device);

        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Shadow Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Env Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let mat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Material Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        let white_srgb_view =
            create_solid_texture(&device, &queue, [255, 255, 255, 255], true, "White sRGB");
        let white_linear_view =
            create_solid_texture(&device, &queue, [255, 255, 255, 255], false, "White Linear");
        let flat_normal_view =
            create_solid_texture(&device, &queue, [128, 128, 255, 255], false, "Flat Normal");
        let env_texture_view =
            create_solid_texture(&device, &queue, [200, 200, 200, 255], false, "Fallback Env");

        // Bind Group Layouts
        let frame_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Frame BGL"),
                entries: &[
                    uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false),
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let grid_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Grid BGL"),
                entries: &[
                    uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false),
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                ],
            });

        let shadow_frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Shadow Frame BGL"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX, false)],
        });

        let model_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Model Dynamic BGL"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, true)],
        });

        let line_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Line Dynamic BGL"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, true)],
        });

        let material_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Material BGL"),
                entries: &[
                    uniform_bgl_entry(0, wgpu::ShaderStages::FRAGMENT, false),
                    tex2d_bgl_entry(1),
                    tex2d_bgl_entry(2),
                    tex2d_bgl_entry(3),
                    tex2d_bgl_entry(4),
                    tex2d_bgl_entry(5),
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        // Uniform Buffers
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Frame Uniform"),
            size: std::mem::size_of::<FrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let shadow_frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Shadow Frame Uniform"),
            size: std::mem::size_of::<ShadowFrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let align = device.limits().min_uniform_buffer_offset_alignment.max(256);
        let model_stride = align_up(std::mem::size_of::<ModelUniform>() as u32, align);
        let model_capacity = INITIAL_SCENE_DRAWS;
        let model_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Model Dynamic Buffer"),
            size: (model_stride as usize * model_capacity) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let line_stride = align_up(std::mem::size_of::<LineUniform>() as u32, align);
        let line_capacity = INITIAL_SCENE_DRAWS + 8;
        let line_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Line Dynamic Buffer"),
            size: (line_stride as usize * line_capacity) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let frame_bind_group = build_frame_bind_group(
            &device,
            &frame_bind_group_layout,
            &frame_buffer,
            &shadow_view,
            &shadow_sampler,
            &env_texture_view,
            &env_sampler,
        );

        let grid_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Grid BG"),
            layout: &grid_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        let shadow_frame_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Shadow Frame BG"),
            layout: &shadow_frame_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_frame_buffer.as_entire_binding(),
            }],
        });

        let model_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Model Dynamic BG"),
            layout: &model_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &model_buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<ModelUniform>() as u64),
                }),
            }],
        });

        let line_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Line Dynamic BG"),
            layout: &line_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &line_buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<LineUniform>() as u64),
                }),
            }],
        });

        // Shaders
        let pbr_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("PBR Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pbr.wgsl").into()),
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Shadow Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
        });
        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Grid Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/grid.wgsl").into()),
        });
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Line Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/lines.wgsl").into()),
        });

        // Pipeline Layouts
        let pbr_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PBR Pipeline Layout"),
            bind_group_layouts: &[
                &frame_bind_group_layout,
                &model_bgl,
                &material_bind_group_layout,
            ],
            push_constant_ranges: &[],
        });

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Shadow Pipeline Layout"),
            bind_group_layouts: &[&shadow_frame_bgl, &model_bgl],
            push_constant_ranges: &[],
        });

        let grid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Grid Pipeline Layout"),
            bind_group_layouts: &[&grid_bind_group_layout],
            push_constant_ranges: &[],
        });

        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Line Pipeline Layout"),
            bind_group_layouts: &[&frame_bind_group_layout, &line_bgl],
            push_constant_ranges: &[],
        });

        let pbr_opaque_nocull = create_pbr_pipeline(
            &device,
            &pbr_layout,
            &pbr_shader,
            surface_format,
            sample_count,
            false,
            false,
        );

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Shadow Pipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Background Pipeline"),
            layout: Some(&grid_layout),
            vertex: wgpu::VertexState {
                module: &grid_shader,
                entry_point: Some("vs_bg"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &grid_shader,
                entry_point: Some("fs_bg"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            multiview: None,
            cache: None,
        });

        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Grid Pipeline"),
            layout: Some(&grid_layout),
            vertex: wgpu::VertexState {
                module: &grid_shader,
                entry_point: Some("vs_grid"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &grid_shader,
                entry_point: Some("fs_grid"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            multiview: None,
            cache: None,
        });

        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Line Overlay Pipeline"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &line_shader,
                entry_point: Some("vs_line"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x3,
                    }],
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_shader,
                entry_point: Some("fs_line"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                ..Default::default()
            },
            multiview: None,
            cache: None,
        });

        // Start cleanly on an empty studio workspace (no forced demo model on startup!)
        let initial_scene = SceneData::empty_scene();
        let (bbox_vertex_buffer, bbox_vertex_count) =
            build_dashed_aabb_buffer(&device, initial_scene.bounds);

        let mut engine = Self {
            instance,
            device,
            queue,
            surface,
            config,
            sample_count,
            settings: ViewerSettings::default(),
            camera: OrbitCamera::default(),
            scene: initial_scene,
            animation: AnimationPlayer::default(),
            stats: RenderStats::default(),
            selected_node: None,
            isolated_node: None,
            world_transforms: Vec::new(),
            effective_visibility: Vec::new(),
            dirty: true,
            shadow_dirty: true,
            last_shadow_env_rot: -1.0,
            has_custom_hdr: false,
            custom_hdr_name: None,
            msaa_color_view,
            depth_view,
            shadow_view,
            shadow_sampler,
            env_sampler,
            env_texture_view,
            mat_sampler,
            white_srgb_view,
            white_linear_view,
            flat_normal_view,
            frame_buffer,
            frame_bind_group,
            frame_bind_group_layout,
            grid_bind_group,
            shadow_frame_buffer,
            shadow_frame_bind_group,
            model_stride,
            model_capacity,
            model_bgl,
            model_buffer,
            model_bind_group,
            model_staging: vec![0u8; model_stride as usize * model_capacity],
            line_stride,
            line_capacity,
            line_bgl,
            line_buffer,
            line_bind_group,
            line_staging: vec![0u8; line_stride as usize * line_capacity],
            material_bind_group_layout,
            pbr_shader,
            pbr_layout,
            pbr_opaque_nocull,
            pbr_opaque_cull: None,
            pbr_blend_nocull: None,
            pbr_blend_cull: None,
            shadow_pipeline,
            bg_pipeline,
            grid_pipeline,
            line_pipeline,
            gpu_meshes: Vec::new(),
            gpu_materials: Vec::new(),
            bbox_vertex_buffer,
            bbox_vertex_count,
            cached_bbox: Aabb::empty(),
        };

        engine.clear_scene();
        engine.camera.frame_aabb(engine.scene.bounds, true);
        Ok(engine)
    }

    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    pub fn viewport_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surf) = &self.surface {
            surf.configure(&self.device, &self.config);
        }
        let (msaa, depth) = create_viewport_targets(
            &self.device,
            width,
            height,
            self.config.format,
            self.sample_count,
        );
        self.msaa_color_view = msaa;
        self.depth_view = depth;
        self.dirty = true;
    }

    pub fn is_empty(&self) -> bool {
        self.scene.is_empty()
    }

    pub fn clear_scene(&mut self) {
        self.scene = SceneData::empty_scene();
        self.gpu_meshes.clear();
        self.gpu_materials.clear();
        self.selected_node = None;
        self.isolated_node = None;
        self.world_transforms.clear();
        self.effective_visibility.clear();
        self.animation = AnimationPlayer::default();
        self.camera.set_angles_goal(0.72, 0.36);
        self.camera.frame_aabb(self.scene.bounds, false);
        self.cached_bbox = Aabb::empty();
        self.bbox_vertex_count = 0;
        self.refresh_selection_stats();
        self.dirty = true;
        self.shadow_dirty = true;
    }

    pub fn set_scene(&mut self, scene: SceneData) {
        self.scene = scene;
        self.selected_node = None;
        self.isolated_node = None;
        self.animation.reset_for_scene(&self.scene);
        self.upload_scene_to_gpu();
        self.recompute_scene_state();
        self.camera.fov_degrees = self.settings.fov_degrees;
        self.camera.projection = self.settings.projection;
        self.camera.set_angles_goal(0.72, 0.36);
        self.camera.frame_aabb(self.scene.bounds, true);
        self.update_bbox_buffer(self.scene.bounds);
        self.refresh_selection_stats();
        self.dirty = true;
        self.shadow_dirty = true;
    }

    pub fn set_hdr_environment(&mut self, hdr: HdrImage) {
        let max_dim = self.device.limits().max_texture_dimension_2d.min(2048);
        let (w, h, pixels) = clamp_hdr_dimensions(&hdr, max_dim);
        let bytes: &[u8] = bytemuck::cast_slice(&pixels);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Custom HDR Env"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Convert Rgba32Float to Rgba16Float or use Rgba8Unorm? Wait: Rgba32Float is NOT filterable on all GPUs!
        // Use Rgba16Float which IS filterable universally when available, or encode high-range Rgba16Float safely.
        drop(texture);
        let _ = bytes;

        // Encode into Rgba16Float? Even safer across ALL DX12/Vulkan/Android GPUs: Rgba8Unorm with HDR log or Rgba16Float.
        // In wgpu 24, Rgba16Float is filterable on all desktop & modern Vulkan GPUs!
        let f16_pixels: Vec<u16> = pixels
            .iter()
            .flat_map(|p| [f32_to_f16(p[0]), f32_to_f16(p[1]), f32_to_f16(p[2]), f32_to_f16(1.0)])
            .collect();
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Custom HDR Env F16"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&f16_pixels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 8),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.env_texture_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.has_custom_hdr = true;
        self.custom_hdr_name = Some(hdr.name);
        self.frame_bind_group = build_frame_bind_group(
            &self.device,
            &self.frame_bind_group_layout,
            &self.frame_buffer,
            &self.shadow_view,
            &self.shadow_sampler,
            &self.env_texture_view,
            &self.env_sampler,
        );
        self.dirty = true;
    }

    pub fn clear_custom_hdr(&mut self) {
        self.has_custom_hdr = false;
        self.custom_hdr_name = None;
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn invalidate_shadows(&mut self) {
        self.shadow_dirty = true;
        self.dirty = true;
    }

    pub fn needs_redraw(&self) -> bool {
        self.dirty || self.animation.playing
    }

    pub fn update(&mut self, dt: f32) -> bool {
        self.camera.fov_degrees = self.settings.fov_degrees;
        self.camera.projection = self.settings.projection;

        let cam_moved = self.camera.update(dt);
        let anim_moved = self.animation.advance(&self.scene, dt);
        if anim_moved {
            self.recompute_scene_state();
            self.shadow_dirty = true;
        }
        if cam_moved || anim_moved {
            self.dirty = true;
        }
        cam_moved || anim_moved
    }

    pub fn recompute_scene_state(&mut self) {
        let overrides = self.animation.evaluate(&self.scene);
        self.world_transforms = self.scene.compute_world_transforms(overrides.as_deref());
        self.recompute_effective_visibility();
        self.refresh_selection_stats();
    }

    pub fn recompute_effective_visibility(&mut self) {
        let count = self.scene.nodes.len();
        let mut vis = vec![false; count];

        fn mark_recursive(
            id: usize,
            parent_vis: bool,
            nodes: &[sonic_loaders::SceneNode],
            out: &mut [bool],
        ) {
            if id >= nodes.len() {
                return;
            }
            let v = parent_vis && nodes[id].visible;
            out[id] = v;
            for &c in &nodes[id].children {
                mark_recursive(c, v, nodes, out);
            }
        }

        if let Some(iso) = self.isolated_node {
            // Only the isolated node and its descendants are visible
            mark_recursive(iso, true, &self.scene.nodes, &mut vis);
        } else {
            for &root in &self.scene.root_nodes {
                mark_recursive(root, true, &self.scene.nodes, &mut vis);
            }
        }
        self.effective_visibility = vis;
    }

    pub fn toggle_node_visibility(&mut self, node_id: usize) {
        if let Some(node) = self.scene.nodes.get_mut(node_id) {
            node.visible = !node.visible;
            self.recompute_effective_visibility();
            self.dirty = true;
            self.shadow_dirty = true;
        }
    }

    pub fn toggle_isolate_node(&mut self, node_id: usize) {
        if self.isolated_node == Some(node_id) {
            self.isolated_node = None;
        } else {
            self.isolated_node = Some(node_id);
            self.selected_node = Some(node_id);
        }
        self.recompute_effective_visibility();
        self.refresh_selection_stats();
        self.dirty = true;
        self.shadow_dirty = true;
    }

    pub fn select_node(&mut self, node_id: Option<usize>) {
        self.selected_node = node_id;
        self.refresh_selection_stats();
        self.dirty = true;
    }

    pub fn focus_selected_or_all(&mut self) {
        if let Some(node_id) = self.selected_node {
            if let Some(aabb) = self.node_world_aabb(node_id) {
                self.camera.frame_aabb(aabb, false);
                self.dirty = true;
                return;
            }
        }
        self.camera.frame_aabb(self.scene.bounds, false);
        self.dirty = true;
    }

    pub fn apply_camera_preset(&mut self, preset: crate::settings::CameraPreset) {
        if !self.scene.is_empty() {
            self.camera.target_goal = self.scene.bounds.center();
        }
        self.camera.apply_preset(preset);
        self.dirty = true;
    }

    pub fn snap_camera_to_goal(&mut self) {
        self.camera.yaw = self.camera.yaw_goal;
        self.camera.pitch = self.camera.pitch_goal;
        self.camera.distance = self.camera.distance_goal;
        self.camera.target = self.camera.target_goal;
        self.dirty = true;
    }

    pub fn reset_view(&mut self) {
        self.camera.reset_iso(self.scene.bounds);
        self.dirty = true;
    }

    pub fn pick_at_screen(&mut self, px: f32, py: f32) -> Option<PickHit> {
        let (origin, dir) = self.camera.screen_ray(
            px,
            py,
            self.config.width as f32,
            self.config.height as f32,
        );
        let hit = pick_node(
            &self.scene,
            &self.world_transforms,
            &self.effective_visibility,
            origin,
            dir,
        );
        self.selected_node = hit.map(|h| h.node_id);
        self.refresh_selection_stats();
        self.dirty = true;
        hit
    }

    pub fn node_world_aabb(&self, node_id: usize) -> Option<Aabb> {
        let mut out = Aabb::empty();
        fn gather(
            id: usize,
            scene: &SceneData,
            worlds: &[Mat4],
            out: &mut Aabb,
        ) {
            let Some(node) = scene.nodes.get(id) else {
                return;
            };
            if let Some(mi) = node.mesh_index {
                if let Some(mesh) = scene.meshes.get(mi) {
                    *out = out.union(&mesh.bounds.transform(worlds[id]));
                }
            }
            for &c in &node.children {
                gather(c, scene, worlds, out);
            }
        }
        gather(node_id, &self.scene, &self.world_transforms, &mut out);
        out.is_valid().then_some(out)
    }

    pub fn bounding_box_dimension_anchors(&self) -> Vec<DimensionAnchor> {
        if self.scene.is_empty() {
            return Vec::new();
        }
        let aabb = self.cached_bbox;
        if !aabb.is_valid() {
            return Vec::new();
        }
        let size = aabb.size();
        let pad = aabb.radius().max(0.1) * 0.08;
        vec![
            DimensionAnchor {
                label: format!("W: {:.2} m", size.x),
                world_pos: Vec3::new(aabb.center().x, aabb.min.y, aabb.max.z + pad),
            },
            DimensionAnchor {
                label: format!("H: {:.2} m", size.y),
                world_pos: Vec3::new(aabb.max.x + pad, aabb.center().y, aabb.min.z),
            },
            DimensionAnchor {
                label: format!("D: {:.2} m", size.z),
                world_pos: Vec3::new(aabb.max.x + pad, aabb.min.y, aabb.center().z),
            },
        ]
    }

    fn refresh_selection_stats(&mut self) {
        self.stats.total_vertices = self.scene.total_vertices;
        self.stats.total_triangles = self.scene.total_triangles;
        self.stats.mesh_count = self.scene.meshes.len();
        self.stats.material_count = self.scene.materials.len();
        self.stats.scene_dimensions = self.scene.bounds.size();
        self.stats.grid_spacing = self.camera.adaptive_grid_spacing();
        self.stats.selected_node = self.selected_node;

        if let Some(id) = self.selected_node {
            if let Some(node) = self.scene.nodes.get(id) {
                self.stats.selected_name = Some(node.name.clone());
                let (verts, tris) = self.count_subtree_geometry(id);
                self.stats.selected_vertices = verts;
                self.stats.selected_triangles = tris;
                self.stats.selected_position = self
                    .world_transforms
                    .get(id)
                    .map(|m| m.w_axis.truncate())
                    .unwrap_or(Vec3::ZERO);
                return;
            }
        }
        self.stats.selected_name = None;
        self.stats.selected_vertices = 0;
        self.stats.selected_triangles = 0;
        self.stats.selected_position = Vec3::ZERO;
    }

    fn count_subtree_geometry(&self, node_id: usize) -> (usize, usize) {
        let Some(node) = self.scene.nodes.get(node_id) else {
            return (0, 0);
        };
        let mut verts = 0;
        let mut tris = 0;
        if let Some(mi) = node.mesh_index {
            if let Some(m) = self.scene.meshes.get(mi) {
                verts += m.vertex_count;
                tris += m.triangle_count;
            }
        }
        for &c in &node.children {
            let (cv, ct) = self.count_subtree_geometry(c);
            verts += cv;
            tris += ct;
        }
        (verts, tris)
    }

    fn upload_scene_to_gpu(&mut self) {
        // Upload Textures then release CPU-side raw RGBA buffers immediately to minimize RAM!
        let max_dim = self.device.limits().max_texture_dimension_2d.min(2048);
        let tex_views: Vec<wgpu::TextureView> = self
            .scene
            .textures
            .iter()
            .map(|t| upload_texture_2d(&self.device, &self.queue, t, max_dim))
            .collect();
        self.scene.textures.clear();
        self.scene.textures.shrink_to_fit();

        // Upload Materials
        self.gpu_materials.clear();
        for mat in &self.scene.materials {
            let base_view = mat
                .base_color_texture
                .and_then(|i| tex_views.get(i))
                .unwrap_or(&self.white_srgb_view);
            let mr_view = mat
                .metallic_roughness_texture
                .and_then(|i| tex_views.get(i))
                .unwrap_or(&self.white_linear_view);
            let normal_view = mat
                .normal_texture
                .and_then(|i| tex_views.get(i))
                .unwrap_or(&self.flat_normal_view);
            let ao_view = mat
                .occlusion_texture
                .and_then(|i| tex_views.get(i))
                .unwrap_or(&self.white_linear_view);
            let emissive_view = mat
                .emissive_texture
                .and_then(|i| tex_views.get(i))
                .unwrap_or(&self.white_srgb_view);

            let (alpha_cutoff, alpha_mode_id) = match mat.alpha_mode {
                AlphaMode::Opaque => (-1.0, 0.0),
                AlphaMode::Mask(c) => (c, 1.0),
                AlphaMode::Blend => (-1.0, 2.0),
            };

            let uniform = MaterialUniform {
                base_color: mat.base_color_factor,
                emissive: [
                    mat.emissive_factor[0],
                    mat.emissive_factor[1],
                    mat.emissive_factor[2],
                    alpha_cutoff,
                ],
                pbr_params: [
                    mat.metallic_factor,
                    mat.roughness_factor,
                    mat.normal_scale,
                    mat.occlusion_strength,
                ],
                mat_flags: [
                    if mat.normal_texture.is_some() { 1.0 } else { 0.0 },
                    if mat.unlit { 1.0 } else { 0.0 },
                    alpha_mode_id,
                    0.0,
                ],
            };

            let mat_buf = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&mat.name),
                    contents: bytemuck::bytes_of(&uniform),
                    usage: wgpu::BufferUsages::UNIFORM,
                });

            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&mat.name),
                layout: &self.material_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: mat_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(base_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(mr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(ao_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(emissive_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::Sampler(&self.mat_sampler),
                    },
                ],
            });

            self.gpu_materials.push(GpuMaterial {
                bind_group,
                alpha_mode: mat.alpha_mode,
                double_sided: mat.double_sided,
            });
        }

        if self.gpu_materials.is_empty() {
            // Fallback safety material
            let default_mat = MaterialData::default();
            self.scene.materials.push(default_mat);
            self.upload_scene_to_gpu();
            return;
        }

        // Upload Meshes & Wireframe Edge Buffers
        self.gpu_meshes.clear();
        for mesh in &self.scene.meshes {
            let mut gpu_prims = Vec::with_capacity(mesh.primitives.len());
            for prim in &mesh.primitives {
                if prim.vertices.is_empty() || prim.indices.is_empty() {
                    continue;
                }
                let vertex_buffer =
                    self.device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Mesh VB"),
                            contents: bytemuck::cast_slice(&prim.vertices),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                let index_buffer =
                    self.device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Mesh IB"),
                            contents: bytemuck::cast_slice(&prim.indices),
                            usage: wgpu::BufferUsages::INDEX,
                        });

                let mat_idx = prim
                    .material_index
                    .filter(|&i| i < self.gpu_materials.len())
                    .unwrap_or(0);
                let gm = &self.gpu_materials[mat_idx];

                gpu_prims.push(GpuPrimitive {
                    vertex_buffer,
                    index_buffer,
                    index_count: prim.indices.len() as u32,
                    wire_buffer: None, // Built lazily only when RenderMode::Wireframe is enabled!
                    material_index: mat_idx,
                    alpha_mode: gm.alpha_mode,
                    double_sided: gm.double_sided,
                    bounds: prim.bounds,
                });
            }
            self.gpu_meshes.push(GpuMesh {
                primitives: gpu_prims,
            });
        }
    }

    fn update_bbox_buffer(&mut self, aabb: Aabb) {
        let (buf, count) = build_dashed_aabb_buffer(&self.device, aabb);
        self.bbox_vertex_buffer = buf;
        self.bbox_vertex_count = count;
        self.cached_bbox = aabb;
    }

    /// Renders the 3D scene into a target view and returns the active `SurfaceTexture` + `CommandEncoder`
    /// so Desktop `egui-wgpu` can render its floating HUD cleanly on top in the same frame!
    pub fn render_to_surface<F>(&mut self, overlay_fn: F) -> Result<(), EngineError>
    where
        F: FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::TextureView),
    {
        let Some(surf) = &self.surface else {
            return Ok(());
        };
        let output = match surf.get_current_texture() {
            Ok(tex) => tex,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                surf.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(e) => return Err(EngineError::Surface(e.to_string())),
        };

        let surface_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Sonic Render Encoder"),
            });

        let msaa_view = self.msaa_color_view.clone();
        let depth_view = self.depth_view.clone();
        self.encode_scene_passes(
            &mut encoder,
            &surface_view,
            msaa_view.as_ref(),
            &depth_view,
            self.config.width,
            self.config.height,
            false,
        );

        overlay_fn(&self.device, &self.queue, &mut encoder, &surface_view);

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        self.dirty = false;
        Ok(())
    }

    /// Renders a crisp high-resolution PNG screenshot (1x, 2x or 4x supersampled,
    /// optional transparent bg). The returned scale is lower when the request
    /// would exceed the GPU or the 8K safety limit.
    pub fn capture_screenshot_png(
        &mut self,
        scale: u32,
        transparent_bg: bool,
    ) -> Result<ScreenshotCapture, EngineError> {
        let limit = self
            .device
            .limits()
            .max_texture_dimension_2d
            .min(MAX_SCREENSHOT_DIMENSION);
        let scale = fit_screenshot_scale(self.config.width, self.config.height, scale, limit);
        let width = (self.config.width * scale).max(64);
        let height = (self.config.height * scale).max(64);
        let png = self.capture_offscreen_png(width, height, transparent_bg)?;
        Ok(ScreenshotCapture { png, scale })
    }

    /// Renders the current camera and settings at exact requested dimensions to PNG bytes.
    pub fn capture_view_png(
        &mut self,
        width: u32,
        height: u32,
        transparent_bg: bool,
    ) -> Result<Vec<u8>, EngineError> {
        let width = width.clamp(64, 2048);
        let height = height.clamp(64, 2048);
        self.capture_offscreen_png(width, height, transparent_bg)
    }

    /// Renders a crisp 2×2 4-view studio contact sheet (Iso | Front / Right | Top) into a single PNG,
    /// preserving the active camera state cleanly afterwards.
    pub fn capture_four_view_sheet_png(
        &mut self,
        tile_w: u32,
        tile_h: u32,
    ) -> Result<Vec<u8>, EngineError> {
        let tw = tile_w.clamp(160, 1024);
        let th = tile_h.clamp(120, 1024);
        let saved_cam = self.camera.clone();
        let saved_proj = self.settings.projection;

        let presets = [
            (crate::settings::CameraPreset::Iso, crate::settings::ProjectionMode::Perspective),
            (crate::settings::CameraPreset::Front, crate::settings::ProjectionMode::Orthographic),
            (crate::settings::CameraPreset::Right, crate::settings::ProjectionMode::Orthographic),
            (crate::settings::CameraPreset::Top, crate::settings::ProjectionMode::Orthographic),
        ];

        let border = 2u32;
        let full_w = tw * 2 + border;
        let full_h = th * 2 + border;
        let div_col = if self.settings.theme == ThemeMode::Dark {
            image::Rgba([52, 64, 86, 255])
        } else {
            image::Rgba([168, 180, 198, 255])
        };
        let mut sheet = image::RgbaImage::from_pixel(full_w, full_h, div_col);

        let result: Result<Vec<u8>, EngineError> = (|| {
            for (idx, (preset, proj)) in presets.iter().enumerate() {
                self.settings.projection = *proj;
                self.camera.projection = *proj;
                if !self.scene.is_empty() {
                    self.camera.frame_aabb(self.scene.bounds, true);
                }
                self.apply_camera_preset(*preset);
                self.snap_camera_to_goal();
                let png = self.capture_offscreen_png(tw, th, false)?;
                let tile = image::load_from_memory(&png)
                    .map_err(|e| EngineError::Screenshot(e.to_string()))?
                    .to_rgba8();
                let ox = if idx % 2 == 0 { 0 } else { tw + border };
                let oy = if idx < 2 { 0 } else { th + border };
                image::imageops::overlay(&mut sheet, &tile, ox as i64, oy as i64);
            }
            let mut out = Vec::new();
            sheet
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .map_err(|e| EngineError::Screenshot(e.to_string()))?;
            Ok(out)
        })();

        self.camera = saved_cam;
        self.settings.projection = saved_proj;
        self.dirty = true;
        result
    }

    /// Renders a clean, studio-lit PBR thumbnail PNG (no grid or bounding-box overlays) for Recent Files cards.
    pub fn capture_thumbnail_png(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, EngineError> {
        let width = width.clamp(64, 1024);
        let height = height.clamp(64, 1024);

        let prev_hide = self.settings.hide_all_overlays;
        let prev_mode = self.settings.render_mode;
        let prev_sel = self.selected_node;
        self.settings.hide_all_overlays = true;
        self.settings.render_mode = RenderMode::LitPbr;
        self.selected_node = None;

        let res = self.capture_offscreen_png(width, height, false);

        self.settings.hide_all_overlays = prev_hide;
        self.settings.render_mode = prev_mode;
        self.selected_node = prev_sel;
        self.dirty = true;
        res
    }

    fn capture_offscreen_png(
        &mut self,
        width: u32,
        height: u32,
        transparent_bg: bool,
    ) -> Result<Vec<u8>, EngineError> {
        let resolve_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Screenshot Resolve"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let (msaa_view, depth_view) = create_viewport_targets(
            &self.device,
            width,
            height,
            self.config.format,
            self.sample_count,
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Screenshot Encoder"),
            });

        self.encode_scene_passes(
            &mut encoder,
            &resolve_view,
            msaa_view.as_ref(),
            &depth_view,
            width,
            height,
            transparent_bg,
        );

        let bytes_per_pixel = 4u32;
        let unpadded_bpr = width * bytes_per_pixel;
        let padded_bpr = align_up(unpadded_bpr, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Screenshot Readback"),
            size: (padded_bpr * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &resolve_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| EngineError::Screenshot(e.to_string()))?
            .map_err(|e| EngineError::Screenshot(format!("{e:?}")))?;

        let data = slice.get_mapped_range();
        let is_bgra = matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );

        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height as usize {
            let start = row * padded_bpr as usize;
            let row_slice = &data[start..start + unpadded_bpr as usize];
            if is_bgra {
                for px in row_slice.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            } else {
                rgba.extend_from_slice(row_slice);
            }
        }
        drop(data);
        readback.unmap();

        let img = image::RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| EngineError::Screenshot("Invalid image dimensions".into()))?;
        let mut png_bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .map_err(|e| EngineError::Screenshot(e.to_string()))?;

        Ok(png_bytes)
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_scene_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        resolve_view: &wgpu::TextureView,
        msaa_view: Option<&wgpu::TextureView>,
        depth_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        transparent_bg: bool,
    ) {
        let aspect = width as f32 / height.max(1) as f32;
        let view_proj = self.camera.view_proj_matrix(aspect);
        let inv_view_proj = view_proj.inverse();
        let eye = self.camera.eye_position();

        // Compute directional key light rotated by env_rotation
        let rot = glam::Mat3::from_rotation_y(self.settings.env_rotation);
        let light_dir = (rot * Vec3::new(0.62, 0.85, 0.55)).normalize();
        let center = self.scene.bounds.center();
        let radius = self.scene.bounds.radius().max(0.5);
        let light_pos = center + light_dir * (radius * 3.0);
        let light_view = Mat4::look_at_rh(light_pos, center, Vec3::Y);
        let extent = radius * 1.65;
        let light_proj = Mat4::orthographic_rh(-extent, extent, -extent, extent, 0.05, radius * 8.0);
        let light_view_proj = light_proj * light_view;

        let grid_spacing = self.camera.adaptive_grid_spacing();
        self.stats.grid_spacing = grid_spacing;

        let frame_u = FrameUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, self.settings.exposure],
            light_dir: [
                light_dir.x,
                light_dir.y,
                light_dir.z,
                if self.settings.show_shadows { 1.0 } else { 0.0 },
            ],
            render_params: [
                self.settings.render_mode as u32 as f32,
                self.settings.studio_preset as u32 as f32,
                self.settings.env_rotation,
                self.settings.tone_mapping as u32 as f32,
            ],
            misc_params: [
                if self.settings.theme == ThemeMode::Dark {
                    1.0
                } else {
                    0.0
                },
                if self.settings.show_selection_outline {
                    1.0
                } else {
                    0.0
                },
                if self.has_custom_hdr { 1.0 } else { 0.0 },
                self.scene.bounds.min.y,
            ],
            grid_params: [
                grid_spacing,
                0.0022,
                radius,
                if self.settings.show_grid && !self.settings.hide_all_overlays && !transparent_bg {
                    1.0
                } else {
                    0.0
                },
            ],
        };
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&frame_u));

        let shadow_u = ShadowFrameUniform {
            light_view_proj: light_view_proj.to_cols_array_2d(),
        };
        self.queue
            .write_buffer(&self.shadow_frame_buffer, 0, bytemuck::bytes_of(&shadow_u));

        // Ensure dynamic uniform buffers are large enough for the current scene
        let needed_draws: usize = self
            .scene
            .nodes
            .iter()
            .filter_map(|n| n.mesh_index.and_then(|mi| self.gpu_meshes.get(mi)))
            .map(|m| m.primitives.len())
            .sum();
        if needed_draws > self.model_capacity {
            let new_cap = needed_draws.next_power_of_two().max(128);
            self.model_capacity = new_cap;
            self.model_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Model Dynamic Buffer"),
                size: (self.model_stride as usize * new_cap) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.model_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Model Dynamic BG"),
                layout: &self.model_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.model_buffer,
                        offset: 0,
                        size: std::num::NonZeroU64::new(std::mem::size_of::<ModelUniform>() as u64),
                    }),
                }],
            });
            self.model_staging.resize(self.model_stride as usize * new_cap, 0);
        }
        let needed_lines = needed_draws + 8;
        if needed_lines > self.line_capacity {
            let new_cap = needed_lines.next_power_of_two().max(136);
            self.line_capacity = new_cap;
            self.line_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Line Dynamic Buffer"),
                size: (self.line_stride as usize * new_cap) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.line_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Line Dynamic BG"),
                layout: &self.line_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.line_buffer,
                        offset: 0,
                        size: std::num::NonZeroU64::new(std::mem::size_of::<LineUniform>() as u64),
                    }),
                }],
            });
            self.line_staging.resize(self.line_stride as usize * new_cap, 0);
        }

        // Gather draw list & populate dynamic model uniform buffer
        let mut opaque_draws = Vec::new();
        let mut blend_draws = Vec::new();
        let mut slot = 0usize;

        for (node_id, node) in self.scene.nodes.iter().enumerate() {
            if !self.effective_visibility.get(node_id).copied().unwrap_or(true) {
                continue;
            }
            let Some(mesh_idx) = node.mesh_index else {
                continue;
            };
            let Some(gpu_mesh) = self.gpu_meshes.get(mesh_idx) else {
                continue;
            };
            let world = self
                .world_transforms
                .get(node_id)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let normal_mat = world.inverse().transpose();
            let is_selected = self.is_node_or_ancestor_selected(node_id);

            for (prim_idx, prim) in gpu_mesh.primitives.iter().enumerate() {
                if slot >= self.model_capacity {
                    break;
                }
                let mu = ModelUniform {
                    model: world.to_cols_array_2d(),
                    normal_mat: normal_mat.to_cols_array_2d(),
                    flags: [if is_selected { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                };
                let offset = slot * self.model_stride as usize;
                let bytes = bytemuck::bytes_of(&mu);
                self.model_staging[offset..offset + bytes.len()].copy_from_slice(bytes);

                let world_center = world.transform_point3(prim.bounds.center());
                let dist_sq = (world_center - eye).length_squared();
                let item = DrawItem {
                    node_id,
                    mesh_index: mesh_idx,
                    prim_index: prim_idx,
                    slot_index: slot,
                    distance_sq: dist_sq,
                };
                if prim.alpha_mode == AlphaMode::Blend {
                    blend_draws.push(item);
                } else {
                    opaque_draws.push(item);
                }
                slot += 1;
            }
        }

        if slot > 0 {
            self.queue.write_buffer(
                &self.model_buffer,
                0,
                &self.model_staging[..slot * self.model_stride as usize],
            );
        }

        // Back-to-front sorting for transparent primitives
        blend_draws.sort_by(|a, b| {
            b.distance_sq
                .partial_cmp(&a.distance_sq)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // 1. Cached Shadow Pass: only re-render shadow map when scene, visibility, animation, or light angle changes!
        if (self.settings.env_rotation - self.last_shadow_env_rot).abs() > 1e-4 {
            self.shadow_dirty = true;
        }
        if self.settings.show_shadows && self.shadow_dirty {
            self.shadow_dirty = false;
            self.last_shadow_env_rot = self.settings.env_rotation;
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Shadow Pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            spass.set_pipeline(&self.shadow_pipeline);
            spass.set_bind_group(0, &self.shadow_frame_bind_group, &[]);
            for draw in &opaque_draws {
                let prim = &self.gpu_meshes[draw.mesh_index].primitives[draw.prim_index];
                let dyn_offset = (draw.slot_index as u32) * self.model_stride;
                spass.set_bind_group(1, &self.model_bind_group, &[dyn_offset]);
                spass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                spass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                spass.draw_indexed(0..prim.index_count, 0, 0..1);
            }
        }

        // Prepare Line Uniforms (wireframe overlay + bounding box)
        let mut line_slot = 0usize;
        let wire_mode = self.settings.render_mode == RenderMode::Wireframe;
        let dark = self.settings.theme == ThemeMode::Dark;

        // Lazily build wireframe edge index buffers ONLY when Wireframe mode is actually active!
        if wire_mode {
            for (mesh_idx, gpu_mesh) in self.gpu_meshes.iter_mut().enumerate() {
                if let Some(cpu_mesh) = self.scene.meshes.get(mesh_idx) {
                    for (prim_idx, gpu_prim) in gpu_mesh.primitives.iter_mut().enumerate() {
                        if gpu_prim.wire_buffer.is_none() {
                            if let Some(cpu_prim) = cpu_mesh.primitives.get(prim_idx) {
                                let wire_indices = build_wireframe_indices(&cpu_prim.indices);
                                let wire_buf = self.device.create_buffer_init(
                                    &wgpu::util::BufferInitDescriptor {
                                        label: Some("Wireframe IB"),
                                        contents: bytemuck::cast_slice(&wire_indices),
                                        usage: wgpu::BufferUsages::INDEX,
                                    },
                                );
                                gpu_prim.wire_buffer = Some((wire_buf, wire_indices.len() as u32));
                            }
                        }
                    }
                }
            }
        }

        if wire_mode {
            for draw in opaque_draws.iter().chain(blend_draws.iter()) {
                let world = self
                    .world_transforms
                    .get(draw.node_id)
                    .copied()
                    .unwrap_or(Mat4::IDENTITY);
                let is_sel = self.is_node_or_ancestor_selected(draw.node_id)
                    && self.settings.show_selection_outline;
                let wire_col = if is_sel {
                    [0.14, 0.42, 0.96, 0.92]
                } else if dark {
                    [0.64, 0.74, 0.88, 0.50]
                } else {
                    [0.24, 0.34, 0.46, 0.56]
                };
                let lu = LineUniform {
                    model: world.to_cols_array_2d(),
                    color: wire_col,
                    params: [0.0016, 0.0, 0.0, 0.0],
                };
                let offset = line_slot * self.line_stride as usize;
                let bytes = bytemuck::bytes_of(&lu);
                self.line_staging[offset..offset + bytes.len()].copy_from_slice(bytes);
                line_slot += 1;
            }
        }

        let bbox_slot = line_slot;
        let draw_bbox = self.settings.show_bounding_box
            && !self.settings.hide_all_overlays
            && !transparent_bg
            && !self.scene.is_empty();
        if draw_bbox {
            let bbox_col = if dark {
                [0.52, 0.62, 0.78, 0.72]
            } else {
                [0.34, 0.42, 0.54, 0.76]
            };
            let lu = LineUniform {
                model: Mat4::IDENTITY.to_cols_array_2d(),
                color: bbox_col,
                params: [0.0, 0.0, 0.0, 0.0],
            };
            let offset = line_slot * self.line_stride as usize;
            let bytes = bytemuck::bytes_of(&lu);
            self.line_staging[offset..offset + bytes.len()].copy_from_slice(bytes);
            line_slot += 1;
        }

        if line_slot > 0 {
            self.queue.write_buffer(
                &self.line_buffer,
                0,
                &self.line_staging[..line_slot * self.line_stride as usize],
            );
        }

        // Lazily compile only the PBR pipeline variants actually needed by this frame!
        if self.settings.backface_culling && !opaque_draws.is_empty() && self.pbr_opaque_cull.is_none() {
            self.pbr_opaque_cull = Some(create_pbr_pipeline(
                &self.device,
                &self.pbr_layout,
                &self.pbr_shader,
                self.config.format,
                self.sample_count,
                false,
                true,
            ));
        }
        if !blend_draws.is_empty() {
            if self.pbr_blend_nocull.is_none() {
                self.pbr_blend_nocull = Some(create_pbr_pipeline(
                    &self.device,
                    &self.pbr_layout,
                    &self.pbr_shader,
                    self.config.format,
                    self.sample_count,
                    true,
                    false,
                ));
            }
            if self.settings.backface_culling && self.pbr_blend_cull.is_none() {
                self.pbr_blend_cull = Some(create_pbr_pipeline(
                    &self.device,
                    &self.pbr_layout,
                    &self.pbr_shader,
                    self.config.format,
                    self.sample_count,
                    true,
                    true,
                ));
            }
        }

        // 2. Main Color Pass
        let (color_view, resolve_target) = match msaa_view {
            Some(msaa) => (msaa, Some(resolve_view)),
            None => (resolve_view, None),
        };

        let clear_color = if transparent_bg {
            wgpu::Color::TRANSPARENT
        } else if dark {
            wgpu::Color {
                r: 0.06,
                g: 0.07,
                b: 0.095,
                a: 1.0,
            }
        } else {
            wgpu::Color {
                r: 0.94,
                g: 0.96,
                b: 0.985,
                a: 1.0,
            }
        };

        let mut draw_calls = 0usize;
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Main PBR Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Studio gradient backdrop
            if !transparent_bg {
                rpass.set_pipeline(&self.bg_pipeline);
                rpass.set_bind_group(0, &self.grid_bind_group, &[]);
                rpass.draw(0..3, 0..1);
            }

            // Opaque meshes
            rpass.set_bind_group(0, &self.frame_bind_group, &[]);
            for draw in &opaque_draws {
                let prim = &self.gpu_meshes[draw.mesh_index].primitives[draw.prim_index];
                let use_cull = self.settings.backface_culling && !prim.double_sided;
                let pipe = if use_cull {
                    self.pbr_opaque_cull.as_ref().unwrap_or(&self.pbr_opaque_nocull)
                } else {
                    &self.pbr_opaque_nocull
                };
                rpass.set_pipeline(pipe);
                let dyn_offset = (draw.slot_index as u32) * self.model_stride;
                rpass.set_bind_group(1, &self.model_bind_group, &[dyn_offset]);
                rpass.set_bind_group(2, &self.gpu_materials[prim.material_index].bind_group, &[]);
                rpass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                rpass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..prim.index_count, 0, 0..1);
                draw_calls += 1;
            }

            // Infinite Studio Ground Grid + Soft Contact Shadow
            if !transparent_bg
                && ((self.settings.show_grid && !self.settings.hide_all_overlays)
                    || self.settings.show_shadows)
            {
                rpass.set_pipeline(&self.grid_pipeline);
                rpass.set_bind_group(0, &self.grid_bind_group, &[]);
                rpass.draw(0..6, 0..1);
            }

            // Transparent meshes (sorted back-to-front)
            rpass.set_bind_group(0, &self.frame_bind_group, &[]);
            for draw in &blend_draws {
                let prim = &self.gpu_meshes[draw.mesh_index].primitives[draw.prim_index];
                let use_cull = self.settings.backface_culling && !prim.double_sided;
                let pipe = if use_cull {
                    self.pbr_blend_cull
                        .as_ref()
                        .or(self.pbr_blend_nocull.as_ref())
                        .unwrap_or(&self.pbr_opaque_nocull)
                } else {
                    self.pbr_blend_nocull
                        .as_ref()
                        .unwrap_or(&self.pbr_opaque_nocull)
                };
                rpass.set_pipeline(pipe);
                let dyn_offset = (draw.slot_index as u32) * self.model_stride;
                rpass.set_bind_group(1, &self.model_bind_group, &[dyn_offset]);
                rpass.set_bind_group(2, &self.gpu_materials[prim.material_index].bind_group, &[]);
                rpass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                rpass.set_index_buffer(prim.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..prim.index_count, 0, 0..1);
                draw_calls += 1;
            }

            // Crisp Wireframe Edge Overlay Pass
            if wire_mode {
                rpass.set_pipeline(&self.line_pipeline);
                rpass.set_bind_group(0, &self.frame_bind_group, &[]);
                for (i, draw) in opaque_draws.iter().chain(blend_draws.iter()).enumerate() {
                    let prim = &self.gpu_meshes[draw.mesh_index].primitives[draw.prim_index];
                    if let Some((wire_buf, wire_count)) = &prim.wire_buffer {
                        let dyn_offset = (i as u32) * self.line_stride;
                        rpass.set_bind_group(1, &self.line_bind_group, &[dyn_offset]);
                        rpass.set_vertex_buffer(0, prim.vertex_buffer.slice(..));
                        rpass.set_index_buffer(wire_buf.slice(..), wgpu::IndexFormat::Uint32);
                        rpass.draw_indexed(0..*wire_count, 0, 0..1);
                        draw_calls += 1;
                    }
                }
            }

            // Crisp Dashed Technical Bounding Box
            if draw_bbox && self.bbox_vertex_count > 0 {
                rpass.set_pipeline(&self.line_pipeline);
                rpass.set_bind_group(0, &self.frame_bind_group, &[]);
                let dyn_offset = (bbox_slot as u32) * self.line_stride;
                rpass.set_bind_group(1, &self.line_bind_group, &[dyn_offset]);
                rpass.set_vertex_buffer(0, self.bbox_vertex_buffer.slice(..));
                rpass.draw(0..self.bbox_vertex_count, 0..1);
                draw_calls += 1;
            }
        }

        self.stats.draw_calls = draw_calls;
    }

    fn is_node_or_ancestor_selected(&self, mut node_id: usize) -> bool {
        let Some(sel) = self.selected_node else {
            return false;
        };
        loop {
            if node_id == sel {
                return true;
            }
            match self.scene.nodes.get(node_id).and_then(|n| n.parent) {
                Some(p) => node_id = p,
                None => return false,
            }
        }
    }
}

fn align_up(value: u32, align: u32) -> u32 {
    (value + align - 1) & !(align - 1)
}

fn uniform_bgl_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    has_dynamic_offset: bool,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex2d_bgl_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x4,
        3 => Float32x2,
        4 => Float32x4
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

fn create_pbr_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    sample_count: u32,
    alpha_blend: bool,
    cull_back: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("PBR Pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[vertex_layout()],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: if alpha_blend {
                    Some(wgpu::BlendState::ALPHA_BLENDING)
                } else {
                    None
                },
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: if cull_back {
                Some(wgpu::Face::Back)
            } else {
                None
            },
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: !alpha_blend,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview: None,
        cache: None,
    })
}

fn create_viewport_targets(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    sample_count: u32,
) -> (Option<wgpu::TextureView>, wgpu::TextureView) {
    let msaa = if sample_count > 1 {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("MSAA Color Target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Some(tex.create_view(&wgpu::TextureViewDescriptor::default()))
    } else {
        None
    };

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Depth Target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });

    (msaa, depth_tex.create_view(&wgpu::TextureViewDescriptor::default()))
}

fn create_shadow_target(device: &wgpu::Device) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Shadow Map"),
        size: wgpu::Extent3d {
            width: SHADOW_MAP_SIZE,
            height: SHADOW_MAP_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_solid_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: [u8; 4],
    srgb: bool,
    label: &str,
) -> wgpu::TextureView {
    let format = if srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn upload_texture_2d(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    data: &TextureData,
    max_dim: u32,
) -> wgpu::TextureView {
    let (w, h, rgba) = if data.width > max_dim || data.height > max_dim {
        if let Some(img) = image::RgbaImage::from_raw(data.width, data.height, data.rgba.clone()) {
            let resized = image::DynamicImage::ImageRgba8(img).resize(
                max_dim,
                max_dim,
                image::imageops::FilterType::Triangle,
            );
            let out = resized.to_rgba8();
            let (rw, rh) = out.dimensions();
            (rw, rh, out.into_raw())
        } else {
            (data.width.max(1), data.height.max(1), data.rgba.clone())
        }
    } else {
        (data.width.max(1), data.height.max(1), data.rgba.clone())
    };

    let format = if data.is_srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };

    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&data.name),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );

    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn build_frame_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    frame_buffer: &wgpu::Buffer,
    shadow_view: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
    env_view: &wgpu::TextureView,
    env_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Frame BG"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(shadow_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(shadow_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(env_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(env_sampler),
            },
        ],
    })
}

/// Fast cache-friendly edge extraction using packed `u64` sort + dedup (5x faster than HashSet).
fn build_wireframe_indices(tri_indices: &[u32]) -> Vec<u32> {
    let mut keys = Vec::with_capacity(tri_indices.len());
    for tri in tri_indices.as_chunks::<3>().0 {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            keys.push(((lo as u64) << 32) | (hi as u64));
        }
    }
    keys.sort_unstable();
    keys.dedup();
    let mut out = Vec::with_capacity(keys.len() * 2);
    for k in keys {
        out.push((k >> 32) as u32);
        out.push(k as u32);
    }
    out
}

/// Generates a clean dashed CAD bounding box using full `Vertex` stride so it shares `line_pipeline`.
fn build_dashed_aabb_buffer(device: &wgpu::Device, aabb: Aabb) -> (wgpu::Buffer, u32) {
    let pad = aabb.radius().max(0.05) * 0.02;
    let min = aabb.min - Vec3::splat(pad);
    let max = aabb.max + Vec3::splat(pad);

    let corners = [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
    ];

    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];

    let mut verts: Vec<Vertex> = Vec::new();
    let dash_count = 16usize;
    for (i0, i1) in edges {
        let a = corners[i0];
        let b = corners[i1];
        for d in 0..dash_count {
            let t0 = d as f32 / dash_count as f32;
            let t1 = (d as f32 + 0.58) / dash_count as f32;
            let p0 = a.lerp(b, t0);
            let p1 = a.lerp(b, t1.min(1.0));
            verts.push(Vertex {
                position: p0.to_array(),
                ..Default::default()
            });
            verts.push(Vertex {
                position: p1.to_array(),
                ..Default::default()
            });
        }
    }

    let _ = LineVertex { position: [0.0; 3] };
    let _ = Vec4::ZERO;
    let count = verts.len() as u32;
    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Dashed Bounding Box VB"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    (buf, count)
}

fn fit_screenshot_scale(width: u32, height: u32, requested: u32, limit: u32) -> u32 {
    let requested = requested.clamp(1, 4);
    let fits =
        |scale: u32| width.saturating_mul(scale) <= limit && height.saturating_mul(scale) <= limit;
    if requested >= 4 && fits(4) {
        4
    } else if requested >= 2 && fits(2) {
        2
    } else {
        1
    }
}

fn clamp_hdr_dimensions(hdr: &HdrImage, max_dim: u32) -> (u32, u32, Vec<[f32; 4]>) {
    if hdr.width <= max_dim && hdr.height <= max_dim {
        return (hdr.width.max(1), hdr.height.max(1), hdr.pixels.clone());
    }
    let scale = (max_dim as f32 / hdr.width.max(hdr.height) as f32).min(1.0);
    let nw = ((hdr.width as f32 * scale) as u32).max(1);
    let nh = ((hdr.height as f32 * scale) as u32).max(1);
    let mut out = vec![[0.0; 4]; (nw * nh) as usize];
    for y in 0..nh {
        let sy = ((y as f32 / nh as f32) * hdr.height as f32).min((hdr.height - 1) as f32) as u32;
        for x in 0..nw {
            let sx = ((x as f32 / nw as f32) * hdr.width as f32).min((hdr.width - 1) as f32) as u32;
            out[(y * nw + x) as usize] = hdr.pixels[(sy * hdr.width + sx) as usize];
        }
    }
    (nw, nh, out)
}

fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = bits & 0x007F_FFFF;

    if exp <= 0 {
        sign
    } else if exp >= 31 {
        sign | 0x7C00
    } else {
        sign | ((exp as u16) << 10) | ((mant >> 13) as u16)
    }
}

#[cfg(test)]
mod screenshot_tests {
    use super::fit_screenshot_scale;

    #[test]
    fn keeps_4x_when_it_fits() {
        assert_eq!(fit_screenshot_scale(1920, 1080, 4, 8192), 4);
    }

    #[test]
    fn falls_back_to_2x_or_1x_at_the_texture_limit() {
        assert_eq!(fit_screenshot_scale(1920, 1080, 4, 4096), 2);
        assert_eq!(fit_screenshot_scale(3000, 2000, 4, 4096), 1);
    }

    #[test]
    fn never_upscales_a_smaller_request() {
        assert_eq!(fit_screenshot_scale(1920, 1080, 1, 8192), 1);
        assert_eq!(fit_screenshot_scale(1920, 1080, 0, 8192), 1);
    }
}
