// =========================================================================
// Forma-Motion v0.2 WGSL Shaders (GPU Skinning + Shadows + Sky + PBR/Decals)
// =========================================================================

struct SceneUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,       // xyz = normalized dir toward sun, w = sun_intensity
    sun_color: vec4<f32>,     // xyz = sun linear color, w = ambient_intensity
    sky_top: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_ground: vec4<f32>,
};

struct ObjectUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    base_color: vec4<f32>,    // rgb = linear base color, a = alpha
    pbr_params: vec4<f32>,    // x = metallic, y = roughness, z = emissive_strength, w = unlit (0 or 1)
    emissive: vec4<f32>,      // rgb = linear emissive color, w = is_skinned (0 or 1)
};

@group(0) @binding(0)
var<uniform> scene: SceneUniform;

@group(0) @binding(1)
var shadow_map: texture_depth_2d;

@group(0) @binding(2)
var shadow_sampler: sampler_comparison;

@group(1) @binding(0)
var<uniform> obj: ObjectUniform;

@group(2) @binding(0)
var albedo_tex: texture_2d<f32>;

@group(2) @binding(1)
var albedo_sampler: sampler;

@group(2) @binding(2)
var<storage, read> joint_mats: array<mat4x4<f32>>;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
};

fn compute_skin_matrix(joints: vec4<u32>, weights: vec4<f32>) -> mat4x4<f32> {
    if obj.emissive.w < 0.5 {
        return mat4x4<f32>(
            vec4<f32>(1.0, 0.0, 0.0, 0.0),
            vec4<f32>(0.0, 1.0, 0.0, 0.0),
            vec4<f32>(0.0, 0.0, 1.0, 0.0),
            vec4<f32>(0.0, 0.0, 0.0, 1.0),
        );
    }
    return joint_mats[joints.x] * weights.x
         + joint_mats[joints.y] * weights.y
         + joint_mats[joints.z] * weights.z
         + joint_mats[joints.w] * weights.w;
}

// ---------------- SHADOW PASS ----------------

@vertex
fn vs_shadow(in: VertexIn) -> @builtin(position) vec4<f32> {
    let skin = compute_skin_matrix(in.joints, in.weights);
    let world_pos = obj.model * (skin * vec4<f32>(in.position, 1.0));
    return scene.light_view_proj * world_pos;
}

// ---------------- SKY PASS ----------------

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vid];
    var out: SkyOut;
    out.pos = vec4<f32>(p, 0.9999, 1.0);
    out.ndc = p;
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far_clip = scene.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let far_world = far_clip.xyz / far_clip.w;
    let dir = normalize(far_world - scene.camera_pos.xyz);

    let y = dir.y;
    var col: vec3<f32>;
    if y >= 0.0 {
        let t = pow(clamp(y, 0.0, 1.0), 0.55);
        col = mix(scene.sky_horizon.xyz, scene.sky_top.xyz, t);
    } else {
        let t = clamp(-y * 4.0, 0.0, 1.0);
        col = mix(scene.sky_horizon.xyz, scene.sky_ground.xyz, t);
    }

    let sun_dot = max(dot(dir, normalize(scene.sun_dir.xyz)), 0.0);
    let halo = pow(sun_dot, 14.0) * 0.45;
    let disc = smoothstep(0.997, 0.9992, sun_dot) * 2.2;
    col = col + scene.sun_color.xyz * (halo + disc);

    return vec4<f32>(linear_to_srgb(aces_tonemap(col)), 1.0);
}

// ---------------- MAIN PBR-LITE + DECAL PASS ----------------

struct MainOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> MainOut {
    let skin = compute_skin_matrix(in.joints, in.weights);
    let skinned_pos = skin * vec4<f32>(in.position, 1.0);
    let skinned_norm = (skin * vec4<f32>(in.normal, 0.0)).xyz;
    let wp = obj.model * skinned_pos;
    let wn = normalize((obj.normal_mat * vec4<f32>(skinned_norm, 0.0)).xyz);
    var out: MainOut;
    out.clip_pos = scene.view_proj * wp;
    out.world_pos = wp.xyz;
    out.world_normal = wn;
    out.uv = in.uv;
    return out;
}

fn sample_shadow_pcf(world_pos: vec3<f32>, normal: vec3<f32>, sun_dir: vec3<f32>) -> f32 {
    let ndotl = max(dot(normal, sun_dir), 0.0);
    let bias = max(0.004 * (1.0 - ndotl), 0.0015);
    let biased_pos = world_pos + normal * 0.035;
    let clip = scene.light_view_proj * vec4<f32>(biased_pos, 1.0);
    let ndc = clip.xyz / clip.w;

    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z - bias;

    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || depth > 1.0 {
        return 1.0;
    }

    let texel = 1.0 / 2048.0;
    var sum = 0.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let off = vec2<f32>(f32(x), f32(y)) * texel;
            sum = sum + textureSampleCompare(shadow_map, shadow_sampler, uv + off, depth);
        }
    }
    return sum / 9.0;
}

@fragment
fn fs_main(in: MainOut) -> @location(0) vec4<f32> {
    let tex_sample = textureSample(albedo_tex, albedo_sampler, in.uv);
    let alpha = obj.base_color.a * tex_sample.a;
    if alpha < 0.02 {
        discard;
    }

    let albedo = obj.base_color.rgb * tex_sample.rgb;

    // Unlit path (crisp 2D cartoon face decals & 2.5D sprites)
    if obj.pbr_params.w > 0.5 {
        return vec4<f32>(linear_to_srgb(albedo), alpha);
    }

    let N = normalize(in.world_normal);
    let V = normalize(scene.camera_pos.xyz - in.world_pos);
    let L = normalize(scene.sun_dir.xyz);
    let H = normalize(L + V);

    let metallic = clamp(obj.pbr_params.x, 0.0, 1.0);
    let roughness = clamp(obj.pbr_params.y, 0.05, 1.0);
    let em_strength = obj.pbr_params.z;

    let ndotl = max(dot(N, L), 0.0);
    let ndotv = max(dot(N, V), 0.001);
    let ndoth = max(dot(N, H), 0.0);
    let vdoth = max(dot(V, H), 0.0);

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - vdoth, 5.0);

    let a = roughness * roughness;
    let a2 = a * a;
    let denom_d = (ndoth * ndoth * (a2 - 1.0) + 1.0);
    let D = a2 / (3.14159265 * denom_d * denom_d + 0.0001);

    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let g_v = ndotv / (ndotv * (1.0 - k) + k);
    let g_l = ndotl / (ndotl * (1.0 - k) + k);
    let G = g_v * g_l;

    let spec = (D * G * fresnel) / (4.0 * ndotv * ndotl + 0.001);
    let kd = (vec3<f32>(1.0) - fresnel) * (1.0 - metallic);
    let diffuse = kd * albedo / 3.14159265;

    let shadow = sample_shadow_pcf(in.world_pos, N, L);
    let direct = (diffuse + spec) * scene.sun_color.xyz * scene.sun_dir.w * ndotl * shadow;

    let hemi_t = N.y * 0.5 + 0.5;
    let hemi_col = mix(scene.sky_ground.xyz, scene.sky_horizon.xyz, hemi_t);
    let ambient = albedo * hemi_col * scene.sun_color.w * (1.0 - metallic * 0.65);

    let rim = pow(1.0 - ndotv, 3.0) * 0.12 * scene.sky_horizon.xyz;
    let emissive = obj.emissive.rgb * em_strength;

    let hdr = direct + ambient + rim + emissive;
    let final_rgb = linear_to_srgb(aces_tonemap(hdr));
    return vec4<f32>(final_rgb, alpha);
}
