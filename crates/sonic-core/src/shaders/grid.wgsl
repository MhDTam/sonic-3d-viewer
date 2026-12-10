struct FrameUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    render_params: vec4<f32>,
    misc_params: vec4<f32>,      // x=theme(0 light, 1 dark), y=sel_outline, z=has_hdr, w=grid_y
    grid_params: vec4<f32>,      // x=grid_spacing, y=shadow_bias, z=scene_radius, w=show_grid_and_transparent
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;

struct BgOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_bg(@builtin(vertex_index) vid: u32) -> BgOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: BgOut;
    let p = pts[vid];
    out.pos = vec4<f32>(p, 0.9999, 1.0);
    out.uv = p * 0.5 + vec2<f32>(0.5);
    return out;
}

@fragment
fn fs_bg(in: BgOut) -> @location(0) vec4<f32> {
    let dark = frame.misc_params.x > 0.5;
    let d = length((in.uv - vec2<f32>(0.5, 0.48)) * vec2<f32>(1.25, 1.0));
    if (dark) {
        let center = vec3<f32>(0.115, 0.132, 0.168);
        let edge = vec3<f32>(0.062, 0.072, 0.095);
        return vec4<f32>(mix(center, edge, smoothstep(0.0, 0.95, d)), 1.0);
    } else {
        // Comfortable Semi-Light studio slate (zero harsh white glare!)
        let center = vec3<f32>(0.845, 0.868, 0.902);
        let edge = vec3<f32>(0.745, 0.778, 0.828);
        return vec4<f32>(mix(center, edge, smoothstep(0.0, 1.0, d)), 1.0);
    }
}

struct GridOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) near_pt: vec3<f32>,
    @location(1) far_pt: vec3<f32>,
};

fn unproject(ndc: vec3<f32>) -> vec3<f32> {
    let p = frame.inv_view_proj * vec4<f32>(ndc, 1.0);
    return p.xyz / p.w;
}

@vertex
fn vs_grid(@builtin(vertex_index) vid: u32) -> GridOut {
    var pts = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let p = pts[vid];
    var out: GridOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.near_pt = unproject(vec3<f32>(p, 0.0));
    out.far_pt = unproject(vec3<f32>(p, 1.0));
    return out;
}

struct GridFragOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

fn sample_ground_shadow(world_pos: vec3<f32>) -> f32 {
    if (frame.light_dir.w < 0.5) {
        return 1.0;
    }
    let lp = frame.light_view_proj * vec4<f32>(world_pos, 1.0);
    let proj = lp.xyz / max(lp.w, 1e-6);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, 0.5 - proj.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 1024.0;
    let d = texel * 1.65;
    let b = proj.z - frame.grid_params.y * 0.5;
    let s0 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>(-d, -d), b);
    let s1 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>( d, -d), b);
    let s2 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>(-d,  d), b);
    let s3 = textureSampleCompare(shadow_map, shadow_sampler, uv + vec2<f32>( d,  d), b);
    return (s0 + s1 + s2 + s3) * 0.25;
}

@fragment
fn fs_grid(in: GridOut) -> GridFragOut {
    let grid_y = frame.misc_params.w;
    let denom = in.far_pt.y - in.near_pt.y;
    if (abs(denom) < 1e-6) {
        discard;
    }
    let t = (grid_y - in.near_pt.y) / denom;
    if (t <= 0.0 || t > 1.0) {
        discard;
    }

    let world = in.near_pt + t * (in.far_pt - in.near_pt);
    let clip = frame.view_proj * vec4<f32>(world, 1.0);
    let depth = clip.z / clip.w;
    if (depth < 0.0 || depth > 1.0) {
        discard;
    }

    let spacing = max(frame.grid_params.x, 0.001);
    let coord_minor = world.xz / spacing;
    let coord_major = world.xz / (spacing * 5.0);

    let deriv_minor = fwidth(coord_minor);
    let grid_minor = abs(fract(coord_minor - 0.5) - 0.5) / max(deriv_minor, vec2<f32>(1e-5));
    let line_minor = 1.0 - min(min(grid_minor.x, grid_minor.y), 1.0);

    let deriv_major = fwidth(coord_major);
    let grid_major = abs(fract(coord_major - 0.5) - 0.5) / max(deriv_major, vec2<f32>(1e-5));
    let line_major = 1.0 - min(min(grid_major.x, grid_major.y), 1.0);

    let deriv_world = max(fwidth(world.xz), vec2<f32>(1e-5));
    let axis_x = 1.0 - min(abs(world.z) / (deriv_world.y * 1.45), 1.0);
    let axis_z = 1.0 - min(abs(world.x) / (deriv_world.x * 1.45), 1.0);

    let dist_from_center = length(world.xz);
    let max_fade = max(frame.grid_params.z * 7.5, spacing * 28.0);
    let radial_fade = 1.0 - smoothstep(max_fade * 0.25, max_fade, dist_from_center);

    let view_dir = normalize(frame.camera_pos.xyz - world);
    let grazing_fade = smoothstep(0.02, 0.22, abs(view_dir.y));
    let fade = radial_fade * grazing_fade;

    let dark = frame.misc_params.x > 0.5;
    let show_grid = frame.grid_params.w > 0.5;

    var color = vec3<f32>(0.0);
    var alpha = 0.0;

    if (show_grid) {
        let minor_col = select(vec3<f32>(0.56, 0.61, 0.69), vec3<f32>(0.24, 0.28, 0.36), dark);
        let major_col = select(vec3<f32>(0.42, 0.48, 0.57), vec3<f32>(0.34, 0.40, 0.50), dark);
        let x_col = vec3<f32>(0.88, 0.28, 0.30);
        let z_col = vec3<f32>(0.20, 0.48, 0.92);

        let minor_a = line_minor * select(0.45, 0.30, dark);
        let major_a = line_major * select(0.70, 0.52, dark);
        let grid_a = max(minor_a, major_a);
        var grid_c = mix(minor_col, major_col, clamp(line_major, 0.0, 1.0));

        if (axis_x > 0.01) {
            grid_c = mix(grid_c, x_col, axis_x);
        }
        if (axis_z > 0.01) {
            grid_c = mix(grid_c, z_col, axis_z);
        }
        let final_line_a = max(grid_a, max(axis_x, axis_z) * 0.85) * fade;
        color = grid_c;
        alpha = final_line_a;
    }

    // Soft studio contact shadow on the ground plane
    let shadow = sample_ground_shadow(world);
    let shadow_strength = (1.0 - shadow) * select(0.18, 0.34, dark) * radial_fade;
    if (shadow_strength > 0.002) {
        let shadow_col = select(vec3<f32>(0.10, 0.14, 0.22), vec3<f32>(0.0, 0.0, 0.02), dark);
        let out_a = clamp(alpha + shadow_strength * (1.0 - alpha), 0.0, 1.0);
        color = (color * alpha + shadow_col * shadow_strength * (1.0 - alpha)) / max(out_a, 1e-5);
        alpha = out_a;
    }

    if (alpha < 0.004) {
        discard;
    }

    var out: GridFragOut;
    out.color = vec4<f32>(color, alpha);
    out.depth = depth;
    return out;
}
