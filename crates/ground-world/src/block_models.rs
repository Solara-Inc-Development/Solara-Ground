//! Runtime Vanilla MC `26.3` `assets/minecraft/blockstates/*.json` and `models/block/*.json`
//! loader (parent inheritance, element cuboids, `-45..+45°` axis rotations, UVs, `cullface`,
//! `tintindex`, weighted variants, `multipart` `AND`/`OR` rules, and `uvlock`), plus clean-room
//! procedural non-cube geometry fallback when Mojang assets are absent (e.g. CI).

use crate::assets::{
    BiomeColormaps, BlockTextureAtlas, LAYER_BEDROCK, LAYER_CHEST_FRONT, LAYER_COBBLESTONE,
    LAYER_CRAFTING_TOP, LAYER_DEEPSLATE, LAYER_DIRT, LAYER_FIRE, LAYER_FURNACE_FRONT, LAYER_GLASS,
    LAYER_GLOWSTONE, LAYER_GRASS_SIDE, LAYER_GRASS_TOP, LAYER_LANTERN, LAYER_LAVA,
    LAYER_OAK_DOOR_BOTTOM, LAYER_OAK_DOOR_TOP, LAYER_OAK_LEAVES, LAYER_OAK_LOG_SIDE,
    LAYER_OAK_LOG_TOP, LAYER_OAK_PLANKS, LAYER_RED_WOOL, LAYER_SAND, LAYER_STONE,
    LAYER_TINTED_SOLID, LAYER_TORCH, LAYER_WATER, LocalMojangAssets, block_face_material_biome,
    procedural_block_color,
};
use crate::generated_blocks::{
    self, TOTAL_BLOCK_STATES, is_air_state, state_properties_buf, state_property,
};
use crate::mesh::FaceDir;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Tint source for a baked face (`None`, Grass colormap, Foliage colormap, Water tint, or Fixed RGB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TintSource {
    None,
    Grass,
    Foliage,
    Water,
    Fixed([u8; 4]),
}

impl TintSource {
    #[inline]
    pub fn resolve_rgba(self, biome_id: u32, bare_block: &str, cmaps: &BiomeColormaps) -> [u8; 4] {
        match self {
            Self::None => [255, 255, 255, 255],
            Self::Grass => cmaps.grass_rgba(biome_id),
            Self::Foliage => cmaps.foliage_rgba(biome_id, bare_block),
            Self::Water => cmaps.water_rgba(biome_id),
            Self::Fixed(rgba) => rgba,
        }
    }
}

/// Vanilla directional shading tier (`0 = 1.00` Top/Unshaded, `1 = 0.80` N/S, `2 = 0.60` W/E, `3 = 0.50` Bottom).
#[inline]
pub fn shade_code_from_normal(normal: [f32; 3], shaded: bool) -> u8 {
    if !shaded {
        return 0;
    }
    let ax = normal[0].abs();
    let ay = normal[1].abs();
    let az = normal[2].abs();
    if ay >= ax && ay >= az {
        if normal[1] >= 0.0 { 0 } else { 3 }
    } else if az >= ax {
        1
    } else {
        2
    }
}

/// Pre-baked CCW quad in block-local `[0.0..1.0]` coordinates (`px / 16.0`) with texel UVs (`0.0..16.0`).
#[derive(Debug, Clone, Copy)]
pub struct BakedModelQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub normal: [f32; 3],
    pub cull_face: Option<FaceDir>,
    pub sample_face: FaceDir,
    pub tile_id: u16,
    pub tint: TintSource,
    pub shade_code: u8,
    pub ambient_occlusion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullCubeFace {
    pub tile_id: u16,
    pub tint: TintSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidTileIds {
    pub water_still: u16,
    pub water_flow: u16,
    pub lava_still: u16,
    pub lava_flow: u16,
}

/// Classification of each of the `35,723` MC `26.3` block states for the dual-path + fluid section mesher:
/// - `Air`: skipped
/// - `FullCube`: fast 2D Greedy Mesher (`opaque` controls whether neighbors cull against it!)
/// - `CustomModel`: non-cube element quad emitter (stairs, slabs, fences, walls, doors, JSON models, etc.)
/// - `Fluid`: cellular fluid (`water` / `lava`, `level = 0..=15`) meshed with sloped corner heights
#[derive(Debug, Clone)]
pub enum StateVisual {
    Air,
    FullCube {
        faces: [FullCubeFace; 6],
        opaque: bool,
    },
    CustomModel(Arc<Vec<BakedModelQuad>>),
    Fluid {
        is_lava: bool,
        level: u8,
    },
}

/// Complete block model & colormap registry indexed directly by `state_id` (`0..TOTAL_BLOCK_STATES`)
/// for O(1) lock-free lookup on `rayon` meshing threads.
#[derive(Debug, Clone)]
pub struct BlockModelRegistry {
    states: Arc<Vec<StateVisual>>,
    pub colormaps: BiomeColormaps,
    pub fluid_tiles: FluidTileIds,
    pub loaded_json_blockstates: usize,
    pub loaded_json_models: usize,
}

static DEFAULT_REGISTRY: OnceLock<BlockModelRegistry> = OnceLock::new();

pub fn default_block_model_registry() -> &'static BlockModelRegistry {
    DEFAULT_REGISTRY.get_or_init(|| {
        let assets = LocalMojangAssets::default();
        let atlas = assets.build_block_atlas();
        BlockModelRegistry::build(&assets, &atlas)
    })
}

impl BlockModelRegistry {
    #[inline]
    pub fn state_visual(&self, state_id: u32) -> &StateVisual {
        self.states
            .get(state_id as usize)
            .unwrap_or(&StateVisual::Air)
    }

    #[inline]
    pub fn is_opaque_full_cube(&self, state_id: u32) -> bool {
        matches!(
            self.state_visual(state_id),
            StateVisual::FullCube { opaque: true, .. }
        )
    }

    /// Loads `blockstates/*.json` + `models/block/*.json` from `assets` (stitching into `atlas`),
    /// falling back per-block to clean-room procedural full-cube and non-cube shapes when absent.
    pub fn build(assets: &LocalMojangAssets, atlas: &BlockTextureAtlas) -> Self {
        let colormaps = BiomeColormaps::from_assets(assets);
        let mut raw_model_cache: HashMap<String, Option<RawBlockModel>> = HashMap::new();
        let mut resolved_model_cache: HashMap<String, Option<ResolvedJsonModel>> = HashMap::new();
        let mut loaded_json_blockstates = 0usize;

        let mut states = vec![StateVisual::Air; TOTAL_BLOCK_STATES];

        for block_range in generated_blocks::BLOCK_RANGES {
            let bare = block_range
                .name
                .strip_prefix("minecraft:")
                .unwrap_or(block_range.name);
            if matches!(bare, "air" | "cave_air" | "void_air") {
                continue;
            }

            if matches!(bare, "water" | "lava") {
                let is_lava = bare == "lava";
                for sid in block_range.min_state_id..=block_range.max_state_id {
                    let level = state_property(sid, "level")
                        .and_then(|s| s.parse::<u8>().ok())
                        .unwrap_or(0)
                        .min(15);
                    states[sid as usize] = StateVisual::Fluid { is_lava, level };
                }
                continue;
            }

            let parsed_bs = assets
                .read_blockstate_json(bare)
                .and_then(|s| serde_json::from_str::<RawBlockStateFile>(&s).ok());
            if parsed_bs.is_some() {
                loaded_json_blockstates += 1;
            }

            for sid in block_range.min_state_id..=block_range.max_state_id {
                if let Some(bs) = &parsed_bs
                    && let Some(vis) = build_json_state_visual(
                        sid,
                        bare,
                        bs,
                        assets,
                        atlas,
                        &mut raw_model_cache,
                        &mut resolved_model_cache,
                    )
                {
                    states[sid as usize] = vis;
                    continue;
                }
                states[sid as usize] = build_procedural_state_visual(sid, bare, &colormaps);
            }
        }

        let loaded_json_models = raw_model_cache.values().filter(|v| v.is_some()).count();
        Self {
            states: Arc::new(states),
            colormaps,
            fluid_tiles: FluidTileIds {
                water_still: atlas.water_still_tile(),
                water_flow: atlas.water_flow_tile(),
                lava_still: atlas.lava_still_tile(),
                lava_flow: atlas.lava_flow_tile(),
            },
            loaded_json_blockstates,
            loaded_json_models,
        }
    }
}

// ============================================================================
// 1. JSON `models/block/*.json` & `blockstates/*.json` Deserializers
// ============================================================================

#[derive(Debug, Clone, Deserialize)]
struct RawBlockModel {
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    ambientocclusion: Option<bool>,
    #[serde(default)]
    textures: HashMap<String, String>,
    #[serde(default)]
    elements: Option<Vec<RawModelElement>>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawModelElement {
    from: [f32; 3],
    to: [f32; 3],
    #[serde(default)]
    rotation: Option<RawElementRotation>,
    #[serde(default = "default_true")]
    shade: bool,
    faces: HashMap<String, RawElementFace>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawElementRotation {
    origin: [f32; 3],
    axis: String,
    angle: f32,
    #[serde(default)]
    rescale: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct RawElementFace {
    #[serde(default)]
    uv: Option<[f32; 4]>,
    texture: String,
    #[serde(default)]
    cullface: Option<String>,
    #[serde(default)]
    rotation: i32,
    #[serde(default = "default_neg_one")]
    tintindex: i32,
}

const fn default_true() -> bool {
    true
}

const fn default_neg_one() -> i32 {
    -1
}

const fn default_one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
struct RawBlockStateFile {
    #[serde(default)]
    variants: Option<HashMap<String, VariantSelector>>,
    #[serde(default)]
    multipart: Option<Vec<MultipartCase>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum VariantSelector {
    Single(AppliedModelRef),
    Weighted(Vec<AppliedModelRef>),
}

impl VariantSelector {
    fn first_or_weighted(&self) -> Option<&AppliedModelRef> {
        match self {
            Self::Single(m) => Some(m),
            Self::Weighted(list) => list
                .iter()
                .max_by_key(|m| m.weight)
                .or_else(|| list.first()),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct AppliedModelRef {
    model: String,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    uvlock: bool,
    #[serde(default = "default_one")]
    weight: u32,
}

#[derive(Debug, Clone, Deserialize)]
struct MultipartCase {
    #[serde(default)]
    when: Option<serde_json::Value>,
    apply: VariantSelector,
}

#[derive(Debug, Clone)]
struct ResolvedJsonModel {
    ambientocclusion: bool,
    textures: HashMap<String, String>,
    elements: Vec<RawModelElement>,
}

fn clean_model_key(raw: &str) -> String {
    let s = raw.strip_prefix("minecraft:").unwrap_or(raw);
    s.strip_prefix("block/").unwrap_or(s).to_owned()
}

fn resolve_json_model(
    model_ref: &str,
    assets: &LocalMojangAssets,
    raw_cache: &mut HashMap<String, Option<RawBlockModel>>,
    resolved_cache: &mut HashMap<String, Option<ResolvedJsonModel>>,
    depth: usize,
) -> Option<ResolvedJsonModel> {
    if depth > 16 {
        return None;
    }
    let key = clean_model_key(model_ref);
    if let Some(cached) = resolved_cache.get(&key) {
        return cached.clone();
    }

    let raw_opt = if let Some(r) = raw_cache.get(&key) {
        r.clone()
    } else {
        let loaded = assets
            .read_block_model_json(&key)
            .and_then(|s| serde_json::from_str::<RawBlockModel>(&s).ok())
            .or_else(|| builtin_template_parent_model(&key));
        raw_cache.insert(key.clone(), loaded.clone());
        loaded
    };
    let Some(raw) = raw_opt else {
        resolved_cache.insert(key, None);
        return None;
    };

    let parent_resolved = if let Some(parent_ref) = &raw.parent {
        resolve_json_model(parent_ref, assets, raw_cache, resolved_cache, depth + 1)
    } else {
        None
    };

    let mut textures = parent_resolved
        .as_ref()
        .map(|p| p.textures.clone())
        .unwrap_or_default();
    for (tk, tv) in raw.textures {
        textures.insert(tk, tv);
    }
    let ambientocclusion = raw
        .ambientocclusion
        .or_else(|| parent_resolved.as_ref().map(|p| p.ambientocclusion))
        .unwrap_or(true);
    let elements = raw
        .elements
        .or_else(|| parent_resolved.map(|p| p.elements))
        .unwrap_or_default();

    let resolved = ResolvedJsonModel {
        ambientocclusion,
        textures,
        elements,
    };
    resolved_cache.insert(key, Some(resolved.clone()));
    Some(resolved)
}

/// Provides standard parent geometry templates (`cube_all`, `cube_column`, `cube_bottom_top`,
/// `orientable`, `cross`, `tinted_cross`) even when a custom resource pack only ships child JSONs!
fn builtin_template_parent_model(key: &str) -> Option<RawBlockModel> {
    let full_cube_faces = |down: &str, up: &str, n: &str, s: &str, w: &str, e: &str| {
        let mut faces = HashMap::new();
        for (k, tex) in [
            ("down", down),
            ("up", up),
            ("north", n),
            ("south", s),
            ("west", w),
            ("east", e),
        ] {
            faces.insert(
                k.to_owned(),
                RawElementFace {
                    uv: None,
                    texture: tex.to_owned(),
                    cullface: Some(k.to_owned()),
                    rotation: 0,
                    tintindex: -1,
                },
            );
        }
        vec![RawModelElement {
            from: [0.0, 0.0, 0.0],
            to: [16.0, 16.0, 16.0],
            rotation: None,
            shade: true,
            faces,
        }]
    };

    match key {
        "cube_all" => Some(RawBlockModel {
            parent: None,
            ambientocclusion: Some(true),
            textures: HashMap::new(),
            elements: Some(full_cube_faces(
                "#all", "#all", "#all", "#all", "#all", "#all",
            )),
        }),
        "cube_column" | "cube_column_horizontal" => Some(RawBlockModel {
            parent: None,
            ambientocclusion: Some(true),
            textures: HashMap::new(),
            elements: Some(full_cube_faces(
                "#end", "#end", "#side", "#side", "#side", "#side",
            )),
        }),
        "cube_bottom_top" => Some(RawBlockModel {
            parent: None,
            ambientocclusion: Some(true),
            textures: HashMap::new(),
            elements: Some(full_cube_faces(
                "#bottom", "#top", "#side", "#side", "#side", "#side",
            )),
        }),
        "orientable" | "orientable_with_bottom" => Some(RawBlockModel {
            parent: None,
            ambientocclusion: Some(true),
            textures: HashMap::new(),
            elements: Some(full_cube_faces(
                "#bottom", "#top", "#front", "#side", "#side", "#side",
            )),
        }),
        "cube" => Some(RawBlockModel {
            parent: None,
            ambientocclusion: Some(true),
            textures: HashMap::new(),
            elements: Some(full_cube_faces(
                "#down", "#up", "#north", "#south", "#west", "#east",
            )),
        }),
        "cross" | "tinted_cross" => {
            let tint = if key == "tinted_cross" { 0 } else { -1 };
            let mut f_ns = HashMap::new();
            for dir in ["north", "south"] {
                f_ns.insert(
                    dir.to_owned(),
                    RawElementFace {
                        uv: Some([0.0, 0.0, 16.0, 16.0]),
                        texture: "#cross".to_owned(),
                        cullface: None,
                        rotation: 0,
                        tintindex: tint,
                    },
                );
            }
            let mut f_we = HashMap::new();
            for dir in ["west", "east"] {
                f_we.insert(
                    dir.to_owned(),
                    RawElementFace {
                        uv: Some([0.0, 0.0, 16.0, 16.0]),
                        texture: "#cross".to_owned(),
                        cullface: None,
                        rotation: 0,
                        tintindex: tint,
                    },
                );
            }
            Some(RawBlockModel {
                parent: None,
                ambientocclusion: Some(false),
                textures: HashMap::new(),
                elements: Some(vec![
                    RawModelElement {
                        from: [0.8, 0.0, 8.0],
                        to: [15.2, 16.0, 8.0],
                        rotation: Some(RawElementRotation {
                            origin: [8.0, 8.0, 8.0],
                            axis: "y".to_owned(),
                            angle: 45.0,
                            rescale: true,
                        }),
                        shade: false,
                        faces: f_ns,
                    },
                    RawModelElement {
                        from: [8.0, 0.0, 0.8],
                        to: [8.0, 16.0, 15.2],
                        rotation: Some(RawElementRotation {
                            origin: [8.0, 8.0, 8.0],
                            axis: "y".to_owned(),
                            angle: 45.0,
                            rescale: true,
                        }),
                        shade: false,
                        faces: f_we,
                    },
                ]),
            })
        }
        _ => None,
    }
}

fn resolve_texture_var<'a>(tex_ref: &'a str, map: &'a HashMap<String, String>) -> Option<&'a str> {
    let mut cur = tex_ref;
    for _ in 0..12 {
        if let Some(var_name) = cur.strip_prefix('#') {
            cur = map.get(var_name)?.as_str();
        } else {
            return Some(cur);
        }
    }
    None
}

fn matches_variant_key(variant_key: &str, props: &[(&str, &str)]) -> bool {
    let trimmed = variant_key.trim();
    if trimmed.is_empty() || trimmed == "normal" {
        return true;
    }
    for cond in trimmed.split(',') {
        let Some((k, v)) = cond.split_once('=') else {
            return false;
        };
        let kt = k.trim();
        let vt = v.trim();
        if !props.iter().any(|&(pk, pv)| pk == kt && pv == vt) {
            return false;
        }
    }
    true
}

fn matches_multipart_when(when: &serde_json::Value, props: &[(&str, &str)]) -> bool {
    let Some(obj) = when.as_object() else {
        return true;
    };
    if let Some(or_arr) = obj.get("OR").and_then(|v| v.as_array()) {
        return or_arr.iter().any(|sub| matches_multipart_when(sub, props));
    }
    if let Some(and_arr) = obj.get("AND").and_then(|v| v.as_array()) {
        return and_arr.iter().all(|sub| matches_multipart_when(sub, props));
    }
    for (k, val_node) in obj {
        let actual = props
            .iter()
            .find(|&&(pk, _)| pk == k.as_str())
            .map(|&(_, pv)| pv)
            .unwrap_or("");
        let expected_str = match val_node {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Bool(b) => (if *b { "true" } else { "false" }).to_owned(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => return false,
        };
        if !expected_str.split('|').any(|alt| alt.trim() == actual) {
            return false;
        }
    }
    true
}

fn tint_source_for_block(bare_block: &str, tintindex: i32) -> TintSource {
    if bare_block == "water" {
        return TintSource::Water;
    }
    if tintindex < 0 {
        return TintSource::None;
    }
    if bare_block.ends_with("_leaves") || bare_block == "vine" {
        TintSource::Foliage
    } else {
        TintSource::Grass
    }
}

fn is_translucent_or_cutout_block(bare: &str) -> bool {
    bare == "glass"
        || bare.ends_with("_stained_glass")
        || bare == "ice"
        || bare == "water"
        || bare.ends_with("_leaves")
}

fn build_json_state_visual(
    state_id: u32,
    bare_block: &str,
    bs: &RawBlockStateFile,
    assets: &LocalMojangAssets,
    atlas: &BlockTextureAtlas,
    raw_cache: &mut HashMap<String, Option<RawBlockModel>>,
    resolved_cache: &mut HashMap<String, Option<ResolvedJsonModel>>,
) -> Option<StateVisual> {
    let mut prop_buf = [("", ""); 16];
    let prop_len = state_properties_buf(state_id, &mut prop_buf);
    let props = &prop_buf[..prop_len];

    let mut applied_list: Vec<AppliedModelRef> = Vec::new();
    if let Some(variants) = &bs.variants {
        for (vkey, selector) in variants {
            if matches_variant_key(vkey, props)
                && let Some(chosen) = selector.first_or_weighted()
            {
                applied_list.push(chosen.clone());
                break;
            }
        }
    } else if let Some(mp_cases) = &bs.multipart {
        for case in mp_cases {
            let matched = case
                .when
                .as_ref()
                .is_none_or(|w| matches_multipart_when(w, props));
            if matched && let Some(chosen) = case.apply.first_or_weighted() {
                applied_list.push(chosen.clone());
            }
        }
    }

    if applied_list.is_empty() {
        return None;
    }

    let mut quads: Vec<BakedModelQuad> = Vec::new();
    let mut single_unrotated_full_cube = applied_list.len() == 1;

    for app in &applied_list {
        let model = resolve_json_model(&app.model, assets, raw_cache, resolved_cache, 0)?;
        if model.elements.len() != 1 {
            single_unrotated_full_cube = false;
        }
        for elem in &model.elements {
            let is_exact_unit = elem.rotation.is_none()
                && app.x == 0
                && app.y == 0
                && (elem.from[0]).abs() < 1e-4
                && (elem.from[1]).abs() < 1e-4
                && (elem.from[2]).abs() < 1e-4
                && (elem.to[0] - 16.0).abs() < 1e-4
                && (elem.to[1] - 16.0).abs() < 1e-4
                && (elem.to[2] - 16.0).abs() < 1e-4
                && elem.faces.len() == 6;
            if !is_exact_unit {
                single_unrotated_full_cube = false;
            }
            bake_element_quads(
                elem,
                &model.textures,
                model.ambientocclusion,
                app.x,
                app.y,
                app.uvlock,
                bare_block,
                atlas,
                &mut quads,
            );
        }
    }

    if quads.is_empty() {
        return None;
    }

    if single_unrotated_full_cube && quads.len() == 6 {
        let mut faces = [FullCubeFace {
            tile_id: u16::from(LAYER_STONE),
            tint: TintSource::None,
        }; 6];
        let mut all_present = [false; 6];
        for q in &quads {
            if let Some(cf) = q.cull_face {
                faces[cf as usize] = FullCubeFace {
                    tile_id: q.tile_id,
                    tint: q.tint,
                };
                all_present[cf as usize] = true;
            }
        }
        if all_present.into_iter().all(|b| b) {
            return Some(StateVisual::FullCube {
                faces,
                opaque: !is_translucent_or_cutout_block(bare_block),
            });
        }
    }

    Some(StateVisual::CustomModel(Arc::new(quads)))
}

// ============================================================================
// 2. 3D Cuboid Baking, Element/Blockstate Rotations & UV Locking
// ============================================================================

fn parse_face_dir(name: &str) -> Option<FaceDir> {
    match name {
        "west" => Some(FaceDir::NegX),
        "east" => Some(FaceDir::PosX),
        "down" => Some(FaceDir::NegY),
        "up" => Some(FaceDir::PosY),
        "north" => Some(FaceDir::NegZ),
        "south" => Some(FaceDir::PosZ),
        _ => None,
    }
}

fn rotate_vec3_axis(
    p: [f32; 3],
    origin: [f32; 3],
    axis: &str,
    deg: f32,
    rescale: bool,
) -> [f32; 3] {
    let rad = deg.to_radians();
    let (s, c) = rad.sin_cos();
    let dx = p[0] - origin[0];
    let dy = p[1] - origin[1];
    let dz = p[2] - origin[2];
    let scale = if rescale && c.abs() > 0.1 {
        1.0 / c.abs()
    } else {
        1.0
    };
    match axis {
        "x" => [
            origin[0] + dx,
            origin[1] + (dy * c - dz * s) * scale,
            origin[2] + (dy * s + dz * c) * scale,
        ],
        "y" => [
            origin[0] + (dx * c + dz * s) * scale,
            origin[1] + dy,
            origin[2] + (-dx * s + dz * c) * scale,
        ],
        "z" => [
            origin[0] + (dx * c - dy * s) * scale,
            origin[1] + (dx * s + dy * c) * scale,
            origin[2] + dz,
        ],
        _ => p,
    }
}

/// Applies Vanilla blockstate `x` (`0/90/180/270`) then `y` (`0/90/180/270` clockwise from above)
/// around `[8.0, 8.0, 8.0]`.
fn rotate_blockstate_xy(mut p: [f32; 3], x_deg: i32, y_deg: i32) -> [f32; 3] {
    let xn = x_deg.rem_euclid(360);
    if xn != 0 {
        let dy = p[1] - 8.0;
        let dz = p[2] - 8.0;
        let (ny, nz) = match xn {
            90 => (dz, -dy),
            180 => (-dy, -dz),
            270 => (-dz, dy),
            _ => (dy, dz),
        };
        p[1] = 8.0 + ny;
        p[2] = 8.0 + nz;
    }
    let yn = y_deg.rem_euclid(360);
    if yn != 0 {
        let dx = p[0] - 8.0;
        let dz = p[2] - 8.0;
        // Clockwise when viewed from +Y: North (0, -1) -> East (+1, 0) -> South (0, +1) -> West (-1, 0)
        let (nx, nz) = match yn {
            90 => (-dz, dx),
            180 => (-dx, -dz),
            270 => (dz, -dx),
            _ => (dx, dz),
        };
        p[0] = 8.0 + nx;
        p[2] = 8.0 + nz;
    }
    p
}

fn rotate_face_dir(face: FaceDir, x_deg: i32, y_deg: i32) -> FaceDir {
    let o = face.offset();
    let v = [
        8.0 + o.0 as f32 * 8.0,
        8.0 + o.1 as f32 * 8.0,
        8.0 + o.2 as f32 * 8.0,
    ];
    let r = rotate_blockstate_xy(v, x_deg, y_deg);
    nearest_face_dir([r[0] - 8.0, r[1] - 8.0, r[2] - 8.0])
}

fn nearest_face_dir(n: [f32; 3]) -> FaceDir {
    let ax = n[0].abs();
    let ay = n[1].abs();
    let az = n[2].abs();
    if ax >= ay && ax >= az {
        if n[0] < 0.0 {
            FaceDir::NegX
        } else {
            FaceDir::PosX
        }
    } else if ay >= az {
        if n[1] < 0.0 {
            FaceDir::NegY
        } else {
            FaceDir::PosY
        }
    } else if n[2] < 0.0 {
        FaceDir::NegZ
    } else {
        FaceDir::PosZ
    }
}

fn raw_cuboid_face_corners_and_default_uv(
    face: FaceDir,
    from: [f32; 3],
    to: [f32; 3],
) -> ([[f32; 3]; 4], [f32; 4]) {
    let [x0, y0, z0] = from;
    let [x1, y1, z1] = to;
    match face {
        FaceDir::NegX => (
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [z0, 16.0 - y1, z1, 16.0 - y0],
        ),
        FaceDir::PosX => (
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [16.0 - z1, 16.0 - y1, 16.0 - z0, 16.0 - y0],
        ),
        FaceDir::NegY => (
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [x0, 16.0 - z1, x1, 16.0 - z0],
        ),
        FaceDir::PosY => (
            [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
            [x0, z0, x1, z1],
        ),
        FaceDir::NegZ => (
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [16.0 - x1, 16.0 - y1, 16.0 - x0, 16.0 - y0],
        ),
        FaceDir::PosZ => (
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [x0, 16.0 - y1, x1, 16.0 - y0],
        ),
    }
}

fn quad_uvs_with_rotation(uv_rect: [f32; 4], rot_deg: i32) -> [[f32; 2]; 4] {
    let [u0, v0, u1, v1] = uv_rect;
    // Base order matching [BL, BR, TR, TL]:
    let base = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    let steps = (rot_deg.rem_euclid(360) / 90) as usize;
    [
        base[steps & 3],
        base[(steps + 1) & 3],
        base[(steps + 2) & 3],
        base[(steps + 3) & 3],
    ]
}

#[allow(clippy::too_many_arguments)]
fn bake_element_quads(
    elem: &RawModelElement,
    textures: &HashMap<String, String>,
    ambient_occlusion: bool,
    bs_x: i32,
    bs_y: i32,
    uvlock: bool,
    bare_block: &str,
    atlas: &BlockTextureAtlas,
    out_quads: &mut Vec<BakedModelQuad>,
) {
    for (face_key, fspec) in &elem.faces {
        let Some(local_face) = parse_face_dir(face_key) else {
            continue;
        };
        let tex_resolved = resolve_texture_var(&fspec.texture, textures);
        let tile_id = tex_resolved
            .and_then(|t| atlas.tile_for_texture(t))
            .unwrap_or(u16::from(LAYER_TINTED_SOLID));
        let tint = if tile_id == u16::from(LAYER_TINTED_SOLID) && fspec.tintindex < 0 {
            let sid = generated_blocks::default_state_by_name(bare_block).unwrap_or(1);
            TintSource::Fixed(procedural_block_color(sid, local_face == FaceDir::PosY))
        } else {
            tint_source_for_block(bare_block, fspec.tintindex)
        };

        let (mut corners, default_uv) =
            raw_cuboid_face_corners_and_default_uv(local_face, elem.from, elem.to);
        if let Some(rot) = &elem.rotation {
            for c in &mut corners {
                *c = rotate_vec3_axis(*c, rot.origin, &rot.axis, rot.angle, rot.rescale);
            }
        }
        for c in &mut corners {
            *c = rotate_blockstate_xy(*c, bs_x, bs_y);
        }

        let e1 = [
            corners[1][0] - corners[0][0],
            corners[1][1] - corners[0][1],
            corners[1][2] - corners[0][2],
        ];
        let e2 = [
            corners[2][0] - corners[0][0],
            corners[2][1] - corners[0][1],
            corners[2][2] - corners[0][2],
        ];
        let nx = e1[1] * e2[2] - e1[2] * e2[1];
        let ny = e1[2] * e2[0] - e1[0] * e2[2];
        let nz = e1[0] * e2[1] - e1[1] * e2[0];
        let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
        let normal = [nx / nlen, ny / nlen, nz / nlen];

        let mut uv_rot = fspec.rotation;
        if uvlock && matches!(local_face, FaceDir::PosY | FaceDir::NegY) {
            uv_rot -= bs_y;
        }
        let uvs = quad_uvs_with_rotation(fspec.uv.unwrap_or(default_uv), uv_rot);
        let cull_face = fspec
            .cullface
            .as_deref()
            .and_then(parse_face_dir)
            .map(|cf| rotate_face_dir(cf, bs_x, bs_y));
        let sample_face = nearest_face_dir(normal);
        let shade_code = shade_code_from_normal(normal, elem.shade);

        let scaled_positions = corners.map(|p| [p[0] / 16.0, p[1] / 16.0, p[2] / 16.0]);
        out_quads.push(BakedModelQuad {
            positions: scaled_positions,
            uvs,
            normal,
            cull_face,
            sample_face,
            tile_id,
            tint,
            shade_code,
            ambient_occlusion,
        });
    }
}

// ============================================================================
// 3. Clean-Room Procedural Non-Cube & Full-Cube Geometry (CI / Assetless Mode)
// ============================================================================

fn push_proc_box(
    quads: &mut Vec<BakedModelQuad>,
    from: [f32; 3],
    to: [f32; 3],
    tile_top: u16,
    tile_side: u16,
    tint: TintSource,
    shaded: bool,
) {
    for face in FaceDir::ALL {
        let (corners, default_uv) = raw_cuboid_face_corners_and_default_uv(face, from, to);
        let (dx, dy, dz) = face.offset();
        let normal = [dx as f32, dy as f32, dz as f32];
        let on_boundary = match face {
            FaceDir::NegX => from[0].abs() < 1e-4,
            FaceDir::PosX => (to[0] - 16.0).abs() < 1e-4,
            FaceDir::NegY => from[1].abs() < 1e-4,
            FaceDir::PosY => (to[1] - 16.0).abs() < 1e-4,
            FaceDir::NegZ => from[2].abs() < 1e-4,
            FaceDir::PosZ => (to[2] - 16.0).abs() < 1e-4,
        };
        let full_face = match face {
            FaceDir::NegX | FaceDir::PosX => {
                from[1] <= 0.01 && to[1] >= 15.99 && from[2] <= 0.01 && to[2] >= 15.99
            }
            FaceDir::NegY | FaceDir::PosY => {
                from[0] <= 0.01 && to[0] >= 15.99 && from[2] <= 0.01 && to[2] >= 15.99
            }
            FaceDir::NegZ | FaceDir::PosZ => {
                from[0] <= 0.01 && to[0] >= 15.99 && from[1] <= 0.01 && to[1] >= 15.99
            }
        };
        let tile_id = if matches!(face, FaceDir::PosY | FaceDir::NegY) {
            tile_top
        } else {
            tile_side
        };
        quads.push(BakedModelQuad {
            positions: corners.map(|p| [p[0] / 16.0, p[1] / 16.0, p[2] / 16.0]),
            uvs: quad_uvs_with_rotation(default_uv, 0),
            normal,
            cull_face: (on_boundary && full_face).then_some(face),
            sample_face: face,
            tile_id,
            tint,
            shade_code: shade_code_from_normal(normal, shaded),
            ambient_occlusion: shaded,
        });
    }
}

fn rotate_box_y_quads(quads: &mut [BakedModelQuad], y_deg: i32) {
    if y_deg.rem_euclid(360) == 0 {
        return;
    }
    for q in quads {
        for p in &mut q.positions {
            let px = [p[0] * 16.0, p[1] * 16.0, p[2] * 16.0];
            let r = rotate_blockstate_xy(px, 0, y_deg);
            *p = [r[0] / 16.0, r[1] / 16.0, r[2] / 16.0];
        }
        let n_pt = rotate_blockstate_xy(
            [
                8.0 + q.normal[0] * 8.0,
                8.0 + q.normal[1] * 8.0,
                8.0 + q.normal[2] * 8.0,
            ],
            0,
            y_deg,
        );
        q.normal = [
            (n_pt[0] - 8.0) / 8.0,
            (n_pt[1] - 8.0) / 8.0,
            (n_pt[2] - 8.0) / 8.0,
        ];
        q.sample_face = nearest_face_dir(q.normal);
        q.cull_face = q.cull_face.map(|cf| rotate_face_dir(cf, 0, y_deg));
        q.shade_code = shade_code_from_normal(q.normal, q.ambient_occlusion);
    }
}

fn facing_y_deg_from_north(facing: &str) -> i32 {
    match facing {
        "east" => 90,
        "south" => 180,
        "west" => 270,
        _ => 0,
    }
}

fn base_material_for_noncube(
    state_id: u32,
    bare: &str,
    cmaps: &BiomeColormaps,
) -> (u16, u16, TintSource) {
    if bare.starts_with("oak_") || bare == "ladder" || bare == "chest" || bare == "trapped_chest" {
        return (
            u16::from(LAYER_OAK_PLANKS),
            u16::from(LAYER_OAK_PLANKS),
            TintSource::None,
        );
    }
    if bare.starts_with("cobblestone_") {
        return (
            u16::from(LAYER_COBBLESTONE),
            u16::from(LAYER_COBBLESTONE),
            TintSource::None,
        );
    }
    if bare.starts_with("stone_") {
        return (
            u16::from(LAYER_STONE),
            u16::from(LAYER_STONE),
            TintSource::None,
        );
    }
    if bare.starts_with("sandstone_") {
        return (
            u16::from(LAYER_SAND),
            u16::from(LAYER_SAND),
            TintSource::None,
        );
    }
    if bare == "glass_pane" {
        return (
            u16::from(LAYER_GLASS),
            u16::from(LAYER_GLASS),
            TintSource::None,
        );
    }
    let (tile_top, rgba_top) = block_face_material_biome(state_id, true, false, 41, cmaps);
    let (tile_side, _) = block_face_material_biome(state_id, false, false, 41, cmaps);
    let tint = if tile_top == u16::from(LAYER_TINTED_SOLID) {
        TintSource::Fixed(rgba_top)
    } else {
        TintSource::None
    };
    (tile_top, tile_side, tint)
}

fn build_procedural_state_visual(state_id: u32, bare: &str, cmaps: &BiomeColormaps) -> StateVisual {
    if is_air_state(state_id) {
        return StateVisual::Air;
    }

    let (tile_top, tile_side, tint) = base_material_for_noncube(state_id, bare, cmaps);

    // 1. Slabs (`bottom`, `top`, `double`)
    if bare.ends_with("_slab") {
        match state_property(state_id, "type").unwrap_or("bottom") {
            "double" => {} // FullCube below!
            "top" => {
                let mut q = Vec::with_capacity(6);
                push_proc_box(
                    &mut q,
                    [0.0, 8.0, 0.0],
                    [16.0, 16.0, 16.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
                return StateVisual::CustomModel(Arc::new(q));
            }
            _ => {
                let mut q = Vec::with_capacity(6);
                push_proc_box(
                    &mut q,
                    [0.0, 0.0, 0.0],
                    [16.0, 8.0, 16.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
                return StateVisual::CustomModel(Arc::new(q));
            }
        }
    }

    // 2. Stairs (`straight`, `inner_left`, `inner_right`, `outer_left`, `outer_right`)
    if bare.ends_with("_stairs") {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let half = state_property(state_id, "half").unwrap_or("bottom");
        let shape = state_property(state_id, "shape").unwrap_or("straight");
        let (base_y0, base_y1, step_y0, step_y1) = if half == "top" {
            (8.0, 16.0, 0.0, 8.0)
        } else {
            (0.0, 8.0, 8.0, 16.0)
        };
        let mut q = Vec::with_capacity(18);
        // Base slab across entire footprint
        push_proc_box(
            &mut q,
            [0.0, base_y0, 0.0],
            [16.0, base_y1, 16.0],
            tile_top,
            tile_side,
            tint,
            true,
        );
        // Canonical North-ascending step (`z = 0..8` is the raised back!)
        match shape {
            "outer_left" => {
                push_proc_box(
                    &mut q,
                    [0.0, step_y0, 0.0],
                    [8.0, step_y1, 8.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
            "outer_right" => {
                push_proc_box(
                    &mut q,
                    [8.0, step_y0, 0.0],
                    [16.0, step_y1, 8.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
            "inner_left" => {
                push_proc_box(
                    &mut q,
                    [0.0, step_y0, 0.0],
                    [16.0, step_y1, 8.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
                push_proc_box(
                    &mut q,
                    [0.0, step_y0, 8.0],
                    [8.0, step_y1, 16.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
            "inner_right" => {
                push_proc_box(
                    &mut q,
                    [0.0, step_y0, 0.0],
                    [16.0, step_y1, 8.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
                push_proc_box(
                    &mut q,
                    [8.0, step_y0, 8.0],
                    [16.0, step_y1, 16.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
            _ => {
                push_proc_box(
                    &mut q,
                    [0.0, step_y0, 0.0],
                    [16.0, step_y1, 8.0],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
        }
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 3. Fences (`*_fence`)
    if bare.ends_with("_fence") {
        let mut q = Vec::new();
        push_proc_box(
            &mut q,
            [6.0, 0.0, 6.0],
            [10.0, 16.0, 10.0],
            tile_top,
            tile_side,
            tint,
            true,
        );
        for (prop, from, to) in [
            ("north", [7.0, 0.0, 0.0], [9.0, 0.0, 6.0]),
            ("south", [7.0, 0.0, 10.0], [9.0, 0.0, 16.0]),
            ("west", [0.0, 0.0, 7.0], [6.0, 0.0, 9.0]),
            ("east", [10.0, 0.0, 7.0], [16.0, 0.0, 9.0]),
        ] {
            if state_property(state_id, prop) == Some("true") {
                push_proc_box(
                    &mut q,
                    [from[0], 12.0, from[2]],
                    [to[0], 15.0, to[2]],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
                push_proc_box(
                    &mut q,
                    [from[0], 6.0, from[2]],
                    [to[0], 9.0, to[2]],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                );
            }
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 4. Walls (`*_wall`)
    if bare.ends_with("_wall") {
        let mut q = Vec::new();
        if state_property(state_id, "up") != Some("false") {
            push_proc_box(
                &mut q,
                [4.0, 0.0, 4.0],
                [12.0, 16.0, 12.0],
                tile_top,
                tile_side,
                tint,
                true,
            );
        }
        for (prop, x0, z0, x1, z1) in [
            ("north", 5.0, 0.0, 11.0, 8.0),
            ("south", 5.0, 8.0, 11.0, 16.0),
            ("west", 0.0, 5.0, 8.0, 11.0),
            ("east", 8.0, 5.0, 16.0, 11.0),
        ] {
            match state_property(state_id, prop).unwrap_or("none") {
                "tall" => push_proc_box(
                    &mut q,
                    [x0, 0.0, z0],
                    [x1, 16.0, z1],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                ),
                "low" => push_proc_box(
                    &mut q,
                    [x0, 0.0, z0],
                    [x1, 14.0, z1],
                    tile_top,
                    tile_side,
                    tint,
                    true,
                ),
                _ => {}
            }
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 5. Glass Panes & Iron Bars
    if bare == "iron_bars" || bare == "glass_pane" || bare.ends_with("_stained_glass_pane") {
        let mut q = Vec::new();
        push_proc_box(
            &mut q,
            [7.0, 0.0, 7.0],
            [9.0, 16.0, 9.0],
            tile_top,
            tile_side,
            tint,
            true,
        );
        for (prop, from, to) in [
            ("north", [7.0, 0.0, 0.0], [9.0, 16.0, 7.0]),
            ("south", [7.0, 0.0, 9.0], [9.0, 16.0, 16.0]),
            ("west", [0.0, 0.0, 7.0], [7.0, 16.0, 9.0]),
            ("east", [9.0, 0.0, 7.0], [16.0, 16.0, 9.0]),
        ] {
            if state_property(state_id, prop) == Some("true") {
                push_proc_box(&mut q, from, to, tile_top, tile_side, tint, true);
            }
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 6. Doors (`*_door`)
    if bare.ends_with("_door") && !bare.ends_with("_trapdoor") {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let half = state_property(state_id, "half").unwrap_or("lower");
        let hinge = state_property(state_id, "hinge").unwrap_or("left");
        let open = state_property(state_id, "open") == Some("true");
        let door_tile = if bare == "oak_door" {
            if half == "upper" {
                u16::from(LAYER_OAK_DOOR_TOP)
            } else {
                u16::from(LAYER_OAK_DOOR_BOTTOM)
            }
        } else {
            tile_side
        };
        let door_tint = if door_tile == u16::from(LAYER_TINTED_SOLID) {
            tint
        } else {
            TintSource::None
        };
        let mut q = Vec::with_capacity(6);
        // Closed North-facing door sits at south side of cell (`z = 13..16`) or north (`z = 0..3`);
        // Vanilla North-facing closed door sits at `z = 13..16` (flush with hinge edge)!
        push_proc_box(
            &mut q,
            [0.0, 0.0, 13.0],
            [16.0, 16.0, 16.0],
            door_tile,
            door_tile,
            door_tint,
            true,
        );
        let mut rot = facing_y_deg_from_north(facing);
        if open {
            rot += if hinge == "left" { 90 } else { -90 };
        }
        rotate_box_y_quads(&mut q, rot);
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 7. Trapdoors (`*_trapdoor`)
    if bare.ends_with("_trapdoor") {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let half = state_property(state_id, "half").unwrap_or("bottom");
        let open = state_property(state_id, "open") == Some("true");
        let mut q = Vec::with_capacity(6);
        if open {
            push_proc_box(
                &mut q,
                [0.0, 0.0, 13.0],
                [16.0, 16.0, 16.0],
                tile_top,
                tile_side,
                tint,
                true,
            );
            rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        } else if half == "top" {
            push_proc_box(
                &mut q,
                [0.0, 13.0, 0.0],
                [16.0, 16.0, 16.0],
                tile_top,
                tile_side,
                tint,
                true,
            );
        } else {
            push_proc_box(
                &mut q,
                [0.0, 0.0, 0.0],
                [16.0, 3.0, 16.0],
                tile_top,
                tile_side,
                tint,
                true,
            );
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 8. Torches & Wall Torches
    if matches!(bare, "torch" | "soul_torch" | "redstone_torch") {
        let mut q = Vec::with_capacity(6);
        push_proc_box(
            &mut q,
            [7.0, 0.0, 7.0],
            [9.0, 10.0, 9.0],
            u16::from(LAYER_TORCH),
            u16::from(LAYER_TORCH),
            TintSource::None,
            false,
        );
        return StateVisual::CustomModel(Arc::new(q));
    }
    if matches!(
        bare,
        "wall_torch" | "soul_wall_torch" | "redstone_wall_torch"
    ) {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let mut q = Vec::with_capacity(6);
        // Attached to South wall (`z = 12..16`) when facing North
        push_proc_box(
            &mut q,
            [7.0, 3.5, 11.0],
            [9.0, 13.5, 15.5],
            u16::from(LAYER_TORCH),
            u16::from(LAYER_TORCH),
            TintSource::None,
            false,
        );
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 9. Lanterns (`lantern`, `soul_lantern`)
    if matches!(bare, "lantern" | "soul_lantern") {
        let hanging = state_property(state_id, "hanging") == Some("true");
        let y_off = if hanging { 1.0 } else { 0.0 };
        let mut q = Vec::with_capacity(18);
        push_proc_box(
            &mut q,
            [5.0, y_off, 5.0],
            [11.0, y_off + 7.0, 11.0],
            u16::from(LAYER_LANTERN),
            u16::from(LAYER_LANTERN),
            TintSource::None,
            false,
        );
        push_proc_box(
            &mut q,
            [6.0, y_off + 7.0, 6.0],
            [10.0, y_off + 9.0, 10.0],
            u16::from(LAYER_LANTERN),
            u16::from(LAYER_LANTERN),
            TintSource::None,
            true,
        );
        if hanging {
            push_proc_box(
                &mut q,
                [7.0, 10.0, 7.0],
                [9.0, 16.0, 9.0],
                u16::from(LAYER_STONE),
                u16::from(LAYER_STONE),
                TintSource::None,
                true,
            );
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 10. Chests (`chest`, `trapped_chest` — `14x14x14` box, seamless across paired double chests!)
    if matches!(bare, "chest" | "trapped_chest") {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let ctype = state_property(state_id, "type").unwrap_or("single");
        let (x0, x1) = match ctype {
            "left" => (1.0, 16.0),
            "right" => (0.0, 15.0),
            _ => (1.0, 15.0),
        };
        let mut q = Vec::with_capacity(6);
        push_proc_box(
            &mut q,
            [x0, 0.0, 1.0],
            [x1, 14.0, 15.0],
            u16::from(LAYER_OAK_PLANKS),
            u16::from(LAYER_CHEST_FRONT),
            TintSource::None,
            true,
        );
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 11. Beds (`*_bed` — mattress + corner legs!)
    if bare.ends_with("_bed") {
        let bed_tile = if bare == "red_bed" {
            u16::from(LAYER_RED_WOOL)
        } else {
            tile_top
        };
        let mut q = Vec::with_capacity(30);
        push_proc_box(
            &mut q,
            [0.0, 3.0, 0.0],
            [16.0, 9.0, 16.0],
            bed_tile,
            bed_tile,
            tint,
            true,
        );
        for (lx, lz) in [(0.0, 0.0), (13.0, 0.0), (0.0, 13.0), (13.0, 13.0)] {
            push_proc_box(
                &mut q,
                [lx, 0.0, lz],
                [lx + 3.0, 3.0, lz + 3.0],
                u16::from(LAYER_OAK_PLANKS),
                u16::from(LAYER_OAK_PLANKS),
                TintSource::None,
                true,
            );
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12. Ladders (`ladder`) & Fire (`fire`, `soul_fire`)
    if bare == "fire" || bare == "soul_fire" {
        let f_tint = if bare == "soul_fire" {
            TintSource::Fixed([108, 224, 236, 245])
        } else {
            TintSource::None
        };
        let mut q = Vec::with_capacity(12);
        push_proc_box(
            &mut q,
            [1.5, 0.0, 7.6],
            [14.5, 16.0, 8.4],
            u16::from(LAYER_FIRE),
            u16::from(LAYER_FIRE),
            f_tint,
            false,
        );
        push_proc_box(
            &mut q,
            [7.6, 0.0, 1.5],
            [8.4, 16.0, 14.5],
            u16::from(LAYER_FIRE),
            u16::from(LAYER_FIRE),
            f_tint,
            false,
        );
        return StateVisual::CustomModel(Arc::new(q));
    }
    if bare == "ladder" {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let mut q = Vec::with_capacity(6);
        push_proc_box(
            &mut q,
            [0.0, 0.0, 14.5],
            [16.0, 16.0, 16.0],
            u16::from(LAYER_OAK_PLANKS),
            u16::from(LAYER_OAK_PLANKS),
            TintSource::None,
            true,
        );
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12a. Phase 20 Rails (rail, powered_rail, detector_rail, activator_rail)
    if matches!(
        bare,
        "rail" | "powered_rail" | "detector_rail" | "activator_rail"
    ) {
        let shape = state_property(state_id, "shape").unwrap_or("north_south");
        let powered = state_property(state_id, "powered") == Some("true");
        let metal_tint = match bare {
            "powered_rail" => {
                if powered {
                    TintSource::Fixed([255, 200, 72, 255])
                } else {
                    TintSource::Fixed([210, 152, 74, 255])
                }
            }
            "detector_rail" => TintSource::Fixed([188, 194, 202, 255]),
            "activator_rail" => TintSource::Fixed([185, 188, 194, 255]),
            _ => TintSource::Fixed([196, 204, 214, 255]),
        };
        let mut q = Vec::with_capacity(48);
        let is_ascending = matches!(
            shape,
            "ascending_north" | "ascending_south" | "ascending_east" | "ascending_west"
        );
        if is_ascending {
            for step in 0..4usize {
                let z0 = 12.0 - (step as f32) * 4.0;
                let y0 = (step as f32) * 4.0;
                push_proc_box(
                    &mut q,
                    [1.5, y0, z0 + 1.0],
                    [14.5, y0 + 0.8, z0 + 3.0],
                    u16::from(LAYER_OAK_PLANKS),
                    u16::from(LAYER_OAK_PLANKS),
                    TintSource::Fixed([162, 118, 70, 255]),
                    false,
                );
                for &rx in &[2.0f32, 12.0f32] {
                    push_proc_box(
                        &mut q,
                        [rx, y0 + 0.6, z0],
                        [rx + 2.0, y0 + 4.4, z0 + 4.0],
                        u16::from(LAYER_STONE),
                        u16::from(LAYER_STONE),
                        metal_tint,
                        false,
                    );
                }
            }
            let rot = match shape {
                "ascending_south" => 180,
                "ascending_east" => 90,
                "ascending_west" => -90,
                _ => 0,
            };
            rotate_box_y_quads(&mut q, rot);
        } else if matches!(
            shape,
            "north_east" | "north_west" | "south_east" | "south_west"
        ) {
            for &z0 in &[9.0f32, 13.0f32] {
                push_proc_box(
                    &mut q,
                    [2.0, 0.0, z0],
                    [14.0, 0.7, z0 + 2.0],
                    u16::from(LAYER_OAK_PLANKS),
                    u16::from(LAYER_OAK_PLANKS),
                    TintSource::Fixed([162, 118, 70, 255]),
                    false,
                );
            }
            push_proc_box(
                &mut q,
                [2.0, 0.5, 11.0],
                [4.0, 1.35, 16.0],
                u16::from(LAYER_STONE),
                u16::from(LAYER_STONE),
                metal_tint,
                false,
            );
            push_proc_box(
                &mut q,
                [12.0, 0.5, 12.0],
                [16.0, 1.35, 16.0],
                u16::from(LAYER_STONE),
                u16::from(LAYER_STONE),
                metal_tint,
                false,
            );
            push_proc_box(
                &mut q,
                [11.0, 0.5, 2.0],
                [16.0, 1.35, 4.0],
                u16::from(LAYER_STONE),
                u16::from(LAYER_STONE),
                metal_tint,
                false,
            );
            push_proc_box(
                &mut q,
                [3.0, 0.5, 3.0],
                [12.0, 1.35, 5.0],
                u16::from(LAYER_STONE),
                u16::from(LAYER_STONE),
                metal_tint,
                false,
            );
            let rot = match shape {
                "south_west" => -90,
                "north_west" => 180,
                "north_east" => 90,
                _ => 0,
            };
            rotate_box_y_quads(&mut q, rot);
        } else {
            for &z0 in &[1.0f32, 5.0, 9.0, 13.0] {
                push_proc_box(
                    &mut q,
                    [1.0, 0.0, z0],
                    [15.0, 0.7, z0 + 2.0],
                    u16::from(LAYER_OAK_PLANKS),
                    u16::from(LAYER_OAK_PLANKS),
                    TintSource::Fixed([162, 118, 70, 255]),
                    false,
                );
            }
            for &rx in &[2.0f32, 12.0f32] {
                push_proc_box(
                    &mut q,
                    [rx, 0.5, 0.0],
                    [rx + 2.0, 1.35, 16.0],
                    u16::from(LAYER_STONE),
                    u16::from(LAYER_STONE),
                    metal_tint,
                    false,
                );
            }
            if bare == "powered_rail" || bare == "activator_rail" {
                let red_tint = if powered {
                    TintSource::Fixed([255, 52, 42, 255])
                } else {
                    TintSource::Fixed([118, 34, 34, 255])
                };
                push_proc_box(
                    &mut q,
                    [7.0, 0.4, 2.0],
                    [9.0, 1.2, 14.0],
                    u16::from(LAYER_STONE),
                    u16::from(LAYER_STONE),
                    red_tint,
                    false,
                );
            } else if bare == "detector_rail" {
                let plate_tint = if powered {
                    TintSource::Fixed([240, 56, 48, 255])
                } else {
                    TintSource::Fixed([122, 122, 128, 255])
                };
                push_proc_box(
                    &mut q,
                    [5.0, 0.6, 5.0],
                    [11.0, 1.45, 11.0],
                    u16::from(LAYER_STONE),
                    u16::from(LAYER_STONE),
                    plate_tint,
                    false,
                );
            }
            if shape == "east_west" {
                rotate_box_y_quads(&mut q, 90);
            }
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12b. Phase 18 Crop Growth Stage Models (`wheat`, `carrots`, `potatoes` 0..=7, `beetroots` 0..=3)
    if matches!(bare, "wheat" | "carrots" | "potatoes" | "beetroots") {
        let max_age = if bare == "beetroots" { 3.0f32 } else { 7.0f32 };
        let age = state_property(state_id, "age")
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0) as f32;
        let t = (age / max_age).clamp(0.0, 1.0);
        let h = 2.5 + t * 12.5;
        let tint = match bare {
            "wheat" => {
                // Bright sprout green -> lush green -> golden ripe wheat at age 7
                let r = (74.0 + t * 158.0) as u8;
                let g = (168.0 + t * 24.0) as u8;
                let b = (42.0 + t * 16.0) as u8;
                TintSource::Fixed([r, g, b, 255])
            }
            "carrots" => {
                let r = (58.0 + t * 155.0) as u8;
                let g = (165.0 - t * 35.0) as u8;
                let b = (44.0 - t * 10.0) as u8;
                TintSource::Fixed([r, g, b, 255])
            }
            "potatoes" => {
                let r = (66.0 + t * 128.0) as u8;
                let g = (162.0 + t * 6.0) as u8;
                let b = (52.0 + t * 22.0) as u8;
                TintSource::Fixed([r, g, b, 255])
            }
            _ => {
                // Beetroots: green sprouts -> deep crimson-red leaves at age 3
                let r = (78.0 + t * 116.0) as u8;
                let g = (158.0 - t * 102.0) as u8;
                let b = (56.0 - t * 6.0) as u8;
                TintSource::Fixed([r, g, b, 255])
            }
        };
        let mut q = Vec::with_capacity(24);
        // Classic Minecraft 4-panel `#` crop silhouette
        for &z in &[3.6f32, 11.6f32] {
            push_proc_box(
                &mut q,
                [1.0, 0.0, z],
                [15.0, h, z + 0.8],
                u16::from(LAYER_TINTED_SOLID),
                u16::from(LAYER_TINTED_SOLID),
                tint,
                false,
            );
        }
        for &x in &[3.6f32, 11.6f32] {
            push_proc_box(
                &mut q,
                [x, 0.0, 1.0],
                [x + 0.8, h, 15.0],
                u16::from(LAYER_TINTED_SOLID),
                u16::from(LAYER_TINTED_SOLID),
                tint,
                false,
            );
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12c. Farmland (`15/16`-tall tilled soil darkening with `moisture = 0..=7`)
    if bare == "farmland" {
        let moist = state_property(state_id, "moisture")
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        let top_tint = if moist >= 7 {
            TintSource::Fixed([78, 48, 28, 255])
        } else if moist > 0 {
            TintSource::Fixed([108, 70, 40, 255])
        } else {
            TintSource::Fixed([145, 102, 62, 255])
        };
        let mut q = Vec::with_capacity(6);
        push_proc_box(
            &mut q,
            [0.0, 0.0, 0.0],
            [16.0, 15.0, 16.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_DIRT),
            top_tint,
            true,
        );
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12c2. Brewing Stand (stone foot, golden Blaze Rod central pillar, and 3 diagonal bottle holders)
    if bare == "brewing_stand" {
        let mut q = Vec::with_capacity(24);
        // Stone base feet
        push_proc_box(
            &mut q,
            [1.0, 0.0, 1.0],
            [15.0, 2.0, 15.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            TintSource::Fixed([108, 108, 114, 255]),
            true,
        );
        // Central blaze rod stand
        push_proc_box(
            &mut q,
            [7.0, 2.0, 7.0],
            [9.0, 14.0, 9.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            TintSource::Fixed([242, 184, 48, 255]),
            true,
        );
        // 3 radial bottle arms
        for (x0, z0, x1, z1) in [
            (2.0f32, 7.0f32, 7.0f32, 9.0f32),
            (9.0, 4.0, 14.0, 6.0),
            (9.0, 10.0, 14.0, 12.0),
        ] {
            push_proc_box(
                &mut q,
                [x0, 9.5, z0],
                [x1, 11.5, z1],
                u16::from(LAYER_TINTED_SOLID),
                u16::from(LAYER_TINTED_SOLID),
                TintSource::Fixed([218, 146, 36, 255]),
                true,
            );
        }
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12d. Enchanting Table (`12/16`-tall obsidian slab + crimson top cloth + turquoise diamond accents)
    if bare == "enchanting_table" {
        let mut q = Vec::with_capacity(18);
        push_proc_box(
            &mut q,
            [0.0, 0.0, 0.0],
            [16.0, 12.0, 16.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            TintSource::Fixed([32, 22, 48, 255]),
            true,
        );
        push_proc_box(
            &mut q,
            [1.0, 12.0, 1.0],
            [15.0, 12.6, 15.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            TintSource::Fixed([170, 32, 42, 255]),
            true,
        );
        push_proc_box(
            &mut q,
            [5.0, 13.5, 5.5],
            [11.0, 15.2, 10.5],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            TintSource::Fixed([210, 178, 92, 255]),
            true,
        );
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12e. Anvil (`anvil`, `chipped_anvil`, `damaged_anvil`) stepped iron silhouette
    if matches!(bare, "anvil" | "chipped_anvil" | "damaged_anvil") {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let iron_tint = match bare {
            "damaged_anvil" => TintSource::Fixed([62, 62, 66, 255]),
            "chipped_anvil" => TintSource::Fixed([74, 74, 78, 255]),
            _ => TintSource::Fixed([86, 86, 92, 255]),
        };
        let mut q = Vec::with_capacity(24);
        // Base foot
        push_proc_box(
            &mut q,
            [2.0, 0.0, 2.0],
            [14.0, 4.0, 14.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            iron_tint,
            true,
        );
        // Step plate
        push_proc_box(
            &mut q,
            [3.0, 4.0, 4.0],
            [13.0, 5.0, 12.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            iron_tint,
            true,
        );
        // Narrow waist
        push_proc_box(
            &mut q,
            [4.0, 5.0, 6.0],
            [12.0, 10.0, 10.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            iron_tint,
            true,
        );
        // Wide hammering top
        push_proc_box(
            &mut q,
            [0.0, 10.0, 3.0],
            [16.0, 16.0, 13.0],
            u16::from(LAYER_TINTED_SOLID),
            u16::from(LAYER_TINTED_SOLID),
            iron_tint,
            true,
        );
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 12f. Grindstone (stone grinding wheel + oak support legs)
    if bare == "grindstone" {
        let facing = state_property(state_id, "facing").unwrap_or("north");
        let mut q = Vec::with_capacity(18);
        // Stone wheel
        push_proc_box(
            &mut q,
            [4.0, 4.0, 2.0],
            [12.0, 16.0, 14.0],
            u16::from(LAYER_STONE),
            u16::from(LAYER_STONE),
            TintSource::None,
            true,
        );
        // Left & right oak legs
        push_proc_box(
            &mut q,
            [2.0, 0.0, 6.0],
            [4.0, 11.0, 10.0],
            u16::from(LAYER_OAK_PLANKS),
            u16::from(LAYER_OAK_PLANKS),
            TintSource::None,
            true,
        );
        push_proc_box(
            &mut q,
            [12.0, 0.0, 6.0],
            [14.0, 11.0, 10.0],
            u16::from(LAYER_OAK_PLANKS),
            u16::from(LAYER_OAK_PLANKS),
            TintSource::None,
            true,
        );
        rotate_box_y_quads(&mut q, facing_y_deg_from_north(facing));
        return StateVisual::CustomModel(Arc::new(q));
    }

    // 13. Full-Cube Blocks (including `axis = x | y | z` logs & biome-tinted grass/leaves/water!)
    let axis = state_property(state_id, "axis").unwrap_or("y");
    let mut faces = [FullCubeFace {
        tile_id: u16::from(LAYER_STONE),
        tint: TintSource::None,
    }; 6];

    for face in FaceDir::ALL {
        let is_log_end = match axis {
            "x" => matches!(face, FaceDir::NegX | FaceDir::PosX),
            "z" => matches!(face, FaceDir::NegZ | FaceDir::PosZ),
            _ => matches!(face, FaceDir::NegY | FaceDir::PosY),
        };
        let is_top = face == FaceDir::PosY;
        let is_bottom = face == FaceDir::NegY;

        let (tid, f_tint) = match bare {
            "grass_block" => {
                if is_top {
                    (u16::from(LAYER_GRASS_TOP), TintSource::Grass)
                } else if is_bottom {
                    (u16::from(LAYER_DIRT), TintSource::None)
                } else {
                    (u16::from(LAYER_GRASS_SIDE), TintSource::None)
                }
            }
            "oak_log" => {
                if is_log_end {
                    (u16::from(LAYER_OAK_LOG_TOP), TintSource::None)
                } else {
                    (u16::from(LAYER_OAK_LOG_SIDE), TintSource::None)
                }
            }
            s if s.ends_with("_leaves") => (u16::from(LAYER_OAK_LEAVES), TintSource::Foliage),
            "water" => (u16::from(LAYER_WATER), TintSource::Water),
            "lava" => (u16::from(LAYER_LAVA), TintSource::None),
            "dirt" | "coarse_dirt" => (u16::from(LAYER_DIRT), TintSource::None),
            "stone" | "andesite" => (u16::from(LAYER_STONE), TintSource::None),
            "cobblestone" => (u16::from(LAYER_COBBLESTONE), TintSource::None),
            "oak_planks" => (u16::from(LAYER_OAK_PLANKS), TintSource::None),
            "sand" => (u16::from(LAYER_SAND), TintSource::None),
            "glass" => (u16::from(LAYER_GLASS), TintSource::None),
            "glowstone" => (u16::from(LAYER_GLOWSTONE), TintSource::None),
            "deepslate" => (u16::from(LAYER_DEEPSLATE), TintSource::None),
            "bedrock" => (u16::from(LAYER_BEDROCK), TintSource::None),
            "crafting_table" => {
                if is_top {
                    (u16::from(LAYER_CRAFTING_TOP), TintSource::None)
                } else {
                    (u16::from(LAYER_OAK_PLANKS), TintSource::None)
                }
            }
            "furnace" | "smoker" | "blast_furnace" => {
                if is_top || is_bottom {
                    (u16::from(LAYER_STONE), TintSource::None)
                } else {
                    (u16::from(LAYER_FURNACE_FRONT), TintSource::None)
                }
            }
            _ => (
                u16::from(LAYER_TINTED_SOLID),
                TintSource::Fixed(procedural_block_color(state_id, is_top || is_log_end)),
            ),
        };
        faces[face as usize] = FullCubeFace {
            tile_id: tid,
            tint: f_tint,
        };
    }

    StateVisual::FullCube {
        faces,
        opaque: !is_translucent_or_cutout_block(bare),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn procedural_models_distinguish_full_cubes_stairs_slabs_fences_and_doors() {
        let reg = default_block_model_registry();
        let stone = generated_blocks::default_state::STONE;
        assert!(reg.is_opaque_full_cube(stone));

        let oak_stairs = generated_blocks::default_state_by_name("oak_stairs").unwrap();
        assert!(!reg.is_opaque_full_cube(oak_stairs));
        let StateVisual::CustomModel(stair_quads) = reg.state_visual(oak_stairs) else {
            panic!("expected CustomModel for oak_stairs");
        };
        assert_eq!(
            stair_quads.len(),
            12,
            "straight stair has 2 boxes = 12 quads"
        );

        let slab_base = generated_blocks::default_state_by_name("oak_slab").unwrap();
        let slab_dbl = generated_blocks::with_state_property(slab_base, "type", "double").unwrap();
        assert!(
            reg.is_opaque_full_cube(slab_dbl),
            "double slab must use FullCube greedy path"
        );
        assert!(
            !reg.is_opaque_full_cube(slab_base),
            "single slab must use CustomModel path"
        );

        // Phase 18: Crop growth stage heights, farmland, enchanting table, anvil & grindstone
        let wheat_0 = generated_blocks::default_state_by_name("wheat").unwrap();
        let wheat_7 = generated_blocks::with_state_property(wheat_0, "age", "7").unwrap();
        let StateVisual::CustomModel(q0) = reg.state_visual(wheat_0) else {
            panic!("expected CustomModel for wheat[age=0]");
        };
        let StateVisual::CustomModel(q7) = reg.state_visual(wheat_7) else {
            panic!("expected CustomModel for wheat[age=7]");
        };
        let max_y_0 = q0
            .iter()
            .flat_map(|q| q.positions.iter().map(|c| c[1]))
            .fold(0.0f32, f32::max);
        let max_y_7 = q7
            .iter()
            .flat_map(|q| q.positions.iter().map(|c| c[1]))
            .fold(0.0f32, f32::max);
        assert!(
            max_y_7 > max_y_0 + 0.5,
            "mature wheat should be taller than sprout"
        );
        let brew_st = generated_blocks::default_state_by_name("brewing_stand").unwrap();
        assert!(!reg.is_opaque_full_cube(brew_st));

        let table = generated_blocks::default_state_by_name("enchanting_table").unwrap();
        let anvil = generated_blocks::default_state_by_name("anvil").unwrap();
        let grindstone = generated_blocks::default_state_by_name("grindstone").unwrap();
        let farmland = generated_blocks::default_state_by_name("farmland").unwrap();
        assert!(!reg.is_opaque_full_cube(table));
        assert!(!reg.is_opaque_full_cube(anvil));
        assert!(!reg.is_opaque_full_cube(grindstone));
        assert!(!reg.is_opaque_full_cube(farmland));
    }

    #[test]
    fn runtime_json_loader_parses_inheritance_rotations_variants_and_multipart() {
        let tmp =
            std::env::temp_dir().join(format!("solara_ground_p14_models_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("minecraft/blockstates")).unwrap();
        fs::create_dir_all(tmp.join("minecraft/models/block")).unwrap();

        // Synthetic custom blockstate + parent/child JSON models in temp resource directory
        fs::write(
            tmp.join("minecraft/models/block/test_post_parent.json"),
            r##"{
                "ambientocclusion": true,
                "textures": { "particle": "#tex" },
                "elements": [
                    {
                        "from": [6, 0, 6],
                        "to": [10, 16, 10],
                        "faces": {
                            "north": { "texture": "#tex" },
                            "south": { "texture": "#tex" },
                            "west":  { "texture": "#tex" },
                            "east":  { "texture": "#tex" },
                            "up":    { "texture": "#tex", "cullface": "up" },
                            "down":  { "texture": "#tex", "cullface": "down" }
                        }
                    }
                ]
            }"##,
        )
        .unwrap();
        fs::write(
            tmp.join("minecraft/models/block/oak_fence_post.json"),
            r##"{
                "parent": "minecraft:block/test_post_parent",
                "textures": { "tex": "minecraft:block/oak_planks" }
            }"##,
        )
        .unwrap();
        fs::write(
            tmp.join("minecraft/models/block/oak_fence_side.json"),
            r##"{
                "textures": { "tex": "minecraft:block/oak_planks" },
                "elements": [
                    {
                        "from": [7, 12, 0],
                        "to": [9, 15, 6],
                        "faces": {
                            "north": { "texture": "#tex", "cullface": "north" },
                            "west":  { "texture": "#tex" },
                            "east":  { "texture": "#tex" },
                            "up":    { "texture": "#tex" },
                            "down":  { "texture": "#tex" }
                        }
                    }
                ]
            }"##,
        )
        .unwrap();
        fs::write(
            tmp.join("minecraft/blockstates/oak_fence.json"),
            r#"{
                "multipart": [
                    { "apply": { "model": "minecraft:block/oak_fence_post" } },
                    { "when": { "north": "true" }, "apply": { "model": "minecraft:block/oak_fence_side", "uvlock": true } },
                    { "when": { "east": "true" },  "apply": { "model": "minecraft:block/oak_fence_side", "y": 90, "uvlock": true } }
                ]
            }"#,
        )
        .unwrap();

        let assets = LocalMojangAssets::open(&tmp, None).expect("open temp assets");
        let atlas = assets.build_block_atlas();
        let reg = BlockModelRegistry::build(&assets, &atlas);
        assert_eq!(reg.loaded_json_blockstates, 1);
        assert!(reg.loaded_json_models >= 2);

        let fence_def = generated_blocks::default_state_by_name("oak_fence").unwrap();
        let fence_ne = generated_blocks::with_state_property(
            generated_blocks::with_state_property(fence_def, "north", "true").unwrap(),
            "east",
            "true",
        )
        .unwrap();
        let StateVisual::CustomModel(q_def) = reg.state_visual(fence_def) else {
            panic!("expected CustomModel for JSON oak_fence");
        };
        let StateVisual::CustomModel(q_ne) = reg.state_visual(fence_ne) else {
            panic!("expected CustomModel for connected JSON oak_fence");
        };
        assert_eq!(q_def.len(), 6);
        assert_eq!(
            q_ne.len(),
            16,
            "post (6) + north arm (5) + east arm (5) = 16 quads"
        );

        for rname in ["rail", "powered_rail", "detector_rail", "activator_rail"] {
            let rst = generated_blocks::default_state_by_name(rname).unwrap();
            assert!(matches!(reg.state_visual(rst), StateVisual::CustomModel(_)));
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
