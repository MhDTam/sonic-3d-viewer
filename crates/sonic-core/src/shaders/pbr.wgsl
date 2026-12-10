const PI: f32 = 3.14159265359;

struct FrameUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,       // xyz = eye, w = exposure
    light_dir: vec4<f32>,        // xyz = normalized dir toward light, w = shadow_enabled (0/1)
    // x = render_mode (0..7), y = studio_preset (0..3), z = env_rotation, w = tone_mapping (0/1)
    render_params: vec4<f32>,
    // x = theme (0=light, 1=dark), y = selection_outline (0/1), z = has_custom_hdr (0/1), w = grid_y
    misc_params: vec4<f32>,
    // x = grid_spacing, y = shadow_bias, z = scene_radius, w = transparent_bg
    grid_params: vec4<f32>,
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    // x = selected (0/1), y = highlight_pulse, z/w unused
    flags: vec4<f32>,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    emissive: vec4<f32>,         // xyz = emissive, w = alpha_cutoff (-1 if opaque/blend)
    // x = metallic, y = roughness, z = normal_scale, w = occlusion_strength
    pbr_params: vec4<f32>,
    // x = has_normal_map, y = unlit, z = alpha_mode (0=opaque,1=mask,2=blend), w = unused
    mat_flags: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var env_tex: texture_2d<f32>;
@group(0) @binding(4) var env_sampler: sampler;

@group(1) @binding(0) var<uniform> obj: ModelUniform;

@group(2) @binding(0) var<uniform> mat: MaterialUniform;
@group(2) @binding(1) var tex_base: texture_2d<f32>;
@group(2) @binding(2) var tex_mr: texture_2d<f32>;
@group(2) @binding(3) var tex_normal: texture_2d<f32>;
@group(2) @binding(4) var tex_ao: texture_2d<f32>;
@group(2) @binding(5) var tex_emissive: texture_2d<f32>;
@group(2) @binding(6) var mat_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let wp = obj.model * vec4<f32>(in.position, 1.0);
    out.clip_pos = frame.view_proj * wp;
    out.world_pos = wp.xyz;
    let nmat = mat3x3<f32>(
        obj.normal_mat[0].xyz,
        obj.normal_mat[1].xyz,
        obj.normal_mat[2].xyz,
    );
    out.world_normal = normalize(nmat * in.normal);
    let wt = normalize((obj.model * vec4<f32>(in.tangent.xyz, 0.0)).xyz);
    out.world_tangent = vec4<f32>(wt, in.tangent.w);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

fn rotate_y(v: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec3<f32>(v.x * c + v.z * s, v.y, -v.x * s + v.z * c);
}

fn sample_studio_ibl(dir_in: vec3<f32>, roughness: f32) -> vec3<f32> {
    let dir = rotate_y(normalize(dir_in), frame.render_params.z);

    if (frame.misc_params.z > 0.5) {
        let u = atan2(dir.z, dir.x) / (2.0 * PI) + 0.5;
        let v = asin(clamp(dir.y, -1.0, 1.0)) / PI + 0.5;
        let uv = vec2<f32>(u, 1.0 - v);
        let c = textureSampleLevel(env_tex, env_sampler, uv, roughness * 4.0).rgb;
        return c;
    }

    let preset = u32(frame.render_params.y + 0.5);
    let y = dir.y * 0.5 + 0.5;

    // Softbox specular lobes softened by roughness
    let sharpness = mix(28.0, 2.2, roughness * roughness);
    let key_dir = normalize(vec3<f32>(0.65, 0.72, 0.55));
    let fill_dir = normalize(vec3<f32>(-0.78, 0.45, 0.35));
    let rim_dir = normalize(vec3<f32>(-0.20, 0.65, -0.82));

    let l_key = pow(max(dot(dir, key_dir), 0.0), sharpness);
    let l_fill = pow(max(dot(dir, fill_dir), 0.0), sharpness * 0.7);
    let l_rim = pow(max(dot(dir, rim_dir), 0.0), sharpness * 0.9);

    if (preset == 1u) {
        // Neutral CAD
        let hemi = mix(vec3<f32>(0.42, 0.44, 0.47), vec3<f32>(0.88, 0.90, 0.93), smoothstep(0.0, 1.0, y));
        return hemi + vec3<f32>(1.15) * l_key + vec3<f32>(0.55) * l_fill + vec3<f32>(0.45) * l_rim;
    } else if (preset == 2u) {
        // Warm Daylight
        let hemi = mix(vec3<f32>(0.34, 0.31, 0.28), vec3<f32>(0.76, 0.87, 1.02), smoothstep(0.0, 1.0, y));
        return hemi + vec3<f32>(1.55, 1.38, 1.15) * l_key + vec3<f32>(0.45, 0.58, 0.78) * l_fill + vec3<f32>(0.65, 0.58, 0.50) * l_rim;
    } else if (preset == 3u) {
        // Dark Dramatic
        let hemi = mix(vec3<f32>(0.07, 0.08, 0.11), vec3<f32>(0.22, 0.27, 0.36), smoothstep(0.0, 1.0, y));
        return hemi + vec3<f32>(1.90, 1.85, 1.80) * l_key + vec3<f32>(0.32, 0.52, 0.88) * l_fill + vec3<f32>(1.25, 1.35, 1.55) * l_rim;
    } else {
        // Studio Softbox (default — clean high-precision industrial studio)
        let hemi = mix(vec3<f32>(0.44, 0.47, 0.52), vec3<f32>(0.92, 0.95, 0.99), smoothstep(0.0, 1.0, y));
        return hemi + vec3<f32>(1.45, 1.44, 1.42) * l_key + vec3<f32>(0.58, 0.66, 0.78) * l_fill + vec3<f32>(0.78, 0.84, 0.94) * l_rim;
    }
}

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn geometry_schlick_ggx(n_dot_v: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-6);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(n_dot_v, roughness) * geometry_schlick_ggx(n_dot_l, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn sample_shadow(world_pos: vec3<f32>, n_dot_l: f32) -> f32 {
    if (frame.light_dir.w < 0.5) {
        return 1.0;
    }
    let lp = frame.light_view_proj * vec4<f32>(world_pos, 1.0);
    let proj = lp.xyz / max(lp.w, 1e-6);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let bias = max(frame.grid_params.y * (1.0 - n_dot_l), frame.grid_params.y * 0.35);
    let texel = 1.0 / 1024.0;
    let d = texel * 1.15;
    let s0 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>(-d, -d), proj.z - bias);
    let s1 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>( d, -d), proj.z - bias);
    let s2 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>(-d,  d), proj.z - bias);
    let s3 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>( d,  d), proj.z - bias);
    return (s0 + s1 + s2 + s3) * 0.25;
}

fn tonemap_pbr_neutral(color_in: vec3<f32>) -> vec3<f32> {
    var color = max(color_in, vec3<f32>(0.0));
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;
    let x = min(color.r, min(color.g, color.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    color = color - vec3<f32>(offset);
    let peak = max(color.r, max(color.g, color.b));
    if (peak < start_compression) {
        return color;
    }
    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    color = color * (new_peak / peak);
    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color, vec3<f32>(new_peak), g);
}

fn tonemap_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let clamped = max(c, vec3<f32>(0.0));
    let low = clamped * 12.92;
    let high = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    return select(high, low, clamped <= vec3<f32>(0.0031308));
}

fn apply_tonemap(color: vec3<f32>) -> vec3<f32> {
    let exposed = color * frame.camera_pos.w;
    let mapped = select(tonemap_pbr_neutral(exposed), tonemap_aces(exposed), frame.render_params.w > 0.5);
    return linear_to_srgb(mapped);
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let base_sample = textureSample(tex_base, mat_sampler, in.uv);
    let mr_sample = textureSample(tex_mr, mat_sampler, in.uv);
    let normal_sample = textureSample(tex_normal, mat_sampler, in.uv).rgb;
    let ao_sample = textureSample(tex_ao, mat_sampler, in.uv).r;
    let emissive_sample = textureSample(tex_emissive, mat_sampler, in.uv).rgb;

    let base_rgba = base_sample * mat.base_color * in.color;
    if (mat.emissive.w >= 0.0 && base_rgba.a < mat.emissive.w) {
        discard;
    }

    let albedo = base_rgba.rgb;
    let metallic = clamp(mat.pbr_params.x * mr_sample.b, 0.0, 1.0);
    let roughness = clamp(mat.pbr_params.y * mr_sample.g, 0.045, 1.0);
    let ao = mix(1.0, ao_sample, mat.pbr_params.w);
    let emissive = mat.emissive.rgb * emissive_sample;

    var N = normalize(in.world_normal);
    if (!is_front) {
        N = -N;
    }

    if (mat.mat_flags.x > 0.5) {
        let T = normalize(in.world_tangent.xyz - N * dot(N, in.world_tangent.xyz));
        let B = cross(N, T) * in.world_tangent.w;
        var map_n = normal_sample * 2.0 - vec3<f32>(1.0);
        map_n = vec3<f32>(map_n.x * mat.pbr_params.z, map_n.y * mat.pbr_params.z, map_n.z);
        N = normalize(T * map_n.x + B * map_n.y + N * map_n.z);
    }

    let V = normalize(frame.camera_pos.xyz - in.world_pos);
    let n_dot_v = max(dot(N, V), 0.001);
    let mode = u32(frame.render_params.x + 0.5);

    var final_rgb = vec3<f32>(0.0);

    if (mode == 3u || mat.mat_flags.y > 0.5) {
        // Unlit
        final_rgb = linear_to_srgb(albedo);
    } else if (mode == 4u) {
        // World Normals
        final_rgb = N * 0.5 + vec3<f32>(0.5);
    } else if (mode == 5u) {
        // Metallic
        final_rgb = vec3<f32>(metallic);
    } else if (mode == 6u) {
        // Roughness
        final_rgb = vec3<f32>(roughness);
    } else if (mode == 7u) {
        // Ambient Occlusion
        final_rgb = vec3<f32>(ao);
    } else if (mode == 1u) {
        // Clay Matcap (sculpted studio porcelain/clay)
        let L = normalize(frame.light_dir.xyz);
        let H = normalize(V + L);
        let ndl = max(dot(N, L), 0.0);
        let shadow = sample_shadow(in.world_pos, ndl);
        let rim = pow(1.0 - n_dot_v, 2.4);
        let spec = pow(max(dot(N, H), 0.0), 42.0) * 0.28;
        let clay = vec3<f32>(0.72, 0.75, 0.79);
        let hemi = mix(vec3<f32>(0.24, 0.27, 0.32), vec3<f32>(0.90, 0.92, 0.95), N.y * 0.5 + 0.5);
        final_rgb = apply_tonemap(clay * (hemi * 0.45 + vec3<f32>(ndl * 1.15 * mix(0.25, 1.0, shadow))) * ao + vec3<f32>(spec * shadow + rim * 0.12));
    } else if (mode == 2u) {
        // Technical Wireframe Shaded Base (matches clean CAD inspection mockup!)
        let L = normalize(frame.light_dir.xyz);
        let ndl = max(dot(N, L), 0.0);
        let hemi = mix(vec3<f32>(0.42, 0.48, 0.56), vec3<f32>(0.92, 0.95, 0.99), N.y * 0.5 + 0.5);
        let rim = pow(1.0 - n_dot_v, 2.8) * 0.14;
        let dark_mode = frame.misc_params.x > 0.5;
        let base_tint = select(vec3<f32>(0.72, 0.78, 0.85), vec3<f32>(0.15, 0.20, 0.27), dark_mode);
        let lit = base_tint * (hemi * 0.65 + vec3<f32>(ndl * 0.55)) + vec3<f32>(rim);
        final_rgb = apply_tonemap(lit);
    } else {
        // Mode 0: Physically Accurate Cook-Torrance GGX PBR + Studio IBL + Soft Shadows
        let L = normalize(frame.light_dir.xyz);
        let H = normalize(V + L);
        let n_dot_l = max(dot(N, L), 0.0);
        let n_dot_h = max(dot(N, H), 0.0);
        let v_dot_h = max(dot(V, H), 0.0);

        let f0 = mix(vec3<f32>(0.04), albedo, metallic);
        let NDF = distribution_ggx(n_dot_h, roughness);
        let G = geometry_smith(n_dot_v, n_dot_l, roughness);
        let F = fresnel_schlick(v_dot_h, f0);

        let spec = (NDF * G * F) / max(4.0 * n_dot_v * n_dot_l, 0.001);
        let k_d = (vec3<f32>(1.0) - F) * (1.0 - metallic);

        let shadow = sample_shadow(in.world_pos, n_dot_l);
        let light_radiance = vec3<f32>(2.45, 2.40, 2.34);
        let direct = (k_d * albedo / PI + spec) * light_radiance * n_dot_l * mix(0.22, 1.0, shadow);

        // IBL diffuse + specular
        let R = reflect(-V, N);
        let f_ibl = fresnel_schlick_roughness(n_dot_v, f0, roughness);
        let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
        let irradiance = sample_studio_ibl(N, 0.92);
        let prefiltered = sample_studio_ibl(R, roughness);
        let diffuse_ibl = irradiance * albedo * kd_ibl * 0.52;
        let spec_ibl = prefiltered * (f_ibl * (1.0 - roughness * 0.42)) * 0.68;

        let hdr_color = direct + (diffuse_ibl + spec_ibl) * ao + emissive;
        final_rgb = apply_tonemap(hdr_color);
    }

    // Crisp Royal-Blue Selection Tint & Fresnel Rim Outline (matches CAD mockup)
    if (obj.flags.x > 0.5 && frame.misc_params.y > 0.5) {
        let sel_blue = vec3<f32>(0.145, 0.388, 0.922); // #2563EB
        let rim = pow(1.0 - n_dot_v, 1.8);
        final_rgb = mix(final_rgb, sel_blue, 0.34);
        final_rgb = mix(final_rgb, vec3<f32>(0.28, 0.56, 1.0), rim * 0.72);
    }

    let out_alpha = select(1.0, base_rgba.a, mat.mat_flags.z > 1.5);
    return vec4<f32>(final_rgb, out_alpha);
}
