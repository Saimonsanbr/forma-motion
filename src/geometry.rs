use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::Path;

use crate::scene::{MaterialDef, MeshDef};

pub const MAX_JOINTS: usize = 64;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

impl Vertex {
    pub fn rigid(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position,
            normal,
            uv,
            joints: [0, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }

    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Uint32x4,
                },
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        }
    }
}

/// Runtime data for an animated/skinned glTF asset (e.g. Mixamo / BoneDry / Blender GLB).
#[derive(Clone)]
pub struct SkinnedRigData {
    pub joints: Vec<usize>, // glTF node indices
    pub inverse_bind_matrices: Vec<Mat4>,
    pub node_parents: HashMap<usize, usize>,
    pub rest_trs: HashMap<usize, (Vec3, Quat, Vec3)>,
    pub anim_duration: f32,
    pub anim_speed: f32,
    pub channels: Vec<GltfChannel>,
}

#[derive(Clone)]
pub struct GltfChannel {
    pub target_node: usize,
    pub times: Vec<f32>,
    pub values: GltfChannelValues,
}

#[derive(Clone)]
pub enum GltfChannelValues {
    Translations(Vec<Vec3>),
    Rotations(Vec<Quat>),
    Scales(Vec<Vec3>),
}

impl SkinnedRigData {
    pub fn evaluate_joint_matrices(&self, t: f32) -> [Mat4; MAX_JOINTS] {
        let mut out = [Mat4::IDENTITY; MAX_JOINTS];
        let mut trs = self.rest_trs.clone();

        if self.anim_duration > 1e-5 && !self.channels.is_empty() {
            let local_t = (t * self.anim_speed).rem_euclid(self.anim_duration);
            for ch in &self.channels {
                if ch.times.is_empty() {
                    continue;
                }
                let entry = trs
                    .entry(ch.target_node)
                    .or_insert((Vec3::ZERO, Quat::IDENTITY, Vec3::ONE));
                let (i0, i1, frac) = find_key_pair(&ch.times, local_t);
                match &ch.values {
                    GltfChannelValues::Translations(v) => {
                        entry.0 = v[i0].lerp(v[i1], frac);
                    }
                    GltfChannelValues::Rotations(v) => {
                        entry.1 = v[i0].slerp(v[i1], frac).normalize();
                    }
                    GltfChannelValues::Scales(v) => {
                        entry.2 = v[i0].lerp(v[i1], frac);
                    }
                }
            }
        }

        let mut world_cache: HashMap<usize, Mat4> = HashMap::new();
        for (slot, &joint_node) in self.joints.iter().take(MAX_JOINTS).enumerate() {
            let world = resolve_gltf_world(joint_node, &trs, &self.node_parents, &mut world_cache, 0);
            let ibm = self
                .inverse_bind_matrices
                .get(slot)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            out[slot] = world * ibm;
        }
        out
    }
}

fn find_key_pair(times: &[f32], t: f32) -> (usize, usize, f32) {
    if times.len() <= 1 || t <= times[0] {
        return (0, 0, 0.0);
    }
    let last = times.len() - 1;
    if t >= times[last] {
        return (last, last, 0.0);
    }
    for i in 0..last {
        if t <= times[i + 1] {
            let span = (times[i + 1] - times[i]).max(1e-6);
            return (i, i + 1, ((t - times[i]) / span).clamp(0.0, 1.0));
        }
    }
    (last, last, 0.0)
}

fn resolve_gltf_world(
    node: usize,
    trs: &HashMap<usize, (Vec3, Quat, Vec3)>,
    parents: &HashMap<usize, usize>,
    cache: &mut HashMap<usize, Mat4>,
    depth: usize,
) -> Mat4 {
    if let Some(&m) = cache.get(&node) {
        return m;
    }
    let (p, r, s) = trs
        .get(&node)
        .copied()
        .unwrap_or((Vec3::ZERO, Quat::IDENTITY, Vec3::ONE));
    let local = Mat4::from_scale_rotation_translation(s, r, p);
    let world = if depth < 64 {
        if let Some(&parent) = parents.get(&node) {
            resolve_gltf_world(parent, trs, parents, cache, depth + 1) * local
        } else {
            local
        }
    } else {
        local
    };
    cache.insert(node, world);
    world
}

pub struct MeshPart {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material_override: Option<MaterialDef>,
    pub skin: Option<SkinnedRigData>,
}

pub fn build_mesh(def: &MeshDef, base_dir: &Path) -> Result<Vec<MeshPart>> {
    match def {
        MeshDef::Box { size } => Ok(vec![make_box(size[0], size[1], size[2])]),
        MeshDef::Cylinder {
            radius,
            height,
            segs,
        } => Ok(vec![make_cylinder(*radius, *height, (*segs).max(6))]),
        MeshDef::Cone {
            radius,
            height,
            segs,
        } => Ok(vec![make_cone(*radius, *height, (*segs).max(6))]),
        MeshDef::Sphere { radius, segs } => Ok(vec![make_sphere(*radius, (*segs).max(8))]),
        MeshDef::Plane { size } => Ok(vec![make_plane(size[0], size[1])]),
        MeshDef::Quad { size } => Ok(vec![make_quad(size[0], size[1])]),
        MeshDef::Glb {
            path,
            anim_clip,
            anim_speed,
        } => {
            let full_path = if Path::new(path).is_absolute() {
                Path::new(path).to_path_buf()
            } else {
                base_dir.join(path)
            };
            load_glb(&full_path, *anim_clip, *anim_speed)
        }
    }
}

fn make_box(sx: f32, sy: f32, sz: f32) -> MeshPart {
    let hx = sx * 0.5;
    let hy = sy * 0.5;
    let hz = sz * 0.5;
    let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]]),
        ([0.0, 0.0, -1.0], [[hx, -hy, -hz], [-hx, -hy, -hz], [-hx, hy, -hz], [hx, hy, -hz]]),
        ([1.0, 0.0, 0.0], [[hx, -hy, hz], [hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz]]),
        ([-1.0, 0.0, 0.0], [[-hx, -hy, -hz], [-hx, -hy, hz], [-hx, hy, hz], [-hx, hy, -hz]]),
        ([0.0, 1.0, 0.0], [[-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz], [-hx, hy, -hz]]),
        ([0.0, -1.0, 0.0], [[-hx, -hy, -hz], [hx, -hy, -hz], [hx, -hy, hz], [-hx, -hy, hz]]),
    ];

    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (n, corners) in faces {
        let base = vertices.len() as u32;
        for (p, uv) in corners.into_iter().zip(uvs) {
            vertices.push(Vertex::rigid(p, n, uv));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn make_plane(sx: f32, sz: f32) -> MeshPart {
    let hx = sx * 0.5;
    let hz = sz * 0.5;
    let n = [0.0, 1.0, 0.0];
    let vertices = vec![
        Vertex::rigid([-hx, 0.0, hz], n, [0.0, 1.0]),
        Vertex::rigid([hx, 0.0, hz], n, [1.0, 1.0]),
        Vertex::rigid([hx, 0.0, -hz], n, [1.0, 0.0]),
        Vertex::rigid([-hx, 0.0, -hz], n, [0.0, 0.0]),
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn make_quad(sx: f32, sy: f32) -> MeshPart {
    let hx = sx * 0.5;
    let hy = sy * 0.5;
    let n = [0.0, 0.0, 1.0];
    let vertices = vec![
        Vertex::rigid([-hx, -hy, 0.0], n, [0.0, 1.0]),
        Vertex::rigid([hx, -hy, 0.0], n, [1.0, 1.0]),
        Vertex::rigid([hx, hy, 0.0], n, [1.0, 0.0]),
        Vertex::rigid([-hx, hy, 0.0], n, [0.0, 0.0]),
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn make_cylinder(radius: f32, height: f32, segs: u32) -> MeshPart {
    let hy = height * 0.5;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let a = u * 2.0 * PI;
        let (s, c) = a.sin_cos();
        vertices.push(Vertex::rigid([radius * c, -hy, radius * s], [c, 0.0, s], [u, 1.0]));
        vertices.push(Vertex::rigid([radius * c, hy, radius * s], [c, 0.0, s], [u, 0.0]));
    }
    for i in 0..segs {
        let b = i * 2;
        indices.extend_from_slice(&[b, b + 1, b + 3, b, b + 3, b + 2]);
    }

    let top_center = vertices.len() as u32;
    vertices.push(Vertex::rigid([0.0, hy, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5]));
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * 2.0 * PI;
        let (s, c) = a.sin_cos();
        vertices.push(Vertex::rigid(
            [radius * c, hy, radius * s],
            [0.0, 1.0, 0.0],
            [0.5 + 0.5 * c, 0.5 + 0.5 * s],
        ));
    }
    for i in 0..segs {
        indices.extend_from_slice(&[top_center, top_center + 1 + i + 1, top_center + 1 + i]);
    }

    let bot_center = vertices.len() as u32;
    vertices.push(Vertex::rigid([0.0, -hy, 0.0], [0.0, -1.0, 0.0], [0.5, 0.5]));
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * 2.0 * PI;
        let (s, c) = a.sin_cos();
        vertices.push(Vertex::rigid(
            [radius * c, -hy, radius * s],
            [0.0, -1.0, 0.0],
            [0.5 + 0.5 * c, 0.5 + 0.5 * s],
        ));
    }
    for i in 0..segs {
        indices.extend_from_slice(&[bot_center, bot_center + 1 + i, bot_center + 1 + i + 1]);
    }

    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn make_cone(radius: f32, height: f32, segs: u32) -> MeshPart {
    let hy = height * 0.5;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let slope_y = radius / (radius * radius + height * height).sqrt();
    let slope_r = height / (radius * radius + height * height).sqrt();

    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * 2.0 * PI;
        let a1 = ((i + 1) as f32 / segs as f32) * 2.0 * PI;
        let am = 0.5 * (a0 + a1);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let (sm, cm) = am.sin_cos();

        let base = vertices.len() as u32;
        vertices.push(Vertex::rigid([0.0, hy, 0.0], [cm * slope_r, slope_y, sm * slope_r], [0.5, 0.0]));
        vertices.push(Vertex::rigid([radius * c1, -hy, radius * s1], [c1 * slope_r, slope_y, s1 * slope_r], [1.0, 1.0]));
        vertices.push(Vertex::rigid([radius * c0, -hy, radius * s0], [c0 * slope_r, slope_y, s0 * slope_r], [0.0, 1.0]));
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    let bot_center = vertices.len() as u32;
    vertices.push(Vertex::rigid([0.0, -hy, 0.0], [0.0, -1.0, 0.0], [0.5, 0.5]));
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * 2.0 * PI;
        let (s, c) = a.sin_cos();
        vertices.push(Vertex::rigid([radius * c, -hy, radius * s], [0.0, -1.0, 0.0], [0.5 + 0.5 * c, 0.5 + 0.5 * s]));
    }
    for i in 0..segs {
        indices.extend_from_slice(&[bot_center, bot_center + 1 + i, bot_center + 1 + i + 1]);
    }

    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn make_sphere(radius: f32, segs: u32) -> MeshPart {
    let rings = (segs / 2).max(6);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for y in 0..=rings {
        let v = y as f32 / rings as f32;
        let phi = v * PI;
        let (sp, cp) = phi.sin_cos();
        for x in 0..=segs {
            let u = x as f32 / segs as f32;
            let theta = u * 2.0 * PI;
            let (st, ct) = theta.sin_cos();
            let nx = sp * ct;
            let ny = cp;
            let nz = sp * st;
            vertices.push(Vertex::rigid([radius * nx, radius * ny, radius * nz], [nx, ny, nz], [u, v]));
        }
    }

    let stride = segs + 1;
    for y in 0..rings {
        for x in 0..segs {
            let a = y * stride + x;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }

    MeshPart {
        vertices,
        indices,
        material_override: None,
        skin: None,
    }
}

fn load_glb(path: &Path, anim_clip: Option<usize>, anim_speed: f32) -> Result<Vec<MeshPart>> {
    let (doc, buffers, _) =
        gltf::import(path).with_context(|| format!("failed to import glb: {}", path.display()))?;

    // Build parent map & rest TRS for skinning
    let mut node_parents = HashMap::new();
    let mut rest_trs = HashMap::new();
    for node in doc.nodes() {
        let (t, r, s) = node.transform().decomposed();
        rest_trs.insert(
            node.index(),
            (Vec3::from_array(t), Quat::from_array(r), Vec3::from_array(s)),
        );
        for child in node.children() {
            node_parents.insert(child.index(), node.index());
        }
    }

    // Extract requested animation clip (or clip 0 if skinned and none specified)
    let clip_idx = anim_clip.unwrap_or(0);
    let mut channels = Vec::new();
    let mut anim_duration = 0.0f32;
    if let Some(anim) = doc.animations().nth(clip_idx) {
        for ch in anim.channels() {
            let reader = ch.reader(|buf| Some(&buffers[buf.index()]));
            let Some(times_iter) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = times_iter.collect();
            if let Some(&max_t) = times.last() {
                anim_duration = anim_duration.max(max_t);
            }
            let values = match reader.read_outputs() {
                Some(gltf::animation::util::ReadOutputs::Translations(it)) => {
                    GltfChannelValues::Translations(it.map(Vec3::from_array).collect())
                }
                Some(gltf::animation::util::ReadOutputs::Rotations(it)) => {
                    GltfChannelValues::Rotations(
                        it.into_f32().map(Quat::from_array).collect(),
                    )
                }
                Some(gltf::animation::util::ReadOutputs::Scales(it)) => {
                    GltfChannelValues::Scales(it.map(Vec3::from_array).collect())
                }
                _ => continue,
            };
            channels.push(GltfChannel {
                target_node: ch.target().node().index(),
                times,
                values,
            });
        }
    }

    let mut parts = Vec::new();
    for scene in doc.scenes() {
        for node in scene.nodes() {
            collect_gltf_node(
                &node,
                Mat4::IDENTITY,
                &buffers,
                &node_parents,
                &rest_trs,
                &channels,
                anim_duration,
                anim_speed,
                &mut parts,
            );
        }
    }
    Ok(parts)
}

#[allow(clippy::too_many_arguments)]
fn collect_gltf_node(
    node: &gltf::Node,
    parent_xform: Mat4,
    buffers: &[gltf::buffer::Data],
    node_parents: &HashMap<usize, usize>,
    rest_trs: &HashMap<usize, (Vec3, Quat, Vec3)>,
    channels: &[GltfChannel],
    anim_duration: f32,
    anim_speed: f32,
    out: &mut Vec<MeshPart>,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent_xform * local;
    let normal_mat = world.inverse().transpose();

    let skin_data = node.skin().map(|skin| {
        let reader = skin.reader(|buf| Some(&buffers[buf.index()]));
        let ibms: Vec<Mat4> = reader
            .read_inverse_bind_matrices()
            .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_default();
        let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
        SkinnedRigData {
            joints,
            inverse_bind_matrices: ibms,
            node_parents: node_parents.clone(),
            rest_trs: rest_trs.clone(),
            anim_duration,
            anim_speed,
            channels: channels.to_vec(),
        }
    });

    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            let reader = prim.reader(|buf| Some(&buffers[buf.index()]));
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let positions: Vec<[f32; 3]> = pos_iter.collect();
            let normals: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|it| it.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);
            let joints: Vec<[u32; 4]> = reader
                .read_joints(0)
                .map(|j| {
                    j.into_u16()
                        .map(|a| [a[0] as u32, a[1] as u32, a[2] as u32, a[3] as u32])
                        .collect()
                })
                .unwrap_or_else(|| vec![[0, 0, 0, 0]; positions.len()]);
            let weights: Vec<[f32; 4]> = reader
                .read_weights(0)
                .map(|w| w.into_f32().collect())
                .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; positions.len()]);

            let is_skinned = skin_data.is_some();
            let mut vertices = Vec::with_capacity(positions.len());
            for i in 0..positions.len() {
                // Skinned meshes stay in bind space; rigid meshes bake node world transform
                let (p, n) = if is_skinned {
                    (positions[i], normals[i])
                } else {
                    let wp = world.transform_point3(Vec3::from_array(positions[i]));
                    let wn = normal_mat
                        .transform_vector3(Vec3::from_array(normals[i]))
                        .normalize_or_zero();
                    (wp.to_array(), wn.to_array())
                };
                vertices.push(Vertex {
                    position: p,
                    normal: n,
                    uv: uvs[i],
                    joints: joints[i],
                    weights: weights[i],
                });
            }

            let indices: Vec<u32> = reader
                .read_indices()
                .map(|it| it.into_u32().collect())
                .unwrap_or_else(|| (0..vertices.len() as u32).collect());

            let pbr = prim.material().pbr_metallic_roughness();
            let bc = pbr.base_color_factor();
            let em = prim.material().emissive_factor();
            let em_strength = if em[0] > 0.0 || em[1] > 0.0 || em[2] > 0.0 {
                1.0
            } else {
                0.0
            };

            out.push(MeshPart {
                vertices,
                indices,
                material_override: Some(MaterialDef {
                    color: [
                        bc[0].powf(1.0 / 2.2),
                        bc[1].powf(1.0 / 2.2),
                        bc[2].powf(1.0 / 2.2),
                    ],
                    alpha: bc[3],
                    metallic: pbr.metallic_factor(),
                    roughness: pbr.roughness_factor(),
                    emissive: em,
                    emissive_strength: em_strength,
                    texture: None,
                    face: None,
                    unlit: false,
                }),
                skin: skin_data.clone(),
            });
        }
    }

    for child in node.children() {
        collect_gltf_node(
            &child,
            world,
            buffers,
            node_parents,
            rest_trs,
            channels,
            anim_duration,
            anim_speed,
            out,
        );
    }
}
