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

/// CPU-side mesh output ready for upload to `wgpu` opaque & translucent vertex/index buffers.
#[derive(Debug, Default, Clone)]
pub struct SectionMesh {
    pub vertices: Vec<PackedVoxelVertex>,
    pub indices: Vec<u32>,
    pub translucent_vertices: Vec<PackedVoxelVertex>,
    pub translucent_indices: Vec<u32>,
}

impl SectionMesh {
    pub fn quad_count(&self) -> usize {
        (self.indices.len() + self.translucent_indices.len()) / 6
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() && self.translucent_indices.is_empty()
    }

    pub fn opaque_is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn translucent_is_empty(&self) -> bool {
        self.translucent_indices.is_empty()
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
        "glowstone" | "lantern" | "sea_lantern" | "jack_o_lantern" | "shroomlight" | "lava"
        | "fire" => 15,
        "torch" | "wall_torch" | "end_rod" => 14,
        "soul_torch" | "soul_wall_torch" | "soul_lantern" | "soul_fire" => 10,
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
        translucent_vertices: Vec::new(),
        translucent_indices: Vec::new(),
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

    // Pass 3: Sloped Cellular Fluid Mesher (`water`, `lava`, and `waterlogged=true` blocks)
    for y in 0..SECTION_SIDE {
        for z in 0..SECTION_SIDE {
            for x in 0..SECTION_SIDE {
                let state = section.get(x, y, z);
                let Some((is_lava, level, is_waterlogged)) = fluid_info(models, state) else {
                    continue;
                };
                let biome_id = section.biome_id(x, y, z);
                let rgba = if is_lava {
                    [255, 255, 255, 255]
                } else {
                    models.colormaps.water_rgba(biome_id)
                };
                let emissive = if is_lava { 15u8 } else { 0u8 };
                let (dst_verts, dst_indices) = if is_lava {
                    (&mut mesh.vertices, &mut mesh.indices)
                } else {
                    (
                        &mut mesh.translucent_vertices,
                        &mut mesh.translucent_indices,
                    )
                };

                let (xi, yi, zi) = (x as isize, y as isize, z as isize);
                let above_st = sample_column_block(section, below, above, xi, yi + 1, zi);
                let above_same =
                    fluid_info(models, above_st).is_some_and(|(ol, _, _)| ol == is_lava);

                // 4 top corners: [0]=(0,0), [1]=(0,1), [2]=(1,1), [3]=(1,0)
                let h00 = if is_waterlogged {
                    if above_same { 1.0 } else { 0.885 }
                } else {
                    fluid_corner_height(
                        section,
                        below,
                        above,
                        models,
                        (xi, yi, zi),
                        is_lava,
                        (0, 0),
                    )
                };
                let h01 = if is_waterlogged {
                    if above_same { 1.0 } else { 0.885 }
                } else {
                    fluid_corner_height(
                        section,
                        below,
                        above,
                        models,
                        (xi, yi, zi),
                        is_lava,
                        (0, 1),
                    )
                };
                let h11 = if is_waterlogged {
                    if above_same { 1.0 } else { 0.885 }
                } else {
                    fluid_corner_height(
                        section,
                        below,
                        above,
                        models,
                        (xi, yi, zi),
                        is_lava,
                        (1, 1),
                    )
                };
                let h10 = if is_waterlogged {
                    if above_same { 1.0 } else { 0.885 }
                } else {
                    fluid_corner_height(
                        section,
                        below,
                        above,
                        models,
                        (xi, yi, zi),
                        is_lava,
                        (1, 0),
                    )
                };

                let (flow_x, flow_z) = if is_waterlogged {
                    (0.0, 0.0)
                } else {
                    fluid_flow_vector(section, below, above, models, (xi, yi, zi), is_lava, level)
                };
                let is_flowing = flow_x.abs() > 0.01 || flow_z.abs() > 0.01;
                let top_tile = if is_lava {
                    if is_flowing {
                        models.fluid_tiles.lava_flow
                    } else {
                        models.fluid_tiles.lava_still
                    }
                } else if is_flowing {
                    models.fluid_tiles.water_flow
                } else {
                    models.fluid_tiles.water_still
                };
                let side_tile = if is_lava {
                    models.fluid_tiles.lava_flow
                } else {
                    models.fluid_tiles.water_flow
                };

                let (light_sky, light_blk) = sample_cell_light(section, below, above, xi, yi, zi);
                let sky_sum = light_sky * 4;
                let blk_sum = light_blk.max(emissive) * 4;
                let (fx, fy, fz) = (x as f32, y as f32, z as f32);

                // Top face (`PosY`) unless same fluid is directly above
                if !above_same {
                    let top_uvs = if is_flowing {
                        rotated_fluid_top_uvs(flow_z.atan2(flow_x))
                    } else {
                        [[0.0, 0.0], [0.0, 16.0], [16.0, 16.0], [16.0, 0.0]]
                    };
                    let base = dst_verts.len() as u32;
                    let top_pts = [
                        [fx, fy + h00, fz],
                        [fx, fy + h01, fz + 1.0],
                        [fx + 1.0, fy + h11, fz + 1.0],
                        [fx + 1.0, fy + h10, fz],
                    ];
                    for i in 0..4 {
                        dst_verts.push(PackedVoxelVertex::pack_smooth(
                            top_pts[i], top_uvs[i], top_tile, false, 3, 0, sky_sum, blk_sum, rgba,
                        ));
                    }
                    dst_indices.extend_from_slice(&[
                        base,
                        base + 1,
                        base + 2,
                        base,
                        base + 2,
                        base + 3,
                    ]);
                }

                // Skip side/bottom faces for waterlogged blocks (existing block model supplies sides)
                if is_waterlogged {
                    continue;
                }

                // Bottom face (`NegY`)
                let below_st = sample_column_block(section, below, above, xi, yi - 1, zi);
                let below_same =
                    fluid_info(models, below_st).is_some_and(|(ol, _, _)| ol == is_lava);
                if !below_same && !models.is_opaque_full_cube(below_st) {
                    let base = dst_verts.len() as u32;
                    let bot_pts = [
                        [fx, fy, fz + 1.0],
                        [fx, fy, fz],
                        [fx + 1.0, fy, fz],
                        [fx + 1.0, fy, fz + 1.0],
                    ];
                    let bot_uvs = [[0.0, 16.0], [0.0, 0.0], [16.0, 0.0], [16.0, 16.0]];
                    for i in 0..4 {
                        dst_verts.push(PackedVoxelVertex::pack_smooth(
                            bot_pts[i], bot_uvs[i], side_tile, false, 3, 3, sky_sum, blk_sum, rgba,
                        ));
                    }
                    dst_indices.extend_from_slice(&[
                        base,
                        base + 1,
                        base + 2,
                        base,
                        base + 2,
                        base + 3,
                    ]);
                }

                // 4 Side faces matching sloped top corner heights!
                let side_defs = [
                    (
                        (-1isize, 0isize),
                        2u8,
                        [
                            [fx, fy, fz],
                            [fx, fy, fz + 1.0],
                            [fx, fy + h01, fz + 1.0],
                            [fx, fy + h00, fz],
                        ],
                        [h01, h00],
                    ),
                    (
                        (1, 0),
                        2,
                        [
                            [fx + 1.0, fy, fz + 1.0],
                            [fx + 1.0, fy, fz],
                            [fx + 1.0, fy + h10, fz],
                            [fx + 1.0, fy + h11, fz + 1.0],
                        ],
                        [h10, h11],
                    ),
                    (
                        (0, -1),
                        1,
                        [
                            [fx + 1.0, fy, fz],
                            [fx, fy, fz],
                            [fx, fy + h00, fz],
                            [fx + 1.0, fy + h10, fz],
                        ],
                        [h00, h10],
                    ),
                    (
                        (0, 1),
                        1,
                        [
                            [fx, fy, fz + 1.0],
                            [fx + 1.0, fy, fz + 1.0],
                            [fx + 1.0, fy + h11, fz + 1.0],
                            [fx, fy + h01, fz + 1.0],
                        ],
                        [h01, h11],
                    ),
                ];

                for ((dx, dz), shade_code, pts, top_hs) in side_defs {
                    let nb_st = sample_column_block(section, below, above, xi + dx, yi, zi + dz);
                    if fluid_info(models, nb_st).is_some_and(|(ol, _, _)| ol == is_lava)
                        || models.is_opaque_full_cube(nb_st)
                    {
                        continue;
                    }
                    let uvs = [
                        [0.0, 16.0],
                        [16.0, 16.0],
                        [16.0, (1.0 - top_hs[1]) * 16.0],
                        [0.0, (1.0 - top_hs[0]) * 16.0],
                    ];
                    let base = dst_verts.len() as u32;
                    for i in 0..4 {
                        dst_verts.push(PackedVoxelVertex::pack_smooth(
                            pts[i], uvs[i], side_tile, false, 3, shade_code, sky_sum, blk_sum, rgba,
                        ));
                    }
                    dst_indices.extend_from_slice(&[
                        base,
                        base + 1,
                        base + 2,
                        base,
                        base + 2,
                        base + 3,
                    ]);
                }
            }
        }
    }

    mesh
}

#[inline]
fn fluid_info(models: &BlockModelRegistry, state_id: u32) -> Option<(bool, u8, bool)> {
    match models.state_visual(state_id) {
        StateVisual::Fluid { is_lava, level } => Some((*is_lava, *level, false)),
        StateVisual::CustomModel(_)
            if generated_blocks::state_property(state_id, "waterlogged") == Some("true") =>
        {
            Some((false, 0, true))
        }
        _ => None,
    }
}

#[inline]
fn level_to_height(level: u8) -> f32 {
    if level == 0 || level >= 8 {
        8.0 / 9.0
    } else {
        (8 - level) as f32 / 9.0
    }
}

fn fluid_corner_height(
    sec: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    models: &BlockModelRegistry,
    pos: (isize, isize, isize),
    target_is_lava: bool,
    corner: (isize, isize),
) -> f32 {
    let mut sum = 0.0f32;
    let mut count = 0.0f32;
    for dz in -1..=0isize {
        for dx in -1..=0isize {
            let nx = pos.0 + corner.0 + dx;
            let nz = pos.2 + corner.1 + dz;
            let above_nb = sample_column_block(sec, below, above, nx, pos.1 + 1, nz);
            if fluid_info(models, above_nb).is_some_and(|(ol, _, _)| ol == target_is_lava) {
                return 1.0;
            }
            let nb = sample_column_block(sec, below, above, nx, pos.1, nz);
            if let Some((ol, lvl, _)) = fluid_info(models, nb)
                && ol == target_is_lava
            {
                let h = level_to_height(lvl);
                if lvl == 0 || lvl >= 8 {
                    sum += h * 10.0;
                    count += 10.0;
                } else {
                    sum += h;
                    count += 1.0;
                }
            } else if !models.is_opaque_full_cube(nb) {
                count += 1.0;
            }
        }
    }
    if count > 0.0 {
        (sum / count).clamp(0.05, 1.0)
    } else {
        8.0 / 9.0
    }
}

fn fluid_flow_vector(
    sec: &ChunkSection,
    below: Option<&ChunkSection>,
    above: Option<&ChunkSection>,
    models: &BlockModelRegistry,
    pos: (isize, isize, isize),
    target_is_lava: bool,
    self_level: u8,
) -> (f32, f32) {
    let self_h = level_to_height(self_level);
    let mut fx = 0.0f32;
    let mut fz = 0.0f32;
    for (dx, dz) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
        let nb = sample_column_block(sec, below, above, pos.0 + dx, pos.1, pos.2 + dz);
        if let Some((ol, lvl, _)) = fluid_info(models, nb) {
            if ol == target_is_lava {
                let diff = self_h - level_to_height(lvl);
                fx += (dx as f32) * diff;
                fz += (dz as f32) * diff;
            }
        } else if !models.is_opaque_full_cube(nb) {
            fx += (dx as f32) * self_h * 0.5;
            fz += (dz as f32) * self_h * 0.5;
        }
    }
    (fx, fz)
}

fn rotated_fluid_top_uvs(angle_rad: f32) -> [[f32; 2]; 4] {
    let c = angle_rad.cos();
    let s = angle_rad.sin();
    let norm = (c.abs() + s.abs()).max(1.0);
    let corners = [[-1.0f32, -1.0], [-1.0, 1.0], [1.0, 1.0], [1.0, -1.0]];
    let mut out = [[0.0f32; 2]; 4];
    for i in 0..4 {
        let rx = (corners[i][0] * c - corners[i][1] * s) / norm;
        let ry = (corners[i][0] * s + corners[i][1] * c) / norm;
        out[i] = [
            ((rx + 1.0) * 8.0).clamp(0.0, 16.0),
            ((ry + 1.0) * 8.0).clamp(0.0, 16.0),
        ];
    }
    out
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

    #[test]
    fn flowing_water_meshes_sloped_translucent_quads_and_lava_glows() {
        let water_src = generated_blocks::default_state::WATER;
        let water_flow = generated_blocks::with_state_property(water_src, "level", "3").unwrap();
        let lava = generated_blocks::default_state_by_name("lava").unwrap();

        let mut sec = ChunkSection::new_air();
        sec.set(4, 4, 4, water_src);
        sec.set(5, 4, 4, water_flow);
        sec.set(8, 4, 4, lava);

        let m = mesh_section(&sec);
        assert!(
            !m.translucent_indices.is_empty(),
            "water should emit into translucent fluid buffer"
        );
        // Verify sloped height on flowing water vertex (`y` between 4.0 and 5.0, less than 4.9)
        let mut heights: Vec<f32> = m
            .translucent_vertices
            .iter()
            .map(|v| (((v.word0 >> 16) & 0xFFFF) as f32) / 1024.0 - 4.0)
            .collect();
        heights.sort_by(f32::total_cmp);
        assert!(
            heights.iter().any(|&h| h > 4.1 && h < 4.85),
            "expected sloped flowing water corner height between 4.1 and 4.85, got {heights:?}"
        );
        // Verify lava emits into opaque buffer with full block light (blk_sum == 60)
        assert!(
            m.vertices.iter().any(|v| ((v.word2 >> 26) & 0x3F) == 60),
            "lava should emit max block light (sum=60)"
        );
    }
}
