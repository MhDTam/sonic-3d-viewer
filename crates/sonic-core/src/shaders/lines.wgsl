struct FrameUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    render_params: vec4<f32>,
    misc_params: vec4<f32>,
    grid_params: vec4<f32>,
};

struct LineUniform {
    model: mat4x4<f32>,
    color: vec4<f32>,
    // x = depth_bias_ndc
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(1) @binding(0) var<uniform> line_u: LineUniform;

struct LineVertex {
    @location(0) position: vec3<f32>,
};

@vertex
fn vs_line(in: LineVertex) -> @builtin(position) vec4<f32> {
    var world = (line_u.model * vec4<f32>(in.position, 1.0)).xyz;
    if (line_u.params.x > 0.0) {
        let to_cam = normalize(frame.camera_pos.xyz - world);
        world = world + to_cam * (frame.grid_params.z * line_u.params.x);
    }
    return frame.view_proj * vec4<f32>(world, 1.0);
}

@fragment
fn fs_line() -> @location(0) vec4<f32> {
    return line_u.color;
}
