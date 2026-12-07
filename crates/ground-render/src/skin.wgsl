struct CameraUniform {
    view_proj: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> u_camera: CameraUniform;

@group(1) @binding(0)
var u_skin_tex: texture_2d<f32>;

@group(1) @binding(1)
var u_skin_sampler: sampler;

struct SkinVertexInput {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) shade: f32,
};

struct SkinVertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) shade: f32,
};

@vertex
fn vs_skin(in: SkinVertexInput) -> SkinVertexOutput {
    var out: SkinVertexOutput;
    out.clip_pos = u_camera.view_proj * vec4<f32>(in.pos, 1.0);
    out.uv = in.uv;
    out.shade = in.shade;
    return out;
}

@fragment
fn fs_skin(in: SkinVertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(u_skin_tex, u_skin_sampler, in.uv);
    if tex.a < 0.1 {
        discard;
    }
    return vec4<f32>(tex.rgb * in.shade, tex.a);
}
