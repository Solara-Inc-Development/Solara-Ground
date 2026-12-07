//! Textured `64x64` classic/slim (`3px` vs `4px` arm) player model + outer layer + `64x32` cape mesh builder.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use ground_world::skins::SkinModel;

const PX_BLOCK: f32 = 1.0 / 16.0;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct SkinVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub shade: f32,
}

pub fn skin_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<SkinVertex>() as wgpu::BufferAddress,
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
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 20,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32,
            },
        ],
    }
}

#[derive(Debug, Default)]
pub struct SkinMeshBuffers {
    pub verts: Vec<SkinVertex>,
    pub indices: Vec<u32>,
}

/// Pushes an oriented Minecraft UV-unwrapped box `(w x h x d)` in pixel units onto `mesh`.
#[allow(clippy::too_many_arguments)]
fn push_mc_uv_box(
    mesh: &mut SkinMeshBuffers,
    origin: Vec3,
    yaw_rad: f32,
    center_min_px: Vec3,
    size_px: [f32; 3],
    inflate_px: f32,
    uv_origin: [f32; 2],
    uv_dims: [f32; 3],
    tex_size: [f32; 2],
) {
    let (sy, cy) = yaw_rad.sin_cos();
    let rot = |p_px: Vec3| -> [f32; 3] {
        let m = p_px * PX_BLOCK;
        let rx = m.x * cy - m.z * sy;
        let rz = m.x * sy + m.z * cy;
        [origin.x + rx, origin.y + m.y, origin.z + rz]
    };

    let x0 = center_min_px.x - inflate_px;
    let y0 = center_min_px.y - inflate_px;
    let z0 = center_min_px.z - inflate_px;
    let x1 = center_min_px.x + size_px[0] + inflate_px;
    let y1 = center_min_px.y + size_px[1] + inflate_px;
    let z1 = center_min_px.z + size_px[2] + inflate_px;

    let [u, v] = uv_origin;
    let [uw, uh, ud] = uv_dims;
    let [tw, th] = tex_size;

    let rect = |rx0: f32, ry0: f32, rw: f32, rh: f32| -> [[f32; 2]; 4] {
        let u0 = rx0 / tw;
        let v0 = ry0 / th;
        let u1 = (rx0 + rw) / tw;
        let v1 = (ry0 + rh) / th;
        [[u0, v0], [u0, v1], [u1, v1], [u1, v0]]
    };

    // Faces in local MC coordinates (front of character faces +Z in Solara-Ground's rotated frame)
    let faces: [([Vec3; 4], [[f32; 2]; 4], f32); 6] = [
        // Top (+Y)
        (
            [
                Vec3::new(x0, y1, z0),
                Vec3::new(x0, y1, z1),
                Vec3::new(x1, y1, z1),
                Vec3::new(x1, y1, z0),
            ],
            rect(u + ud, v, uw, ud),
            1.0,
        ),
        // Bottom (-Y)
        (
            [
                Vec3::new(x0, y0, z1),
                Vec3::new(x0, y0, z0),
                Vec3::new(x1, y0, z0),
                Vec3::new(x1, y0, z1),
            ],
            rect(u + ud + uw, v, uw, ud),
            0.55,
        ),
        // Front (+Z)
        (
            [
                Vec3::new(x0, y1, z1),
                Vec3::new(x0, y0, z1),
                Vec3::new(x1, y0, z1),
                Vec3::new(x1, y1, z1),
            ],
            rect(u + ud, v + ud, uw, uh),
            0.90,
        ),
        // Back (-Z)
        (
            [
                Vec3::new(x1, y1, z0),
                Vec3::new(x1, y0, z0),
                Vec3::new(x0, y0, z0),
                Vec3::new(x0, y1, z0),
            ],
            rect(u + ud + uw + ud, v + ud, uw, uh),
            0.78,
        ),
        // Left (+X)
        (
            [
                Vec3::new(x1, y1, z1),
                Vec3::new(x1, y0, z1),
                Vec3::new(x1, y0, z0),
                Vec3::new(x1, y1, z0),
            ],
            rect(u + ud + uw, v + ud, ud, uh),
            0.84,
        ),
        // Right (-X)
        (
            [
                Vec3::new(x0, y1, z0),
                Vec3::new(x0, y0, z0),
                Vec3::new(x0, y0, z1),
                Vec3::new(x0, y1, z1),
            ],
            rect(u, v + ud, ud, uh),
            0.84,
        ),
    ];

    for (corners, uvs, shade) in faces {
        let base = mesh.verts.len() as u32;
        for i in 0..4 {
            mesh.verts.push(SkinVertex {
                pos: rot(corners[i]),
                uv: uvs[i],
                shade,
            });
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Builds a full `64x64` UV-mapped classic (`4px` arms) or slim (`3px` arms) player model with second-layer overlays.
pub fn build_textured_player_mesh(
    feet_pos: Vec3,
    yaw_deg: f32,
    sneaking: bool,
    model: SkinModel,
) -> SkinMeshBuffers {
    let mut mesh = SkinMeshBuffers {
        verts: Vec::with_capacity(300),
        indices: Vec::with_capacity(450),
    };
    let yaw_rad = yaw_deg.to_radians();
    let crouch = if sneaking { 2.0 } else { 0.0 };
    let arm_w = model.arm_width_px();
    let tex = [64.0, 64.0];

    // Right Leg & Left Leg (height 12px from y = 0..12)
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, 0.0, -2.0),
        [4.0, 12.0, 4.0],
        0.0,
        [0.0, 16.0],
        [4.0, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(0.0, 0.0, -2.0),
        [4.0, 12.0, 4.0],
        0.0,
        [16.0, 48.0],
        [4.0, 12.0, 4.0],
        tex,
    );
    // Leg overlays (Right Pants 0,32 / Left Pants 0,48)
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, 0.0, -2.0),
        [4.0, 12.0, 4.0],
        0.25,
        [0.0, 32.0],
        [4.0, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(0.0, 0.0, -2.0),
        [4.0, 12.0, 4.0],
        0.25,
        [0.0, 48.0],
        [4.0, 12.0, 4.0],
        tex,
    );

    // Torso & Jacket (8x12x4 at y = 12..24)
    let torso_y = 12.0 - crouch;
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, torso_y, -2.0),
        [8.0, 12.0, 4.0],
        0.0,
        [16.0, 16.0],
        [8.0, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, torso_y, -2.0),
        [8.0, 12.0, 4.0],
        0.25,
        [16.0, 32.0],
        [8.0, 12.0, 4.0],
        tex,
    );

    // Right Arm (-4 - arm_w .. -4) & Left Arm (4 .. 4 + arm_w) + Sleeves
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0 - arm_w, torso_y, -2.0),
        [arm_w, 12.0, 4.0],
        0.0,
        [40.0, 16.0],
        [arm_w, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(4.0, torso_y, -2.0),
        [arm_w, 12.0, 4.0],
        0.0,
        [32.0, 48.0],
        [arm_w, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0 - arm_w, torso_y, -2.0),
        [arm_w, 12.0, 4.0],
        0.25,
        [40.0, 32.0],
        [arm_w, 12.0, 4.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(4.0, torso_y, -2.0),
        [arm_w, 12.0, 4.0],
        0.25,
        [48.0, 48.0],
        [arm_w, 12.0, 4.0],
        tex,
    );

    // Head (8x8x8 at y = 24..32) + Hat overlay (+0.5px)
    let head_y = 24.0 - crouch * 1.4;
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, head_y, -4.0),
        [8.0, 8.0, 8.0],
        0.0,
        [0.0, 0.0],
        [8.0, 8.0, 8.0],
        tex,
    );
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_rad,
        Vec3::new(-4.0, head_y, -4.0),
        [8.0, 8.0, 8.0],
        0.5,
        [32.0, 0.0],
        [8.0, 8.0, 8.0],
        tex,
    );

    mesh
}

/// Builds a `64x32` UV-mapped back cape (`10x16x1px`) hanging behind the player's torso.
pub fn build_player_cape_mesh(feet_pos: Vec3, yaw_deg: f32, sneaking: bool) -> SkinMeshBuffers {
    let mut mesh = SkinMeshBuffers {
        verts: Vec::with_capacity(24),
        indices: Vec::with_capacity(36),
    };
    let crouch = if sneaking { 2.0 } else { 0.0 };
    push_mc_uv_box(
        &mut mesh,
        feet_pos,
        yaw_deg.to_radians(),
        Vec3::new(-5.0, 8.0 - crouch, -3.6),
        [10.0, 16.0, 1.0],
        0.0,
        [0.0, 0.0],
        [10.0, 16.0, 1.0],
        [64.0, 32.0],
    );
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_slim_and_cape_meshes_have_valid_uvs_and_proportions() {
        let classic = build_textured_player_mesh(Vec3::ZERO, 0.0, false, SkinModel::Classic);
        let slim = build_textured_player_mesh(Vec3::ZERO, 0.0, false, SkinModel::Slim);
        let cape = build_player_cape_mesh(Vec3::ZERO, 0.0, false);

        // 12 cuboids (6 base + 6 overlay) * 24 verts = 288 verts
        assert_eq!(classic.verts.len(), 288);
        assert_eq!(classic.indices.len(), 432);
        assert_eq!(slim.verts.len(), 288);
        assert_eq!(cape.verts.len(), 24);
        assert_eq!(cape.indices.len(), 36);

        let max_x_classic = classic
            .verts
            .iter()
            .map(|v| v.pos[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let max_x_slim = slim
            .verts
            .iter()
            .map(|v| v.pos[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_x_classic > max_x_slim);

        for v in classic.verts.iter().chain(&cape.verts) {
            assert!((0.0..=1.0).contains(&v.uv[0]));
            assert!((0.0..=1.0).contains(&v.uv[1]));
        }
    }
}
