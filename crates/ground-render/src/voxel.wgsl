struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos_fog: vec4<f32>,
    sky_fog_sun: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_camera: CameraUniform;

@group(0) @binding(1)
var t_blocks: texture_2d<f32>;

@group(0) @binding(2)
var s_blocks: sampler;

@group(0) @binding(3)
var<storage, read> u_section_origins: array<vec4<f32>>;

struct VertexInput {
    @location(0) packed: vec4<u32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) tile_meta: u32,
    @location(3) fog_factor: f32,
};

@vertex
fn vs_main(
    in: VertexInput,
    @builtin(instance_index) section_slot: u32,
) -> VertexOutput {
    let w0 = in.packed.x;
    let w1 = in.packed.y;
    let w2 = in.packed.z;
    let w3 = in.packed.w;

    let lx = f32(w0 & 0xFFFFu) / 1024.0 - 4.0;
    let ly = f32((w0 >> 16u) & 0xFFFFu) / 1024.0 - 4.0;
    let lz = f32(w1 & 0xFFFFu) / 1024.0 - 4.0;

    let tile_id = (w1 >> 16u) & 0x07FFu;
    let greedy_wrap = (w1 >> 27u) & 0x01u;
    let ao_raw = f32((w1 >> 28u) & 0x03u);
    let shade_code = (w1 >> 30u) & 0x03u;

    let u_tex = f32(w2 & 0x03FFu) * 0.5;
    let v_tex = f32((w2 >> 10u) & 0x03FFu) * 0.5;
    let sky_light = f32((w2 >> 20u) & 0x3Fu) / 60.0;
    let blk_light = f32((w2 >> 26u) & 0x3Fu) / 60.0;

    let r = f32(w3 & 0xFFu) / 255.0;
    let g = f32((w3 >> 8u) & 0xFFu) / 255.0;
    let b = f32((w3 >> 16u) & 0xFFu) / 255.0;
    let a = f32((w3 >> 24u) & 0xFFu) / 255.0;

    var shade = 1.0;
    if (shade_code == 1u) {
        shade = 0.80;
    } else if (shade_code == 2u) {
        shade = 0.62;
    } else if (shade_code == 3u) {
        shade = 0.50;
    }

    let ao = 0.52 + 0.16 * ao_raw;
    let sun_mult = clamp(u_camera.sky_fog_sun.w, 0.18, 1.0);
    let voxel_light = clamp(max(sky_light * sun_mult, blk_light * 0.96), 0.10, 1.0);

    let origin = u_section_origins[section_slot].xyz;
    let world_pos = origin + vec3<f32>(lx, ly, lz);
    let dist = distance(world_pos, u_camera.camera_pos_fog.xyz);
    let fog_end = max(u_camera.camera_pos_fog.w, 64.0);

    var out: VertexOutput;
    out.clip_pos = u_camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.color = vec4<f32>(vec3<f32>(r, g, b) * shade * ao * voxel_light, a);
    out.uv = vec2<f32>(u_tex, v_tex);
    out.tile_meta = tile_id | (greedy_wrap << 15u);
    out.fog_factor = smoothstep(fog_end * 0.62, fog_end, dist);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tile_id = in.tile_meta & 0x7FFFu;
    let greedy_wrap = (in.tile_meta >> 15u) & 1u;

    let tile_ox = i32((tile_id & 15u) * 16u);
    let tile_oy = i32((tile_id >> 4u) * 16u);

    let ux_i = i32(floor(in.uv.x));
    let uy_i = i32(floor(in.uv.y));
    let tx = select(clamp(ux_i, 0, 15), ux_i & 15, greedy_wrap != 0u);
    let ty = select(clamp(uy_i, 0, 15), uy_i & 15, greedy_wrap != 0u);

    let texel = textureLoad(t_blocks, vec2<i32>(tile_ox + tx, tile_oy + ty), 0);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.05) {
        discard;
    }
    let sky_fog = u_camera.sky_fog_sun.rgb;
    let lit = texel.rgb * in.color.rgb;
    let final_rgb = mix(lit, sky_fog, in.fog_factor);
    return vec4<f32>(final_rgb, out_alpha);
}
