use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::TAU;

use crate::scene::{
    AnimProp, AnimTrackDef, CameraDef, ConstraintDef, KeyframeDef, NodeDef, SceneDef, TargetRef,
};

#[derive(Debug, Clone)]
pub struct EvaluatedCamera {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
    pub shot_label: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct LocalTrs {
    pos: Vec3,
    rot: Quat,
    scale: Vec3,
    pivot: Vec3,
}

impl LocalTrs {
    fn to_mat4(self) -> Mat4 {
        Mat4::from_translation(self.pos)
            * Mat4::from_quat(self.rot)
            * Mat4::from_scale(self.scale)
            * Mat4::from_translation(-self.pivot)
    }
}

pub fn evaluate_node_face(node: &NodeDef, t: f32) -> Option<String> {
    if !node.face_keys.is_empty() {
        let mut current = node.face_keys[0].face.clone();
        for k in &node.face_keys {
            if t >= k.t {
                current = k.face.clone();
            } else {
                break;
            }
        }
        return Some(current);
    }
    node.material.face.clone()
}

pub fn evaluate_node_world_transforms(scene: &SceneDef, t: f32) -> HashMap<String, Mat4> {
    let mut local_trs: HashMap<String, LocalTrs> = HashMap::with_capacity(scene.nodes.len());
    let mut parents: HashMap<String, Option<String>> = HashMap::with_capacity(scene.nodes.len());

    for node in &scene.nodes {
        local_trs.insert(node.name.clone(), evaluate_local_trs(node, t));
        parents.insert(node.name.clone(), node.parent.clone());
    }

    // 1. Initial FK pass
    let mut world_mats = compute_all_world(&scene.nodes, &local_trs, &parents);

    // 2. Apply procedural rigging constraints (LookAt, 2-Bone Analytical IK)
    if !scene.constraints.is_empty() {
        for constraint in &scene.constraints {
            match constraint {
                ConstraintDef::LookAt {
                    node,
                    target,
                    weight,
                    start,
                    end,
                    blend_time,
                } => {
                    let w = (*weight * constraint_envelope(t, *start, *end, *blend_time))
                        .clamp(0.0, 1.0);
                    if w <= 1e-4 {
                        continue;
                    }
                    let target_pos = resolve_target(target, &world_mats);
                    if let Some(trs) = local_trs.get(node).copied() {
                        let parent_world = parents
                            .get(node)
                            .and_then(|p| p.as_ref())
                            .and_then(|pn| world_mats.get(pn))
                            .copied()
                            .unwrap_or(Mat4::IDENTITY);
                        let (_, parent_rot, _) = parent_world.to_scale_rotation_translation();
                        let joint_world = parent_world.transform_point3(trs.pos);
                        let to_target = (target_pos - joint_world).normalize_or_zero();
                        if to_target.length_squared() > 1e-4 {
                            let local_dir = (parent_rot.inverse() * to_target).normalize_or_zero();
                            // Aim local +Z toward local_dir while keeping up close to +Y
                            let target_rot = look_rotation_z(local_dir, Vec3::Y);
                            if let Some(entry) = local_trs.get_mut(node) {
                                entry.rot = entry.rot.slerp(target_rot, w).normalize();
                            }
                            world_mats = compute_all_world(&scene.nodes, &local_trs, &parents);
                        }
                    }
                }
                ConstraintDef::Ik2Bone {
                    upper,
                    lower,
                    upper_len,
                    lower_len,
                    target,
                    pole,
                    weight,
                    start,
                    end,
                    blend_time,
                } => {
                    let w = (*weight * constraint_envelope(t, *start, *end, *blend_time))
                        .clamp(0.0, 1.0);
                    if w <= 1e-4 {
                        continue;
                    }
                    let target_pos = resolve_target(target, &world_mats);
                    solve_ik_2bone(
                        upper,
                        lower,
                        *upper_len,
                        *lower_len,
                        target_pos,
                        Vec3::from_array(*pole),
                        w,
                        &mut local_trs,
                        &parents,
                        &world_mats,
                    );
                    world_mats = compute_all_world(&scene.nodes, &local_trs, &parents);
                }
            }
        }
    }

    world_mats
}

/// Applies cylindrical Y-axis billboarding for 2.5D sprite nodes after camera is known.
pub fn apply_billboards(
    scene: &SceneDef,
    cam_eye: Vec3,
    world_mats: &mut HashMap<String, Mat4>,
) {
    for node in &scene.nodes {
        if !node.billboard {
            continue;
        }
        if let Some(mat) = world_mats.get_mut(&node.name) {
            let (scale, _rot, pos) = mat.to_scale_rotation_translation();
            let to_cam = Vec3::new(cam_eye.x - pos.x, 0.0, cam_eye.z - pos.z);
            if to_cam.length_squared() > 1e-5 {
                let yaw = to_cam.x.atan2(to_cam.z);
                let rot = Quat::from_rotation_y(yaw);
                *mat = Mat4::from_scale_rotation_translation(scale, rot, pos);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_ik_2bone(
    upper_name: &str,
    lower_name: &str,
    l1: f32,
    l2: f32,
    target_pos: Vec3,
    pole_hint: Vec3,
    weight: f32,
    local_trs: &mut HashMap<String, LocalTrs>,
    parents: &HashMap<String, Option<String>>,
    world_mats: &HashMap<String, Mat4>,
) {
    let Some(upper_trs) = local_trs.get(upper_name).copied() else {
        return;
    };
    if !local_trs.contains_key(lower_name) {
        return;
    }

    let parent_world = parents
        .get(upper_name)
        .and_then(|p| p.as_ref())
        .and_then(|pn| world_mats.get(pn))
        .copied()
        .unwrap_or(Mat4::IDENTITY);
    let (_, parent_rot, _) = parent_world.to_scale_rotation_translation();

    // Shoulder / hip joint position in world space
    let shoulder = parent_world.transform_point3(upper_trs.pos);
    let to_target = target_pos - shoulder;
    let raw_dist = to_target.length();
    if raw_dist < 1e-5 {
        return;
    }

    let min_d = (l1 - l2).abs() + 0.005;
    let max_d = (l1 + l2) - 0.005;
    let d = raw_dist.clamp(min_d, max_d);
    let dir = to_target / raw_dist;

    // Law of Cosines for shoulder elevation angle in the bend plane
    let cos_alpha = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let sin_alpha = (1.0 - cos_alpha * cos_alpha).max(0.0).sqrt();

    // Bend plane direction orthogonal to `dir`
    let pole = pole_hint.normalize_or_zero();
    let mut bend_dir = pole - dir * pole.dot(dir);
    if bend_dir.length_squared() < 1e-5 {
        let fallback = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        bend_dir = fallback - dir * fallback.dot(dir);
    }
    bend_dir = bend_dir.normalize();

    let elbow = shoulder + dir * (l1 * cos_alpha) + bend_dir * (l1 * sin_alpha);
    let upper_dir_world = (elbow - shoulder).normalize();
    let lower_dir_world = (target_pos - elbow).normalize_or_zero();

    // 1. Rotate upper bone so local -Y points along upper_dir_world
    let upper_dir_local = (parent_rot.inverse() * upper_dir_world).normalize();
    let upper_target_rot = Quat::from_rotation_arc(Vec3::NEG_Y, upper_dir_local);
    let new_upper_rot = upper_trs.rot.slerp(upper_target_rot, weight).normalize();
    if let Some(u) = local_trs.get_mut(upper_name) {
        u.rot = new_upper_rot;
    }

    // 2. Rotate lower bone so its local -Y points along lower_dir_world (zero twist!)
    let upper_world_rot = (parent_rot * new_upper_rot).normalize();
    if lower_dir_world.length_squared() > 1e-5 {
        let lower_dir_local = (upper_world_rot.inverse() * lower_dir_world).normalize();
        let lower_target_rot = Quat::from_rotation_arc(Vec3::NEG_Y, lower_dir_local);
        if let Some(l) = local_trs.get_mut(lower_name) {
            l.rot = l.rot.slerp(lower_target_rot, weight).normalize();
        }
    }
}

fn look_rotation_z(forward: Vec3, up_hint: Vec3) -> Quat {
    let f = forward.normalize_or_zero();
    if f.length_squared() < 1e-5 {
        return Quat::IDENTITY;
    }
    let up = if f.dot(up_hint).abs() > 0.99 {
        Vec3::X
    } else {
        up_hint
    };
    let r = up.cross(f).normalize();
    let u = f.cross(r).normalize();
    let m = glam::Mat3::from_cols(r, u, f);
    Quat::from_mat3(&m).normalize()
}

fn constraint_envelope(t: f32, start: Option<f32>, end: Option<f32>, blend: f32) -> f32 {
    let b = blend.max(1e-4);
    let mut w = 1.0f32;
    if let Some(s) = start {
        if t < s {
            return 0.0;
        }
        w = w.min(((t - s) / b).clamp(0.0, 1.0));
    }
    if let Some(e) = end {
        if t > e {
            return 0.0;
        }
        w = w.min(((e - t) / b).clamp(0.0, 1.0));
    }
    // Smoothstep for natural ease-in/out
    w * w * (3.0 - 2.0 * w)
}

fn compute_all_world(
    nodes: &[NodeDef],
    local_trs: &HashMap<String, LocalTrs>,
    parents: &HashMap<String, Option<String>>,
) -> HashMap<String, Mat4> {
    let mut world_mats: HashMap<String, Mat4> = HashMap::with_capacity(nodes.len());
    for node in nodes {
        resolve_world(&node.name, local_trs, parents, &mut world_mats, 0);
    }
    world_mats
}

fn resolve_world(
    name: &str,
    local_trs: &HashMap<String, LocalTrs>,
    parents: &HashMap<String, Option<String>>,
    world_mats: &mut HashMap<String, Mat4>,
    depth: usize,
) -> Mat4 {
    if let Some(&m) = world_mats.get(name) {
        return m;
    }
    let local = local_trs
        .get(name)
        .map(|t| t.to_mat4())
        .unwrap_or(Mat4::IDENTITY);
    let world = if depth < 32 {
        if let Some(Some(parent_name)) = parents.get(name) {
            let parent_m = resolve_world(parent_name, local_trs, parents, world_mats, depth + 1);
            parent_m * local
        } else {
            local
        }
    } else {
        local
    };
    world_mats.insert(name.to_string(), world);
    world
}

fn evaluate_local_trs(node: &NodeDef, t: f32) -> LocalTrs {
    let mut pos = Vec3::from_array(node.position);
    let mut rot_deg = Vec3::from_array(node.rotation);
    let mut scl = Vec3::from_array(node.scale);

    // 1. Keyframes first (base pose)
    for track in &node.anim {
        if let AnimTrackDef::Keyframes { prop, keys } = track {
            if let Some(val) = sample_keyframes(keys, t) {
                match prop {
                    AnimProp::Position => pos = val,
                    AnimProp::Rotation => rot_deg = val,
                    AnimProp::Scale => scl = val,
                }
            }
        }
    }

    // 2. Oscillators additively on top
    for track in &node.anim {
        if let AnimTrackDef::Oscillate {
            prop,
            axis,
            amplitude,
            freq,
            phase,
            start,
            end,
        } = track
        {
            let active = start.map_or(true, |s| t >= s) && end.map_or(true, |e| t <= e);
            if active && *axis < 3 {
                let local_t = t - start.unwrap_or(0.0);
                let delta = (local_t * freq * TAU + phase).sin() * amplitude;
                match prop {
                    AnimProp::Position => pos[*axis] += delta,
                    AnimProp::Rotation => rot_deg[*axis] += delta,
                    AnimProp::Scale => scl[*axis] += delta,
                }
            }
        }
    }

    let rot = Quat::from_euler(
        EulerRot::XYZ,
        rot_deg.x.to_radians(),
        rot_deg.y.to_radians(),
        rot_deg.z.to_radians(),
    );

    LocalTrs {
        pos,
        rot,
        scale: scl,
        pivot: Vec3::from_array(node.pivot),
    }
}

fn sample_keyframes(keys: &[KeyframeDef], t: f32) -> Option<Vec3> {
    if keys.is_empty() {
        return None;
    }
    if t <= keys[0].t {
        return Some(Vec3::from_array(keys[0].value));
    }
    for pair in keys.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if t <= b.t {
            let span = (b.t - a.t).max(1e-6);
            let u = b.easing.apply((t - a.t) / span);
            return Some(Vec3::from_array(a.value).lerp(Vec3::from_array(b.value), u));
        }
    }
    Some(Vec3::from_array(keys[keys.len() - 1].value))
}

fn resolve_target(target: &TargetRef, world_mats: &HashMap<String, Mat4>) -> Vec3 {
    match target {
        TargetRef::Point(p) => Vec3::from_array(*p),
        TargetRef::Node { node, offset } => {
            let base = world_mats
                .get(node)
                .map(|m| m.transform_point3(Vec3::ZERO))
                .unwrap_or(Vec3::ZERO);
            base + Vec3::from_array(*offset)
        }
    }
}

pub fn evaluate_camera(
    scene: &SceneDef,
    t: f32,
    world_mats: &HashMap<String, Mat4>,
) -> EvaluatedCamera {
    let shot = scene
        .shots
        .iter()
        .find(|s| t >= s.start && t <= s.end)
        .or_else(|| scene.shots.last());

    let Some(shot) = shot else {
        return EvaluatedCamera {
            eye: Vec3::new(0.0, 2.5, 6.5),
            target: Vec3::new(0.0, 1.0, 0.0),
            fov_deg: 45.0,
            shot_label: None,
        };
    };

    let span = (shot.end - shot.start).max(1e-6);
    let raw_u = ((t - shot.start) / span).clamp(0.0, 1.0);

    let (mut eye, mut target, fov_deg, shake) = match &shot.camera {
        CameraDef::Dolly {
            from,
            to,
            target,
            target_to,
            fov,
            fov_to,
            easing,
            shake,
        } => {
            let u = easing.apply(raw_u);
            let p0 = Vec3::from_array(*from);
            let p1 = to.map(Vec3::from_array).unwrap_or(p0);
            let eye = p0.lerp(p1, u);

            let t0 = resolve_target(target, world_mats);
            let t1 = target_to
                .as_ref()
                .map(|tr| resolve_target(tr, world_mats))
                .unwrap_or(t0);
            let tgt = t0.lerp(t1, u);

            let f1 = fov_to.unwrap_or(*fov);
            let fov_now = *fov + (f1 - *fov) * u;
            (eye, tgt, fov_now, *shake)
        }
        CameraDef::Orbit {
            target,
            radius,
            radius_to,
            az_start,
            az_end,
            el,
            fov,
            easing,
            shake,
        } => {
            let u = easing.apply(raw_u);
            let tgt = resolve_target(target, world_mats);
            let r = *radius + (radius_to.unwrap_or(*radius) - *radius) * u;
            let az = (*az_start + (*az_end - *az_start) * u).to_radians();
            let el_rad = el.to_radians();
            let eye = tgt
                + Vec3::new(
                    r * el_rad.cos() * az.sin(),
                    r * el_rad.sin(),
                    r * el_rad.cos() * az.cos(),
                );
            (eye, tgt, *fov, *shake)
        }
    };

    if shake > 0.0 {
        let sx = ((t * 37.0).sin() + 0.5 * (t * 73.0).cos()) * shake;
        let sy = ((t * 43.0).cos() + 0.5 * (t * 89.0).sin()) * shake;
        let sz = ((t * 29.0).sin()) * shake * 0.5;
        let offset = Vec3::new(sx, sy, sz);
        eye += offset;
        target += offset * 0.6;
    }

    EvaluatedCamera {
        eye,
        target,
        fov_deg,
        shot_label: shot.label.clone(),
    }
}
