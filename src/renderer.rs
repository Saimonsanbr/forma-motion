use anyhow::{anyhow, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::Path;
use wgpu::util::DeviceExt;

use crate::anim::{
    apply_billboards, evaluate_camera, evaluate_node_face, evaluate_node_world_transforms,
    EvaluatedCamera,
};
use crate::geometry::{build_mesh, SkinnedRigData, Vertex, MAX_JOINTS};
use crate::overlay::{composite_pip, OverlayEngine};
use crate::scene::{MaterialDef, NodeDef, PipDef, SceneDef};
use crate::texture::{generate_face_decal, load_png_rgba, make_white_1x1, FACE_NAMES};

const SHADOW_SIZE: u32 = 2048;
const MSAA_SAMPLES: u32 = 4;
const OBJ_STRIDE: u64 = 256;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct SceneUniform {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    sky_ground: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ObjectUniform {
    model: [[f32; 4]; 4],
    normal_mat: [[f32; 4]; 4],
    base_color: [f32; 4],
    pbr_params: [f32; 4], // x=metallic, y=roughness, z=emissive_strength, w=unlit
    emissive: [f32; 4],   // rgb=emissive, w=is_skinned
}

struct GpuMesh {
    node_name: String,
    node_index: usize,
    vertex_buf: wgpu::Buffer,
    index_buf: wgpu::Buffer,
    index_count: u32,
    material: MaterialDef,
    /// Bind group for static texture + joint buffer (used when not using animated face decals).
    static_mat_bg: wgpu::BindGroup,
    /// Optional GPU joint storage buffer for skinned meshes.
    joint_buf: Option<wgpu::Buffer>,
    skin: Option<SkinnedRigData>,
    has_transparent_tex: bool,
}

pub struct FrameResult {
    pub rgba: Vec<u8>,
    pub camera: EvaluatedCamera,
}

struct ActivePip {
    def: PipDef,
    scene: SceneDef,
    renderer: HeadlessRenderer,
    px_x: i32,
    px_y: i32,
    px_w: u32,
    px_h: u32,
}

pub struct HeadlessRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,

    msaa_color_view: wgpu::TextureView,
    resolve_color_tex: wgpu::Texture,
    resolve_color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    shadow_view: wgpu::TextureView,
    readback_buf: wgpu::Buffer,
    padded_bytes_per_row: u32,

    scene_buf: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    shadow_scene_bind_group: wgpu::BindGroup,

    obj_buf: wgpu::Buffer,
    obj_bind_group: wgpu::BindGroup,

    /// Pre-uploaded procedural face decal bind groups ("neutral", "happy", "scared", etc.).
    face_bind_groups: HashMap<String, wgpu::BindGroup>,

    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    alpha_pipeline: wgpu::RenderPipeline,

    meshes: Vec<GpuMesh>,
    pips: Vec<ActivePip>,
    overlay_engine: Option<OverlayEngine>,
}

fn srgb_to_linear(c: [f32; 3]) -> [f32; 3] {
    [c[0].powf(2.2), c[1].powf(2.2), c[2].powf(2.2)]
}

fn upload_srgb_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    w: u32,
    h: u32,
    rgba: &[u8],
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
        rgba,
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
    tex.create_view(&Default::default())
}

impl HeadlessRenderer {
    pub fn new(scene: &SceneDef, base_dir: &Path, width: u32, height: u32) -> Result<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| anyhow!("No compatible GPU adapter found"))?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("forma-motion-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))?;

        // Bind group layouts
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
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

        let shadow_scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_scene_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let obj_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("obj_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<ObjectUniform>() as u64,
                    ),
                },
                count: None,
            }],
        });

        let mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mat_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        // Shared sampler, 1x1 white texture, and identity joint palette
        let albedo_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("albedo_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let (ww, wh, wrgba) = make_white_1x1();
        let white_view = upload_srgb_texture(&device, &queue, "white_1x1", ww, wh, &wrgba);

        let identity_joints: [[[f32; 4]; 4]; MAX_JOINTS] = [Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS];
        let identity_joint_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("identity_joints"),
            contents: bytemuck::cast_slice(&identity_joints),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let make_mat_bg = |label: &str, tex_view: &wgpu::TextureView, jbuf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &mat_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(tex_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&albedo_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: jbuf.as_entire_binding(),
                    },
                ],
            })
        };

        // Pre-upload all built-in procedural cartoon face decals (takes <2ms total!)
        let mut face_bind_groups = HashMap::new();
        for &face_name in FACE_NAMES {
            let (fw, fh, frgba) = generate_face_decal(face_name);
            let fview = upload_srgb_texture(&device, &queue, face_name, fw, fh, &frgba);
            face_bind_groups.insert(
                face_name.to_string(),
                make_mat_bg(face_name, &fview, &identity_joint_buf),
            );
        }

        // Load all scene meshes onto GPU
        let mut meshes = Vec::new();
        for (node_index, node) in scene.nodes.iter().enumerate() {
            if let Some(mesh_def) = &node.mesh {
                let parts = build_mesh(mesh_def, base_dir)?;
                for part in parts {
                    if part.vertices.is_empty() || part.indices.is_empty() {
                        continue;
                    }
                    let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(&format!("vb_{}", node.name)),
                        contents: bytemuck::cast_slice(&part.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    let index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(&format!("ib_{}", node.name)),
                        contents: bytemuck::cast_slice(&part.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });
                    let material = part
                        .material_override
                        .unwrap_or_else(|| node.material.clone());

                    let (joint_buf, jbuf_ref): (Option<wgpu::Buffer>, &wgpu::Buffer) =
                        if part.skin.is_some() {
                            let jb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some(&format!("joints_{}", node.name)),
                                contents: bytemuck::cast_slice(&identity_joints),
                                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                            });
                            (Some(jb), &identity_joint_buf) // rebound right below
                        } else {
                            (None, &identity_joint_buf)
                        };

                    let mut has_transparent_tex =
                        node.material.face.is_some() || !node.face_keys.is_empty();

                    let custom_tex_view = if let Some(tex_path) = &material.texture {
                        let full = if Path::new(tex_path).is_absolute() {
                            Path::new(tex_path).to_path_buf()
                        } else {
                            base_dir.join(tex_path)
                        };
                        let (tw, th, trgba) = load_png_rgba(&full)?;
                        if trgba.chunks_exact(4).any(|px| px[3] < 250) {
                            has_transparent_tex = true;
                        }
                        Some(upload_srgb_texture(&device, &queue, &node.name, tw, th, &trgba))
                    } else {
                        None
                    };

                    let tex_view_ref = custom_tex_view.as_ref().unwrap_or(&white_view);
                    let final_jbuf = joint_buf.as_ref().unwrap_or(jbuf_ref);
                    let static_mat_bg = make_mat_bg(&node.name, tex_view_ref, final_jbuf);

                    meshes.push(GpuMesh {
                        node_name: node.name.clone(),
                        node_index,
                        vertex_buf,
                        index_buf,
                        index_count: part.indices.len() as u32,
                        material,
                        static_mat_bg,
                        joint_buf,
                        skin: part.skin,
                        has_transparent_tex,
                    });
                }
            }
        }

        // Render targets
        let color_format = wgpu::TextureFormat::Rgba8Unorm;
        let msaa_color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("msaa_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_color_view = msaa_color_tex.create_view(&Default::default());

        let resolve_color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("resolve_color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: color_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let resolve_color_view = resolve_color_tex.create_view(&Default::default());

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("main_depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&Default::default());

        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&Default::default());

        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let unpadded_bpr = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bpr.div_ceil(align) * align;
        let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_buf"),
            size: (padded_bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let scene_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene_uniform"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene_bg"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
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

        let shadow_scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_scene_bg"),
            layout: &shadow_scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buf.as_entire_binding(),
            }],
        });

        let obj_capacity = meshes.len().max(1) as u64;
        let obj_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("obj_uniforms"),
            size: obj_capacity * OBJ_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let obj_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("obj_bg"),
            layout: &obj_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &obj_buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<ObjectUniform>() as u64),
                }),
            }],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma_motion_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main_layout"),
            bind_group_layouts: &[&scene_bgl, &obj_bgl, &mat_bgl],
            push_constant_ranges: &[],
        });

        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow_layout"),
                bind_group_layouts: &[&shadow_scene_bgl, &obj_bgl, &mat_bgl],
                push_constant_ranges: &[],
            });

        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_layout"),
            bind_group_layouts: &[&scene_bgl],
            push_constant_ranges: &[],
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow_pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                buffers: &[Vertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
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

        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky_pipeline"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let opaque_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("opaque_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Vertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let alpha_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alpha_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Vertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        // Initialize optional 2D TrueType overlay engine & PiP sub-renderers
        let needs_overlay = !scene.overlays.is_empty()
            || scene.pip.iter().any(|p| p.label.is_some());
        let overlay_engine = if needs_overlay {
            Some(OverlayEngine::new(scene.font.as_deref(), base_dir)?)
        } else {
            None
        };

        let mut pips = Vec::new();
        for pip_def in &scene.pip {
            let pip_path = if Path::new(&pip_def.scene).is_absolute() {
                Path::new(&pip_def.scene).to_path_buf()
            } else {
                base_dir.join(&pip_def.scene)
            };
            let pip_raw = std::fs::read_to_string(&pip_path)
                .map_err(|e| anyhow!("failed to read PiP scene {}: {}", pip_path.display(), e))?;
            let pip_scene: SceneDef = serde_json::from_str(&pip_raw)
                .map_err(|e| anyhow!("failed to parse PiP scene {}: {}", pip_path.display(), e))?;
            let pip_base = pip_path.parent().unwrap_or(base_dir);

            let px_x = (pip_def.rect[0] * width as f32).round() as i32;
            let px_y = (pip_def.rect[1] * height as f32).round() as i32;
            let px_w = ((pip_def.rect[2] * width as f32).round() as u32).max(32);
            let px_h = ((pip_def.rect[3] * height as f32).round() as u32).max(32);

            let pip_renderer = HeadlessRenderer::new(&pip_scene, pip_base, px_w, px_h)?;
            pips.push(ActivePip {
                def: pip_def.clone(),
                scene: pip_scene,
                renderer: pip_renderer,
                px_x,
                px_y,
                px_w,
                px_h,
            });
        }

        Ok(Self {
            device,
            queue,
            width,
            height,
            msaa_color_view,
            resolve_color_tex,
            resolve_color_view,
            depth_view,
            shadow_view,
            readback_buf,
            padded_bytes_per_row,
            scene_buf,
            scene_bind_group,
            shadow_scene_bind_group,
            obj_buf,
            obj_bind_group,
            face_bind_groups,
            shadow_pipeline,
            sky_pipeline,
            opaque_pipeline,
            alpha_pipeline,
            meshes,
            pips,
            overlay_engine,
        })
    }

    fn resolve_mat_bg<'a>(&'a self, gm: &'a GpuMesh, node: &NodeDef, t: f32) -> &'a wgpu::BindGroup {
        if let Some(face_name) = evaluate_node_face(node, t) {
            if let Some(bg) = self.face_bind_groups.get(&face_name) {
                return bg;
            }
            if let Some(bg) = self.face_bind_groups.get("neutral") {
                return bg;
            }
        }
        &gm.static_mat_bg
    }

    pub fn render_frame(&mut self, scene: &SceneDef, t: f32) -> Result<FrameResult> {
        let mut world_mats: HashMap<String, Mat4> = evaluate_node_world_transforms(scene, t);
        let cam = evaluate_camera(scene, t, &world_mats);
        apply_billboards(scene, cam.eye, &mut world_mats);

        let aspect = self.width as f32 / self.height as f32;
        let view = Mat4::look_at_rh(cam.eye, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect, 0.08, 250.0);
        let view_proj = proj * view;
        let inv_view_proj = view_proj.inverse();

        let sun_dir = Vec3::from_array(scene.light.sun_dir).normalize_or_zero();
        let light_center = Vec3::new(cam.target.x, 0.0, cam.target.z);
        let ext = scene.light.shadow_extent;
        let light_eye = light_center + sun_dir * (ext * 2.0);
        let light_up = if sun_dir.y.abs() > 0.98 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let light_view = Mat4::look_at_rh(light_eye, light_center, light_up);
        let light_proj = Mat4::orthographic_rh(-ext, ext, -ext, ext, 0.1, ext * 5.0);
        let light_view_proj = light_proj * light_view;

        let sun_lin = srgb_to_linear(scene.light.sun_color);
        let sky_top = srgb_to_linear(scene.sky.top);
        let sky_hor = srgb_to_linear(scene.sky.horizon);
        let sky_gnd = srgb_to_linear(scene.sky.ground);

        let scene_uniform = SceneUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [cam.eye.x, cam.eye.y, cam.eye.z, 1.0],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, scene.light.sun_intensity],
            sun_color: [sun_lin[0], sun_lin[1], sun_lin[2], scene.light.ambient_intensity],
            sky_top: [sky_top[0], sky_top[1], sky_top[2], 1.0],
            sky_horizon: [sky_hor[0], sky_hor[1], sky_hor[2], 1.0],
            sky_ground: [sky_gnd[0], sky_gnd[1], sky_gnd[2], 1.0],
        };
        self.queue
            .write_buffer(&self.scene_buf, 0, bytemuck::bytes_of(&scene_uniform));

        // Update object uniforms & skinned joint palettes
        let mut staging = vec![0u8; (self.meshes.len().max(1) as u64 * OBJ_STRIDE) as usize];
        for (i, gm) in self.meshes.iter().enumerate() {
            if let (Some(skin), Some(jbuf)) = (&gm.skin, &gm.joint_buf) {
                let mats = skin.evaluate_joint_matrices(t);
                let raw: [[[f32; 4]; 4]; MAX_JOINTS] =
                    std::array::from_fn(|idx| mats[idx].to_cols_array_2d());
                self.queue.write_buffer(jbuf, 0, bytemuck::cast_slice(&raw));
            }

            let model = world_mats
                .get(&gm.node_name)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let normal_mat = model.inverse().transpose();
            let base_lin = srgb_to_linear(gm.material.color);
            let em_lin = srgb_to_linear(gm.material.emissive);
            let u = ObjectUniform {
                model: model.to_cols_array_2d(),
                normal_mat: normal_mat.to_cols_array_2d(),
                base_color: [base_lin[0], base_lin[1], base_lin[2], gm.material.alpha],
                pbr_params: [
                    gm.material.metallic,
                    gm.material.roughness,
                    gm.material.emissive_strength,
                    if gm.material.unlit { 1.0 } else { 0.0 },
                ],
                emissive: [
                    em_lin[0],
                    em_lin[1],
                    em_lin[2],
                    if gm.skin.is_some() { 1.0 } else { 0.0 },
                ],
            };
            let off = i * OBJ_STRIDE as usize;
            let bytes = bytemuck::bytes_of(&u);
            staging[off..off + bytes.len()].copy_from_slice(bytes);
        }
        self.queue.write_buffer(&self.obj_buf, 0, &staging);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame_encoder"),
            });

        // 1. Shadow Pass (opaque non-decal meshes, including skinned characters!)
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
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
            rpass.set_pipeline(&self.shadow_pipeline);
            rpass.set_bind_group(0, &self.shadow_scene_bind_group, &[]);
            for (i, gm) in self.meshes.iter().enumerate() {
                if gm.material.alpha < 0.5 || gm.has_transparent_tex {
                    continue;
                }
                let node = &scene.nodes[gm.node_index];
                let dyn_off = (i as u32) * (OBJ_STRIDE as u32);
                rpass.set_bind_group(1, &self.obj_bind_group, &[dyn_off]);
                rpass.set_bind_group(2, self.resolve_mat_bg(gm, node, t), &[]);
                rpass.set_vertex_buffer(0, gm.vertex_buf.slice(..));
                rpass.set_index_buffer(gm.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..gm.index_count, 0, 0..1);
            }
        }

        // 2. Main Pass (Sky + Opaque + Alpha/Decals)
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_color_view,
                    resolve_target: Some(&self.resolve_color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_pipeline(&self.sky_pipeline);
            rpass.set_bind_group(0, &self.scene_bind_group, &[]);
            rpass.draw(0..3, 0..1);

            // Opaque pass
            rpass.set_pipeline(&self.opaque_pipeline);
            rpass.set_bind_group(0, &self.scene_bind_group, &[]);
            for (i, gm) in self.meshes.iter().enumerate() {
                if gm.material.alpha < 0.999 || gm.has_transparent_tex {
                    continue;
                }
                let node = &scene.nodes[gm.node_index];
                let dyn_off = (i as u32) * (OBJ_STRIDE as u32);
                rpass.set_bind_group(1, &self.obj_bind_group, &[dyn_off]);
                rpass.set_bind_group(2, self.resolve_mat_bg(gm, node, t), &[]);
                rpass.set_vertex_buffer(0, gm.vertex_buf.slice(..));
                rpass.set_index_buffer(gm.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..gm.index_count, 0, 0..1);
            }

            // Alpha / Face Decal / Cutaway pass
            rpass.set_pipeline(&self.alpha_pipeline);
            rpass.set_bind_group(0, &self.scene_bind_group, &[]);
            for (i, gm) in self.meshes.iter().enumerate() {
                if gm.material.alpha >= 0.999 && !gm.has_transparent_tex {
                    continue;
                }
                let node = &scene.nodes[gm.node_index];
                let dyn_off = (i as u32) * (OBJ_STRIDE as u32);
                rpass.set_bind_group(1, &self.obj_bind_group, &[dyn_off]);
                rpass.set_bind_group(2, self.resolve_mat_bg(gm, node, t), &[]);
                rpass.set_vertex_buffer(0, gm.vertex_buf.slice(..));
                rpass.set_index_buffer(gm.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..gm.index_count, 0, 0..1);
            }
        }

        // 3. Copy resolved texture to CPU readback buffer
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.resolve_color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(Some(encoder.finish()));

        let slice = self.readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()??;

        let mapped = slice.get_mapped_range();
        let unpadded = (self.width * 4) as usize;
        let padded = self.padded_bytes_per_row as usize;
        let mut rgba = vec![0u8; unpadded * self.height as usize];
        for y in 0..self.height as usize {
            let src = &mapped[y * padded..y * padded + unpadded];
            let dst = &mut rgba[y * unpadded..(y + 1) * unpadded];
            dst.copy_from_slice(src);
        }
        drop(mapped);
        self.readback_buf.unmap();

        // 4. Composite any active Picture-in-Picture sub-scenes
        for pip in &mut self.pips {
            let active = pip.def.start.map_or(true, |s| t >= s)
                && pip.def.end.map_or(true, |e| t <= e);
            if !active {
                continue;
            }
            let rel_t = (t - pip.def.start.unwrap_or(0.0) + pip.def.time_offset).max(0.0);
            let pip_t = if pip.def.loop_video && pip.scene.duration > 1e-4 {
                rel_t.rem_euclid(pip.scene.duration)
            } else {
                rel_t.min(pip.scene.duration)
            };

            let sub_frame = pip.renderer.render_frame(&pip.scene, pip_t)?;
            let scaled_border = ((pip.def.border as f32) * (self.width as f32 / 540.0))
                .round()
                .max(if pip.def.border > 0 { 1.0 } else { 0.0 }) as u32;
            composite_pip(
                &mut rgba,
                self.width,
                self.height,
                &sub_frame.rgba,
                pip.px_w,
                pip.px_h,
                pip.px_x,
                pip.px_y,
                scaled_border,
                pip.def.border_color,
            );
            if let (Some(label), Some(ov)) = (&pip.def.label, &self.overlay_engine) {
                ov.draw_pip_label(
                    &mut rgba,
                    self.width,
                    self.height,
                    label,
                    pip.px_x,
                    pip.px_y,
                    pip.px_w as i32,
                    pip.px_h as i32,
                );
            }
        }

        // 5. Draw 2D TrueType overlays (badges, banners, scrolling ticker, captions)
        if let Some(ov) = &self.overlay_engine {
            if !scene.overlays.is_empty() {
                ov.draw_overlays(&mut rgba, self.width, self.height, &scene.overlays, t);
            }
        }

        Ok(FrameResult { rgba, camera: cam })
    }
}
