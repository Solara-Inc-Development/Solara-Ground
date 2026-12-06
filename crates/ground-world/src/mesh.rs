//! Dual-path section mesher for Solara-Ground:
//! 1. **Fast 2D Greedy Mesher** for opaque/translucent full cubes (`FullCube`), preserving single-quad
//!    merging across flat lit surfaces.
//! 2. **Non-Cube Element Mesher** for runtime `blockstates`/`models` JSON geometry and procedural
//!    non-cube shapes (`CustomModel`: stairs, slabs, fences, walls, panes, doors, trapdoors,
//!    torches, lanterns, chests, beds, ladders, flora).
//! 3. **Per-Vertex Smooth Lighting + Ambient Occlusion (AO)** with anisotropy-corrected quad
//!    triangulation and `BiomeColormaps` grass/foliage/water tinting.

use crate::block_models::{
    BlockModelRegistry, StateVisual, default_block_model_registry, shade_code_from_normal,
};
use crate::{ChunkSection, SECTION_SIDE, generated_blocks};
use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;

/// Cache-line-friendly 16-byte (`4 x u32`) voxel vertex (`1` quad = `64` bytes = `1` CPU/GPU cache line).
///
/// Bit layout:
/// - `word0`: `x_fp10 (16b) | (y_fp10 << 16)` where `fp10 = round((pos + 4.0) * 1024.0)` (`1/1024` block precision!)
/// - `word1`: `z_fp10 (16b) | (tile_id_11b << 16) | (greedy_wrap_1b << 27) | (ao_2b << 28) | (shade_2b << 30)`
/// - `word2`: `u_half_10b | (v_half_10b << 10) | (sky_sum_6b << 20) | (blk_sum_6b << 26)`
/// - `word3`: `RGBA8` biome / procedural tint (`r | (g << 8) | (b << 16) | (a << 24)`)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
pub struct PackedVoxelVertex {
    pub word0: u32,
    pub word1: u32,
    pub word2: u32,
    pub word3: u32,
}

const _: () = assert!(std::mem::size_of::<PackedVoxelVertex>() == 16);

impl PackedVoxelVertex {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_smooth(
        pos: [f32; 3],
        uv_texels: [f32; 2],
        tile_id: u16,
        greedy_wrap: bool,
        ao: u8,
        shade_code: u8,
        sky_sum: u8,
        blk_sum: u8,
        rgba: [u8; 4],
    ) -> Self {
        let q = |v: f32| -> u32 { ((v + 4.0) * 1024.0).round().clamp(0.0, 65535.0) as u32 };
        let q_uv = |t: f32| -> u32 { (t * 2.0).round().clamp(0.0, 1023.0) as u32 };

        let xq = q(pos[0]);
        let yq = q(pos[1]);
        let zq = q(pos[2]);
        let uq = q_uv(uv_texels[0]);
        let vq = q_uv(uv_texels[1]);

        let w0 = (xq & 0xFFFF) | ((yq & 0xFFFF) << 16);
        let w1 = (zq & 0xFFFF)
            | ((u32::from(tile_id) & 0x07FF) << 16)
            | (u32::from(greedy_wrap) << 27)
            | ((u32::from(ao) & 0x03) << 28)
            | ((u32::from(shade_code) & 0x03) << 30);
        let w2 = (uq & 0x03FF)
            | ((vq & 0x03FF) << 10)
            | ((u32::from(sky_sum.min(60)) & 0x3F) << 20)
            | ((u32::from(blk_sum.min(60)) & 0x3F) << 26);
        let w3 = u32::from(rgba[0])
            | (u32::from(rgba[1]) << 8)
            | (u32::from(rgba[2]) << 16)
            | (u32::from(rgba[3]) << 24);

        Self {
            word0: w0,
            word1: w1,
            word2: w2,
            word3: w3,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceDir {
    NegX = 0,
    PosX = 1,
    NegY = 2,
    PosY = 3,
    NegZ = 4,
    PosZ = 5,
}

impl FaceDir {
    pub const ALL: [Self; 6] = [
        Self::NegX,
        Self::PosX,
        Self::NegY,
        Self::PosY,
        Self::NegZ,
        Self::PosZ,
    ];

    #[inline]
    pub const fn offset(self) -> (isize, isize, isize) {
        match self {
            Self::NegX => (-1, 0, 0),
            Self::PosX => (1, 0, 0),
            Self::NegY => (0, -1, 0),
            Self::PosY => (0, 1, 0),
            Self::NegZ => (0, 0, -1),
            Self::PosZ => (0, 0, 1),
        }
    }

    #[inline]
    pub const fn shade_code(self) -> u8 {
        match self {
            Self::PosY => 0,
            Self::NegZ | Self::PosZ => 1,
            Self::NegX | Self::PosX => 2,
            Self::NegY => 3,
        }
    }

    #[inline]
    const fn coords_from_slice_uv(self, s: usize, u: usize, v: usize) -> (usize, usize, usize) {
        match self {
            Self::NegX | Self::PosX => (s, v, u),
            Self::NegY | Self::PosY => (u, s, v),
            Self::NegZ | Self::PosZ => (u, v, s),
        }
    }

    #[inline]
    pub const fn quad_corners_sized(self, s: u8, u: u8, v: u8, w: u8, h: u8) -> [(u8, u8, u8); 4] {
        match self {
            Self::NegX => [(s, v, u), (s, v, u + w), (s, v + h, u + w), (s, v + h, u)],
            Self::PosX => [
                (s + 1, v, u + w),
                (s + 1, v, u),
                (s + 1, v + h, u),
                (s + 1, v + h, u + w),
            ],
            Self::NegY => [(u, s, v + h), (u, s, v), (u + w, s, v), (u + w, s, v + h)],
            Self::PosY => [
                (u, s + 1, v),
                (u, s + 1, v + h),
                (u + w, s + 1, v + h),
                (u + w, s + 1, v),
            ],
            Self::NegZ => [(u + w, v, s), (u, v, s), (u, v + h, s), (u + w, v + h, s)],
            Self::PosZ => [
                (u, v, s + 1),
                (u + w, v, s + 1),
                (u + w, v + h, s + 1),
                (u, v + h, s + 1),
            ],
        }
    }

    #[inline]
    pub fn greedy_uvs_texels(self, w: usize, h: usize) -> [[f32; 2]; 4] {
        let wf = (w * 16) as f32;
        let hf = (h * 16) as f32;
        match self {
            Self::NegX | Self::PosX | Self::NegZ | Self::PosZ => {
                [[0.0, hf], [wf, hf], [wf, 0.0], [0.0, 0.0]]
            }
            Self::PosY => [[0.0, 0.0], [0.0, hf], [wf, hf], [wf, 0.0]],
            Self::NegY => [[0.0, hf], [0.0, 0.0], [wf, 0.0], [wf, hf]],
        }
    }
}

/// CPU-side mesh output ready for upload to `wgpu` vertex & index buffers.
#[derive(Debug, Default, Clone)]
pub struct SectionMesh {
    pub vertices: Vec<PackedVoxelVertex>,
    pub indices: Vec<u32>,
}

impl SectionMesh {
    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

#[inline]
fn sample_column_block(
    sec: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    x: isize,
    y: isize,
    z: isize,
) -> u32 {
    if !(0..16).contains(&x) || !(0..16).contains(&z) {
        return generated_blocks::default_state::AIR;
    }
    let (ux, uz) = (x as usize, z as usize);
    if (0..16).contains(&y) {
        sec.get(ux, y as usize, uz)
    } else if y < 0 {
        below.map_or(generated_blocks::default_state::AIR, |b| b.get(ux, 15, uz))
    } else {
        above.map_or(generated_blocks::default_state::AIR, |a| a.get(ux, 0, uz))
    }
}

#[inline]
fn sample_cell_light(
    sec: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    x: isize,
    y: isize,
    z: isize,
) -> (u8, u8) {
    if (0..16).contains(&x) && (0..16).contains(&z) {
        let (ux, uz) = (x as usize, z as usize);
        if (0..16).contains(&y) {
            let uy = y as usize;
            (sec.sky_light(ux, uy, uz), sec.block_light(ux, uy, uz))
        } else if y < 0 {
            below.map_or_else(
                || (if sec.is_uniform_dark_sky() { 0 } else { 15 }, 0),
                |b| (b.sky_light(ux, 15, uz), b.block_light(ux, 15, uz)),
            )
        } else {
            above.map_or((15, 0), |a| {
                (a.sky_light(ux, 0, uz), a.block_light(ux, 0, uz))
            })
        }
    } else {
        let cx = x.clamp(0, 15) as usize;
        let cy = y.clamp(0, 15) as usize;
        let cz = z.clamp(0, 15) as usize;
        let sky_est = if sec.is_uniform_dark_sky() {
            0
        } else {
            sec.sky_light(cx, cy, cz).max(13)
        };
        (sky_est, sec.block_light(cx, cy, cz))
    }
}

#[inline]
fn block_emissive_light(state_id: u32) -> u8 {
    let Some(b) = generated_blocks::block_by_state_id(state_id) else {
        return 0;
    };
    match b.name.strip_prefix("minecraft:").unwrap_or(b.name) {
        "glowstone" | "lantern" | "sea_lantern" | "jack_o_lantern" | "shroomlight" => 15,
        "torch" | "wall_torch" | "end_rod" => 14,
        "soul_torch" | "soul_wall_torch" | "soul_lantern" => 10,
        "redstone_torch" | "redstone_wall_torch" => 7,
        _ => 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CornerLightAo {
    ao: u8,
    sky_sum: u8,
    blk_sum: u8,
}

/// Computes Vanilla 4-sample smooth lighting + corner AO for vertex `(vx, vy, vz)` on `face` of `(bx, by, bz)`.
#[allow(clippy::too_many_arguments)]
fn sample_smooth_vertex_ao_and_light(
    sec: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    models: &BlockModelRegistry,
    block_pos: (usize, usize, usize),
    face: FaceDir,
    vertex_local: [f32; 3],
    emissive: u8,
    use_ao: bool,
) -> CornerLightAo {
    let (bx, by, bz) = (
        block_pos.0 as isize,
        block_pos.1 as isize,
        block_pos.2 as isize,
    );
    let (ndx, ndy, ndz) = face.offset();
    let (nx, ny, nz) = (bx + ndx, by + ndy, bz + ndz);
    let base_light = sample_cell_light(sec, below, above, nx, ny, nz);
    let base_blk = base_light.1.max(emissive);

    if !use_ao {
        return CornerLightAo {
            ao: 3,
            sky_sum: base_light.0 * 4,
            blk_sum: base_blk * 4,
        };
    }

    let sx: isize = if vertex_local[0] >= 0.5 { 1 } else { -1 };
    let sy: isize = if vertex_local[1] >= 0.5 { 1 } else { -1 };
    let sz: isize = if vertex_local[2] >= 0.5 { 1 } else { -1 };

    let (t1, t2): ((isize, isize, isize), (isize, isize, isize)) = match face {
        FaceDir::NegX | FaceDir::PosX => ((0, sy, 0), (0, 0, sz)),
        FaceDir::NegY | FaceDir::PosY => ((sx, 0, 0), (0, 0, sz)),
        FaceDir::NegZ | FaceDir::PosZ => ((sx, 0, 0), (0, sy, 0)),
    };

    let p_s1 = (nx + t1.0, ny + t1.1, nz + t1.2);
    let p_s2 = (nx + t2.0, ny + t2.1, nz + t2.2);
    let p_dg = (nx + t1.0 + t2.0, ny + t1.1 + t2.1, nz + t1.2 + t2.2);

    let occ1 = models.is_opaque_full_cube(sample_column_block(
        sec, below, above, p_s1.0, p_s1.1, p_s1.2,
    ));
    let occ2 = models.is_opaque_full_cube(sample_column_block(
        sec, below, above, p_s2.0, p_s2.1, p_s2.2,
    ));
    let occ_dg = if occ1 && occ2 {
        true
    } else {
        models.is_opaque_full_cube(sample_column_block(
            sec, below, above, p_dg.0, p_dg.1, p_dg.2,
        ))
    };

    let ao = if occ1 && occ2 {
        0
    } else {
        3u8.saturating_sub(u8::from(occ1) + u8::from(occ2) + u8::from(occ_dg))
    };

    let l1 = if occ1 {
        base_light
    } else {
        sample_cell_light(sec, below, above, p_s1.0, p_s1.1, p_s1.2)
    };
    let l2 = if occ2 {
        base_light
    } else {
        sample_cell_light(sec, below, above, p_s2.0, p_s2.1, p_s2.2)
    };
    let ld = if occ_dg || (occ1 && occ2) {
        base_light
    } else {
        sample_cell_light(sec, below, above, p_dg.0, p_dg.1, p_dg.2)
    };

    let sky_sum = base_light.0 + l1.0 + l2.0 + ld.0;
    let blk_sum = base_blk + l1.1.max(emissive) + l2.1.max(emissive) + ld.1.max(emissive);
    CornerLightAo {
        ao,
        sky_sum,
        blk_sum,
    }
}

#[inline]
fn should_cull_full_face(
    self_state: u32,
    neighbor_state: u32,
    models: &BlockModelRegistry,
) -> bool {
    if generated_blocks::is_air_state(neighbor_state) {
        return false;
    }
    if self_state == neighbor_state
        && (self_state == generated_blocks::default_state::WATER
            || self_state == generated_blocks::default_state::GLASS)
    {
        return true;
    }
    models.is_opaque_full_cube(neighbor_state)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct GreedyFaceKey {
    tile_id: u16,
    rgba: [u8; 4],
    corners: [CornerLightAo; 4],
}

#[inline]
fn push_quad_indices_anisotropic(indices: &mut Vec<u32>, base: u32, corners: &[CornerLightAo; 4]) {
    let diag02 = u16::from(corners[0].ao) * 16
        + u16::from(corners[2].ao) * 16
        + u16::from(corners[0].sky_sum.max(corners[0].blk_sum))
        + u16::from(corners[2].sky_sum.max(corners[2].blk_sum));
    let diag13 = u16::from(corners[1].ao) * 16
        + u16::from(corners[3].ao) * 16
        + u16::from(corners[1].sky_sum.max(corners[1].blk_sum))
        + u16::from(corners[3].sky_sum.max(corners[3].blk_sum));

    if diag02 < diag13 {
        indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
    } else {
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Builds a dual-path (2D greedy full-cube + custom non-cube model) mesh for `section`,
/// with 4-sample per-vertex smooth lighting, corner AO, and biome tinting.
pub fn mesh_section_with_neighbors_and_models(
    section: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    models: &BlockModelRegistry,
) -> SectionMesh {
    if section.is_empty() {
        return SectionMesh::default();
    }

    let mut mesh = SectionMesh {
        vertices: Vec::with_capacity(256),
        indices: Vec::with_capacity(384),
    };

    // Pass 1: Fast 2D Greedy Mesher for `StateVisual::FullCube`
    for face in FaceDir::ALL {
        let (dx, dy, dz) = face.offset();
        let shade = face.shade_code();

        for s in 0..SECTION_SIDE {
            let mut mask = [None::<GreedyFaceKey>; SECTION_SIDE * SECTION_SIDE];
            let mut any_visible = false;

            for v in 0..SECTION_SIDE {
                for u in 0..SECTION_SIDE {
                    let (x, y, z) = face.coords_from_slice_uv(s, u, v);
                    let state = section.get(x, y, z);
                    let StateVisual::FullCube { faces, .. } = models.state_visual(state) else {
                        continue;
                    };

                    let (nx, ny, nz) = (x as isize + dx, y as isize + dy, z as isize + dz);
                    let neighbor = sample_column_block(section, below, above, nx, ny, nz);
                    if should_cull_full_face(state, neighbor, models) {
                        continue;
                    }

                    let fmat = faces[face as usize];
                    let bare = generated_blocks::block_by_state_id(state)
                        .map(|b| b.name.strip_prefix("minecraft:").unwrap_or(b.name))
                        .unwrap_or("stone");
                    let biome_id = section.biome_id(x, y, z);
                    let rgba = fmat.tint.resolve_rgba(biome_id, bare, &models.colormaps);
                    let emissive = block_emissive_light(state);

                    let unit_corners = face.quad_corners_sized(s as u8, u as u8, v as u8, 1, 1);
                    let corners = unit_corners.map(|(cx, cy, cz)| {
                        let local = [
                            (cx as f32) - (x as f32),
                            (cy as f32) - (y as f32),
                            (cz as f32) - (z as f32),
                        ];
                        sample_smooth_vertex_ao_and_light(
                            section,
                            below,
                            above,
                            models,
                            (x, y, z),
                            face,
                            local,
                            emissive,
                            true,
                        )
                    });

                    mask[v * SECTION_SIDE + u] = Some(GreedyFaceKey {
                        tile_id: fmat.tile_id,
                        rgba,
                        corners,
                    });
                    any_visible = true;
                }
            }

            if !any_visible {
                continue;
            }

            for v in 0..SECTION_SIDE {
                let mut u = 0usize;
                while u < SECTION_SIDE {
                    let Some(key) = mask[v * SECTION_SIDE + u] else {
                        u += 1;
                        continue;
                    };

                    // Only merge across quads whose 4 corner AO/light samples are uniform,
                    // preserving exact per-vertex smooth shading gradients near corners/lights!
                    let uniform_lighting = key.corners[0] == key.corners[1]
                        && key.corners[1] == key.corners[2]
                        && key.corners[2] == key.corners[3];

                    let (w, h) = if uniform_lighting {
                        let mut w = 1usize;
                        while u + w < SECTION_SIDE && mask[v * SECTION_SIDE + u + w] == Some(key) {
                            w += 1;
                        }
                        let mut h = 1usize;
                        'grow_h: while v + h < SECTION_SIDE {
                            for du in 0..w {
                                if mask[(v + h) * SECTION_SIDE + u + du] != Some(key) {
                                    break 'grow_h;
                                }
                            }
                            h += 1;
                        }
                        (w, h)
                    } else {
                        (1, 1)
                    };

                    for dv in 0..h {
                        for du in 0..w {
                            mask[(v + dv) * SECTION_SIDE + u + du] = None;
                        }
                    }

                    let base = mesh.vertices.len() as u32;
                    let corners =
                        face.quad_corners_sized(s as u8, u as u8, v as u8, w as u8, h as u8);
                    let uvs = face.greedy_uvs_texels(w, h);
                    for i in 0..4 {
                        let (cx, cy, cz) = corners[i];
                        let cl = key.corners[i];
                        mesh.vertices.push(PackedVoxelVertex::pack_smooth(
                            [cx as f32, cy as f32, cz as f32],
                            uvs[i],
                            key.tile_id,
                            true,
                            cl.ao,
                            shade,
                            cl.sky_sum,
                            cl.blk_sum,
                            key.rgba,
                        ));
                    }
                    push_quad_indices_anisotropic(&mut mesh.indices, base, &key.corners);

                    u += w;
                }
            }
        }
    }

    // Pass 2: Non-Cube Element Mesher for `StateVisual::CustomModel` (JSON & procedural models!)
    for y in 0..SECTION_SIDE {
        for z in 0..SECTION_SIDE {
            for x in 0..SECTION_SIDE {
                let state = section.get(x, y, z);
                let StateVisual::CustomModel(quads) = models.state_visual(state) else {
                    continue;
                };
                let bare = generated_blocks::block_by_state_id(state)
                    .map(|b| b.name.strip_prefix("minecraft:").unwrap_or(b.name))
                    .unwrap_or("stone");
                let biome_id = section.biome_id(x, y, z);
                let emissive = block_emissive_light(state);

                for q in quads.iter() {
                    if let Some(cf) = q.cull_face {
                        let (dx, dy, dz) = cf.offset();
                        let nb = sample_column_block(
                            section,
                            below,
                            above,
                            x as isize + dx,
                            y as isize + dy,
                            z as isize + dz,
                        );
                        if models.is_opaque_full_cube(nb) {
                            continue;
                        }
                    }

                    let rgba = q.tint.resolve_rgba(biome_id, bare, &models.colormaps);
                    let shade =
                        shade_code_from_normal(q.normal, q.shade_code != 0 || q.normal[1] >= 0.9);
                    let effective_shade = if !q.ambient_occlusion && q.shade_code == 0 {
                        0
                    } else {
                        q.shade_code.min(shade.max(q.shade_code))
                    };

                    let mut cl_arr = [CornerLightAo {
                        ao: 3,
                        sky_sum: 60,
                        blk_sum: 0,
                    }; 4];
                    let base = mesh.vertices.len() as u32;
                    for i in 0..4 {
                        let lp = q.positions[i];
                        let cl = sample_smooth_vertex_ao_and_light(
                            section,
                            below,
                            above,
                            models,
                            (x, y, z),
                            q.sample_face,
                            lp,
                            emissive,
                            q.ambient_occlusion,
                        );
                        cl_arr[i] = cl;
                        mesh.vertices.push(PackedVoxelVertex::pack_smooth(
                            [x as f32 + lp[0], y as f32 + lp[1], z as f32 + lp[2]],
                            q.uvs[i],
                            q.tile_id,
                            false,
                            cl.ao,
                            effective_shade,
                            cl.sky_sum,
                            cl.blk_sum,
                            rgba,
                        ));
                    }
                    push_quad_indices_anisotropic(&mut mesh.indices, base, &cl_arr);
                }
            }
        }
    }

    mesh
}

/// Builds a 2D greedy-merged + non-cube model voxel mesh using the default model registry.
pub fn mesh_section_with_neighbors(
    section: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
) -> SectionMesh {
    mesh_section_with_neighbors_and_models(section, below, above, default_block_model_registry())
}

/// Builds a voxel mesh for an isolated `ChunkSection`.
pub fn mesh_section(section: &ChunkSection) -> SectionMesh {
    mesh_section_with_neighbors(section, None, None)
}

/// Meshes a full vertical chunk column (`sections[0..N]`) with cross-section vertical neighbor culling.
pub fn mesh_chunk_column(sections: &[ChunkSection]) -> Vec<SectionMesh> {
    mesh_chunk_column_with_models(sections, default_block_model_registry())
}

/// Meshes a full vertical chunk column (`sections[0..N]`) using a custom `BlockModelRegistry`.
pub fn mesh_chunk_column_with_models(
    sections: &[ChunkSection],
    models: &BlockModelRegistry,
) -> Vec<SectionMesh> {
    (0..sections.len())
        .map(|i| {
            let below = i.checked_sub(1).and_then(|idx| sections.get(idx));
            let above = sections.get(i + 1);
            mesh_section_with_neighbors_and_models(&sections[i], below, above, models)
        })
        .collect()
}

/// Meshes a batch of chunk sections concurrently on the background `rayon` worker pool.
pub fn mesh_sections_parallel(sections: &[ChunkSection]) -> Vec<SectionMesh> {
    let models = default_block_model_registry();
    (0..sections.len())
        .into_par_iter()
        .map(|i| {
            let below = i.checked_sub(1).and_then(|idx| sections.get(idx));
            let above = sections.get(i + 1);
            mesh_section_with_neighbors_and_models(&sections[i], below, above, models)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_section_produces_zero_vertices() {
        let sec = ChunkSection::new_air();
        let mesh = mesh_section(&sec);
        assert!(mesh.is_empty());
    }

    #[test]
    fn single_block_and_2x2x2_cube_greedy_merge_to_six_quads() {
        let stone = generated_blocks::default_state::STONE;
        let mut single = ChunkSection::new_air();
        single.set(4, 4, 4, stone);
        let m1 = mesh_section(&single);
        assert_eq!(m1.quad_count(), 6);
        assert_eq!(m1.vertices.len(), 24);
        assert_eq!(m1.indices.len(), 36);

        let mut cube = ChunkSection::new_air();
        for dx in 0..2 {
            for dy in 0..2 {
                for dz in 0..2 {
                    cube.set(2 + dx, 2 + dy, 2 + dz, stone);
                }
            }
        }
        // Greedy mesher merges each uniformly-lit 2x2 face into 1 quad -> 6 quads total!
        let m_cube = mesh_section(&cube);
        assert_eq!(m_cube.quad_count(), 6);
    }

    #[test]
    fn non_cube_stairs_and_smooth_ao_corners_mesh_accurately() {
        let stone = generated_blocks::default_state::STONE;
        let stair = generated_blocks::default_state_by_name("oak_stairs").unwrap();
        let mut sec = ChunkSection::new_air();
        // L-shaped stone corner producing vertex AO < 3 on the floor crease!
        sec.set(4, 4, 4, stone);
        sec.set(4, 5, 3, stone);
        sec.set(6, 4, 4, stair);
        let m = mesh_section(&sec);
        assert!(m.quad_count() >= 18, "two full cubes + 12-quad stair model");
        // Verify at least one vertex has smooth AO < 3 from the adjacent raised stone block!
        let saw_shadowed_ao = m.vertices.iter().any(|v| ((v.word1 >> 28) & 0x03) < 3);
        assert!(
            saw_shadowed_ao,
            "expected per-vertex corner AO darkening < 3"
        );
    }
}
