struct CameraUniform {
    view_proj: mat4x4<f32>,
};

struct GlintUniform {
    time: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0)
var<uniform> u_camera: CameraUniform;

@group(1) @binding(0)
var<uniform> u_glint: GlintUniform;

struct GlintVertexInput {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct GlintVertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) base_color: vec4<f32>,
};

@vertex
fn vs_glint(in: GlintVertexInput) -> GlintVertexOutput {
    var out: GlintVertexOutput;
    out.clip_pos = u_camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.base_color = in.color;
    return out;
}

@fragment
fn fs_glint(in: GlintVertexOutput) -> @location(0) vec4<f32> {
    // Dual scrolling diagonal violet-magenta interference bands (clean-room procedural glint)
    let p = in.world_pos;
    let wave1 = sin((p.x * 16.0 + p.y * 22.0 + p.z * 16.0) - u_glint.time * 4.2);
    let wave2 = sin((p.x * 28.0 - p.y * 14.0 + p.z * 24.0) + u_glint.time * 2.9);
    let shimmer = clamp(0.32 + 0.34 * wave1 + 0.24 * wave2, 0.12, 0.92);
    let glint_rgb = vec3<f32>(0.68, 0.28, 1.0) * (0.55 + 0.45 * shimmer);
    return vec4<f32>(glint_rgb, 0.48 * shimmer * in.base_color.a);
}
