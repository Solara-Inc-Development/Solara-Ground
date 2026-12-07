//! Mojang EULA-compliant local asset resolver, stitched 2D block texture atlas,
//! `.png.mcmeta` sprite animation scheduler, `grass.png`/`foliage.png` biome colormaps,
//! and clean-room procedural `16x16` pixel-art fallback tiles.
//!
//! `Solara-Ground` never bundles or redistributes Mojang game assets. At runtime, official
//! assets are read from the player's local Mojang asset store (`indexes/*.json` +
//! `objects/<xx>/<sha1>`) or an extracted resource directory (`minecraft/...`).

use crate::generated_blocks;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

pub const TILE_SIZE: u32 = 16;
pub const TILE_BYTES: usize = (TILE_SIZE as usize) * (TILE_SIZE as usize) * 4; // 1024
pub const ATLAS_COLUMNS: u32 = 16;
pub const ATLAS_WIDTH_PX: u32 = ATLAS_COLUMNS * TILE_SIZE; // 256
pub const BUILTIN_TILE_COUNT: usize = 26;
pub const ATLAS_LAYER_COUNT: u32 = BUILTIN_TILE_COUNT as u32;

pub const LAYER_GRASS_TOP: u8 = 0;
pub const LAYER_GRASS_SIDE: u8 = 1;
pub const LAYER_DIRT: u8 = 2;
pub const LAYER_STONE: u8 = 3;
pub const LAYER_COBBLESTONE: u8 = 4;
pub const LAYER_OAK_PLANKS: u8 = 5;
pub const LAYER_OAK_LOG_SIDE: u8 = 6;
pub const LAYER_OAK_LOG_TOP: u8 = 7;
pub const LAYER_OAK_LEAVES: u8 = 8;
pub const LAYER_SAND: u8 = 9;
pub const LAYER_WATER: u8 = 10;
pub const LAYER_GLASS: u8 = 11;
pub const LAYER_GLOWSTONE: u8 = 12;
pub const LAYER_DEEPSLATE: u8 = 13;
pub const LAYER_BEDROCK: u8 = 14;
pub const LAYER_TINTED_SOLID: u8 = 15;
pub const LAYER_TORCH: u8 = 16;
pub const LAYER_LANTERN: u8 = 17;
pub const LAYER_OAK_DOOR_TOP: u8 = 18;
pub const LAYER_OAK_DOOR_BOTTOM: u8 = 19;
pub const LAYER_CHEST_FRONT: u8 = 20;
pub const LAYER_FURNACE_FRONT: u8 = 21;
pub const LAYER_CRAFTING_TOP: u8 = 22;
pub const LAYER_RED_WOOL: u8 = 23;
pub const LAYER_LAVA: u8 = 24;
pub const LAYER_FIRE: u8 = 25;

#[derive(Debug, Clone, Deserialize)]
pub struct AssetObjectEntry {
    pub hash: String,
    pub size: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssetIndexFile {
    pub objects: HashMap<String, AssetObjectEntry>,
}

/// Parsed `.png.mcmeta` animation schedule (`frametime` in 20 TPS ticks + explicit frame order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McmetaAnimation {
    pub frametime: u32,
    pub interpolate: bool,
    pub frames: Vec<(usize, Option<u32>)>,
}

impl Default for McmetaAnimation {
    fn default() -> Self {
        Self {
            frametime: 2,
            interpolate: false,
            frames: Vec::new(),
        }
    }
}

/// Multi-frame animated `16x16` tile tracked inside `BlockTextureAtlas`.
#[derive(Debug, Clone)]
pub struct AnimatedAtlasSprite {
    pub tile_id: u16,
    pub frames: Vec<[u8; TILE_BYTES]>,
    pub schedule: Vec<(usize, u32)>,
    pub total_ticks: u32,
    pub interpolate: bool,
    pub last_uploaded_step: Option<u32>,
}

/// Stitched 2D RGBA8 block texture atlas (`256 x H` pixels, `16` tiles/row) ready for `wgpu` upload,
/// with fast name->`tile_id` lookup and `.png.mcmeta` animated sprite updates.
#[derive(Debug, Clone)]
pub struct BlockTextureAtlas {
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub tile_count: usize,
    pub pixels: Vec<u8>,
    pub loaded_mojang_pngs: usize,
    tile_by_name: HashMap<String, u16>,
    animations: Vec<AnimatedAtlasSprite>,
}

impl Default for BlockTextureAtlas {
    fn default() -> Self {
        LocalMojangAssets::default().build_block_atlas()
    }
}

impl BlockTextureAtlas {
    /// Looks up a stitched `tile_id` by Mojang texture key (`"minecraft:block/oak_planks"`,
    /// `"block/oak_planks"`, or `"oak_planks"`).
    pub fn tile_for_texture(&self, tex_ref: &str) -> Option<u16> {
        let trimmed = tex_ref
            .strip_prefix("minecraft:")
            .unwrap_or(tex_ref)
            .strip_prefix("textures/")
            .unwrap_or(tex_ref.strip_prefix("minecraft:").unwrap_or(tex_ref))
            .strip_prefix("block/")
            .unwrap_or(
                tex_ref
                    .strip_prefix("minecraft:")
                    .unwrap_or(tex_ref)
                    .strip_prefix("textures/block/")
                    .unwrap_or(tex_ref.strip_prefix("minecraft:").unwrap_or(tex_ref)),
            )
            .strip_suffix(".png")
            .unwrap_or(tex_ref);
        let clean = trimmed
            .strip_prefix("minecraft:")
            .unwrap_or(trimmed)
            .strip_prefix("block/")
            .unwrap_or(trimmed);
        self.tile_by_name.get(clean).copied()
    }

    pub fn animated_sprite_count(&self) -> usize {
        self.animations.len()
    }

    #[inline]
    pub fn water_still_tile(&self) -> u16 {
        self.tile_for_texture("water_still")
            .unwrap_or(u16::from(LAYER_WATER))
    }

    #[inline]
    pub fn water_flow_tile(&self) -> u16 {
        self.tile_for_texture("water_flow")
            .unwrap_or_else(|| self.water_still_tile())
    }

    #[inline]
    pub fn lava_still_tile(&self) -> u16 {
        self.tile_for_texture("lava_still")
            .unwrap_or(u16::from(LAYER_LAVA))
    }

    #[inline]
    pub fn lava_flow_tile(&self) -> u16 {
        self.tile_for_texture("lava_flow")
            .unwrap_or_else(|| self.lava_still_tile())
    }

    #[inline]
    pub fn fire_tile(&self) -> u16 {
        self.tile_for_texture("fire_0")
            .unwrap_or(u16::from(LAYER_FIRE))
    }

    /// Pixel origin `(px_x, px_y)` of `tile_id` inside the stitched `256 x height` 2D texture.
    #[inline]
    pub const fn tile_pixel_origin(tile_id: u16) -> (u32, u32) {
        let col = (tile_id as u32) % ATLAS_COLUMNS;
        let row = (tile_id as u32) / ATLAS_COLUMNS;
        (col * TILE_SIZE, row * TILE_SIZE)
    }

    fn write_tile_into_sheet(pixels: &mut [u8], tile_id: u16, tile: &[u8; TILE_BYTES]) {
        let (ox, oy) = Self::tile_pixel_origin(tile_id);
        let sheet_stride = (ATLAS_WIDTH_PX as usize) * 4;
        for ry in 0..(TILE_SIZE as usize) {
            let dst_start = ((oy as usize + ry) * sheet_stride) + (ox as usize) * 4;
            let src_start = ry * (TILE_SIZE as usize) * 4;
            if dst_start + 64 <= pixels.len() {
                pixels[dst_start..(dst_start + 64)]
                    .copy_from_slice(&tile[src_start..(src_start + 64)]);
            }
        }
    }

    /// Advances `.mcmeta` animated tiles for the given `20 TPS` tick counter, returning any
    /// `(tile_id, new_16x16_rgba)` tiles that changed so `wgpu` can update only those `16x16` rects.
    pub fn step_animations(&mut self, game_tick: u64) -> Vec<(u16, [u8; TILE_BYTES])> {
        let mut updates = Vec::new();
        for anim in &mut self.animations {
            if anim.frames.len() < 2 || anim.total_ticks == 0 || anim.schedule.is_empty() {
                continue;
            }
            let t = (game_tick % u64::from(anim.total_ticks)) as u32;
            if anim.last_uploaded_step == Some(t) && !anim.interpolate {
                continue;
            }

            let mut acc = 0u32;
            let mut cur_idx = 0usize;
            let mut next_idx = 0usize;
            let mut local_t = 0u32;
            let mut dur = 1u32;
            for (s_pos, &(f_idx, f_dur)) in anim.schedule.iter().enumerate() {
                let d = f_dur.max(1);
                if t < acc + d {
                    cur_idx = f_idx.min(anim.frames.len() - 1);
                    let next_sched = anim.schedule[(s_pos + 1) % anim.schedule.len()].0;
                    next_idx = next_sched.min(anim.frames.len() - 1);
                    local_t = t - acc;
                    dur = d;
                    break;
                }
                acc += d;
            }

            if !anim.interpolate {
                // Only upload when the discrete frame index changes!
                let prev_frame = anim.last_uploaded_step;
                if prev_frame == Some(cur_idx as u32) {
                    continue;
                }
                anim.last_uploaded_step = Some(cur_idx as u32);
                let frame = anim.frames[cur_idx];
                Self::write_tile_into_sheet(&mut self.pixels, anim.tile_id, &frame);
                updates.push((anim.tile_id, frame));
            } else {
                if anim.last_uploaded_step == Some(t) {
                    continue;
                }
                anim.last_uploaded_step = Some(t);
                let a = &anim.frames[cur_idx];
                let b = &anim.frames[next_idx];
                let mut blended = [0u8; TILE_BYTES];
                for i in 0..TILE_BYTES {
                    let va = u32::from(a[i]);
                    let vb = u32::from(b[i]);
                    blended[i] = ((va * (dur - local_t) + vb * local_t) / dur) as u8;
                }
                Self::write_tile_into_sheet(&mut self.pixels, anim.tile_id, &blended);
                updates.push((anim.tile_id, blended));
            }
        }
        updates
    }
}

/// `256x256` Vanilla grass/foliage colormap sampler + MC `26.3` biome climate table (`0..66`).
#[derive(Debug, Clone, Default)]
pub struct BiomeColormaps {
    grass_map: Option<Vec<[u8; 3]>>,
    foliage_map: Option<Vec<[u8; 3]>>,
}

impl BiomeColormaps {
    pub fn from_assets(assets: &LocalMojangAssets) -> Self {
        let grass_map = assets
            .read_asset_bytes("minecraft/textures/colormap/grass.png")
            .and_then(|b| decode_png_256x256_rgb(&b));
        let foliage_map = assets
            .read_asset_bytes("minecraft/textures/colormap/foliage.png")
            .and_then(|b| decode_png_256x256_rgb(&b));
        Self {
            grass_map,
            foliage_map,
        }
    }

    fn sample_triangle(
        map: Option<&[[u8; 3]]>,
        temp: f32,
        downfall: f32,
        is_foliage: bool,
    ) -> [u8; 3] {
        let t = temp.clamp(0.0, 1.0);
        let d = downfall.clamp(0.0, 1.0) * t;
        if let Some(px) = map
            && px.len() == 256 * 256
        {
            let x = ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as usize;
            let y = ((1.0 - d) * 255.0).round().clamp(0.0, 255.0) as usize;
            return px[y * 256 + x];
        }
        // Clean-room bilinear Vanilla climate triangle approximation
        let cold = if is_foliage {
            [96.0f32, 161.0, 123.0]
        } else {
            [128.0f32, 180.0, 151.0]
        };
        let dry_hot = if is_foliage {
            [174.0f32, 164.0, 42.0]
        } else {
            [191.0f32, 183.0, 85.0]
        };
        let wet_hot = if is_foliage {
            [26.0f32, 191.0, 0.0]
        } else {
            [89.0f32, 201.0, 60.0]
        };
        let w_wet = d;
        let w_dry = (t - d).max(0.0);
        let w_cold = (1.0 - t).max(0.0);
        [
            (cold[0] * w_cold + dry_hot[0] * w_dry + wet_hot[0] * w_wet).clamp(0.0, 255.0) as u8,
            (cold[1] * w_cold + dry_hot[1] * w_dry + wet_hot[1] * w_wet).clamp(0.0, 255.0) as u8,
            (cold[2] * w_cold + dry_hot[2] * w_dry + wet_hot[2] * w_wet).clamp(0.0, 255.0) as u8,
        ]
    }

    /// Returns `(temperature, downfall, special_kind)` for MC `26.3` synchronized biome IDs (`0..66`).
    const fn biome_climate(biome_id: u32) -> (f32, f32, u8) {
        // special_kind: 0=normal, 1=badlands, 2=dark_forest, 3=swamp, 4=cherry_grove, 5=pale_garden
        match biome_id {
            0 | 20 | 66 => (2.0, 0.0, 1),       // badlands
            1 | 29 | 51 => (0.95, 0.9, 0),      // jungle / bamboo_jungle / sparse_jungle
            4 | 37 => (0.6, 0.6, 0),            // birch_forest
            5 => (0.5, 0.8, 4),                 // cherry_grove
            8 | 21 | 22 => (0.7, 0.8, 0),       // dappled_forest / flower_forest / forest
            9 => (0.7, 0.8, 2),                 // dark_forest
            15 => (2.0, 0.0, 0),                // desert
            24..=28 | 46..=49 => (0.0, 0.5, 0), // snowy / frozen / snowy_taiga
            32 | 56 => (0.8, 0.9, 3),           // mangrove_swamp / swamp
            33 => (0.5, 0.8, 0),                // meadow
            38 | 39 | 57 => (0.25, 0.8, 0),     // taiga
            40 => (0.7, 0.8, 5),                // pale_garden
            41 | 55 => (0.8, 0.4, 0),           // plains / sunflower_plains
            43 | 44 | 65 => (1.2, 0.0, 0),      // savanna
            52 => (1.0, 0.3, 0),                // stony_peaks
            62..=64 => (0.2, 0.3, 0),           // windswept hills
            _ => (0.8, 0.4, 0),                 // default temperate plains
        }
    }

    pub fn grass_rgba(&self, biome_id: u32) -> [u8; 4] {
        let (temp, rain, special) = Self::biome_climate(biome_id);
        let rgb = match special {
            1 => [144, 129, 77],
            3 => [106, 112, 57],
            4 => [182, 219, 97],
            5 => [119, 130, 114],
            2 => {
                let base = Self::sample_triangle(self.grass_map.as_deref(), temp, rain, false);
                [
                    ((u16::from(base[0]) + 40) / 2) as u8,
                    ((u16::from(base[1]) + 52) / 2) as u8,
                    ((u16::from(base[2]) + 10) / 2) as u8,
                ]
            }
            _ => Self::sample_triangle(self.grass_map.as_deref(), temp, rain, false),
        };
        [rgb[0], rgb[1], rgb[2], 255]
    }

    pub fn foliage_rgba(&self, biome_id: u32, bare_block: &str) -> [u8; 4] {
        match bare_block {
            "spruce_leaves" => return [97, 153, 97, 255],
            "birch_leaves" => return [128, 167, 85, 255],
            "cherry_leaves" | "pale_oak_leaves" => return [255, 255, 255, 255],
            "mangrove_leaves" => return [141, 177, 39, 255],
            _ => {}
        }
        let (temp, rain, special) = Self::biome_climate(biome_id);
        let rgb = match special {
            1 => [158, 129, 77],
            3 => [106, 112, 57],
            4 => [182, 219, 97],
            5 => [135, 141, 118],
            _ => Self::sample_triangle(self.foliage_map.as_deref(), temp, rain, true),
        };
        [rgb[0], rgb[1], rgb[2], 255]
    }

    pub fn water_rgba(&self, biome_id: u32) -> [u8; 4] {
        match biome_id {
            60 => [67, 213, 238, 204],               // warm_ocean
            13 | 30 => [69, 173, 242, 204],          // lukewarm_ocean
            6 | 10 => [61, 87, 214, 204],            // cold_ocean
            12 | 23 | 25 | 49 => [57, 56, 201, 204], // frozen / snowy
            32 | 56 => [97, 123, 100, 212],          // swamp / mangrove_swamp
            _ => [63, 118, 228, 204],                // standard Overworld water (#3F76E4)
        }
    }
}

/// Resolver over a local Minecraft `assets/` directory (`indexes/` + `objects/` or extracted `minecraft/`).
#[derive(Debug, Clone, Default)]
pub struct LocalMojangAssets {
    root: PathBuf,
    objects: HashMap<String, AssetObjectEntry>,
}

impl LocalMojangAssets {
    /// Opens an existing local `assets/` directory and loads `indexes/<index_id>.json` (or auto-discovers
    /// the latest index JSON in `indexes/` when `index_id` is `None`).
    pub fn open(root: impl Into<PathBuf>, index_id: Option<&str>) -> io::Result<Self> {
        let root = root.into();
        let mut objects = HashMap::new();
        let indexes_dir = root.join("indexes");
        let chosen_index = if let Some(id) = index_id {
            let p = indexes_dir.join(format!("{id}.json"));
            p.exists().then_some(p)
        } else if indexes_dir.is_dir() {
            let mut candidates: Vec<PathBuf> = fs::read_dir(&indexes_dir)?
                .filter_map(|e| e.ok().map(|d| d.path()))
                .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
                .collect();
            candidates.sort();
            candidates.pop()
        } else {
            None
        };

        if let Some(index_path) = chosen_index {
            let raw = fs::read_to_string(&index_path)?;
            let parsed: AssetIndexFile = serde_json::from_str(&raw)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            objects = parsed.objects;
        }
        Ok(Self { root, objects })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn indexed_count(&self) -> usize {
        self.objects.len()
    }

    /// Resolves a logical Mojang asset key (e.g. `minecraft/sounds/ambient/cave/cave1.ogg`)
    /// to its content-addressed local file `<root>/objects/<xx>/<sha1>`.
    pub fn resolve_object_path(&self, asset_key: &str) -> Option<PathBuf> {
        let entry = self.objects.get(asset_key)?;
        if entry.hash.len() < 2 {
            return None;
        }
        let prefix = &entry.hash[..2];
        let path = self.root.join("objects").join(prefix).join(&entry.hash);
        path.exists().then_some(path)
    }

    /// Reads raw bytes for any logical asset path (`minecraft/...`) from either the Mojang object
    /// store or an extracted resource directory (`<root>/minecraft/...` or `<root>/assets/minecraft/...`).
    pub fn read_asset_bytes(&self, asset_key: &str) -> Option<Vec<u8>> {
        if let Some(obj_path) = self.resolve_object_path(asset_key)
            && let Ok(bytes) = fs::read(obj_path)
        {
            return Some(bytes);
        }
        if !self.root.as_os_str().is_empty() {
            let direct = self.root.join(asset_key);
            if direct.is_file()
                && let Ok(bytes) = fs::read(direct)
            {
                return Some(bytes);
            }
            let nested = self.root.join("assets").join(asset_key);
            if nested.is_file()
                && let Ok(bytes) = fs::read(nested)
            {
                return Some(bytes);
            }
        }
        None
    }

    pub fn read_asset_string(&self, asset_key: &str) -> Option<String> {
        let bytes = self.read_asset_bytes(asset_key)?;
        String::from_utf8(bytes).ok()
    }

    /// Reads raw PNG bytes for `minecraft/textures/block/<name>.png`.
    pub fn read_block_png_bytes(&self, png_name: &str) -> Option<Vec<u8>> {
        let clean = png_name.strip_suffix(".png").unwrap_or(png_name);
        self.read_asset_bytes(&format!("minecraft/textures/block/{clean}.png"))
    }

    /// Reads optional `.png.mcmeta` animation metadata for `minecraft/textures/block/<name>.png.mcmeta`.
    pub fn read_block_mcmeta_string(&self, png_name: &str) -> Option<String> {
        let clean = png_name.strip_suffix(".png").unwrap_or(png_name);
        self.read_asset_string(&format!("minecraft/textures/block/{clean}.png.mcmeta"))
    }

    pub fn read_blockstate_json(&self, bare_block: &str) -> Option<String> {
        let clean = bare_block.strip_prefix("minecraft:").unwrap_or(bare_block);
        self.read_asset_string(&format!("minecraft/blockstates/{clean}.json"))
    }

    pub fn read_block_model_json(&self, model_ref: &str) -> Option<String> {
        let clean = model_ref
            .strip_prefix("minecraft:")
            .unwrap_or(model_ref)
            .strip_prefix("block/")
            .unwrap_or(model_ref.strip_prefix("minecraft:").unwrap_or(model_ref));
        self.read_asset_string(&format!("minecraft/models/block/{clean}.json"))
    }

    /// Discovers all available `minecraft/textures/block/*.png` texture names (without `.png`).
    pub fn list_available_block_textures(&self) -> Vec<String> {
        let mut names = BTreeMap::new();
        for key in self.objects.keys() {
            if let Some(rest) = key.strip_prefix("minecraft/textures/block/")
                && let Some(stem) = rest.strip_suffix(".png")
                && !stem.contains('/')
            {
                names.insert(stem.to_owned(), ());
            }
        }
        if !self.root.as_os_str().is_empty() {
            for candidate_dir in [
                self.root.join("minecraft/textures/block"),
                self.root.join("assets/minecraft/textures/block"),
            ] {
                if let Ok(entries) = fs::read_dir(candidate_dir) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.extension().is_some_and(|e| e == "png")
                            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                        {
                            names.insert(stem.to_owned(), ());
                        }
                    }
                }
            }
        }
        names.into_keys().collect()
    }

    /// Stitches all built-in + local `minecraft/textures/block/*.png` tiles (up to `2,048` tiles)
    /// into a single `256 x H` RGBA8 2D texture sheet and registers `.png.mcmeta` animations.
    pub fn build_block_atlas(&self) -> BlockTextureAtlas {
        const BUILTINS: [(u8, Option<&str>); BUILTIN_TILE_COUNT] = [
            (LAYER_GRASS_TOP, Some("grass_block_top")),
            (LAYER_GRASS_SIDE, Some("grass_block_side")),
            (LAYER_DIRT, Some("dirt")),
            (LAYER_STONE, Some("stone")),
            (LAYER_COBBLESTONE, Some("cobblestone")),
            (LAYER_OAK_PLANKS, Some("oak_planks")),
            (LAYER_OAK_LOG_SIDE, Some("oak_log")),
            (LAYER_OAK_LOG_TOP, Some("oak_log_top")),
            (LAYER_OAK_LEAVES, Some("oak_leaves")),
            (LAYER_SAND, Some("sand")),
            (LAYER_WATER, Some("water_still")),
            (LAYER_GLASS, Some("glass")),
            (LAYER_GLOWSTONE, Some("glowstone")),
            (LAYER_DEEPSLATE, Some("deepslate")),
            (LAYER_BEDROCK, Some("bedrock")),
            (LAYER_TINTED_SOLID, None),
            (LAYER_TORCH, Some("torch")),
            (LAYER_LANTERN, Some("lantern")),
            (LAYER_OAK_DOOR_TOP, Some("oak_door_top")),
            (LAYER_OAK_DOOR_BOTTOM, Some("oak_door_bottom")),
            (LAYER_CHEST_FRONT, None),
            (LAYER_FURNACE_FRONT, Some("furnace_front")),
            (LAYER_CRAFTING_TOP, Some("crafting_table_top")),
            (LAYER_RED_WOOL, Some("red_wool")),
            (LAYER_LAVA, Some("lava_still")),
            (LAYER_FIRE, Some("fire_0")),
        ];

        let mut tile_list: Vec<[u8; TILE_BYTES]> = Vec::with_capacity(64);
        let mut tile_by_name: HashMap<String, u16> = HashMap::new();
        let mut animations: Vec<AnimatedAtlasSprite> = Vec::new();
        let mut loaded_mojang_pngs = 0usize;

        for (layer, maybe_stem) in BUILTINS {
            let tile_id = u16::from(layer);
            if let Some(stem) = maybe_stem {
                tile_by_name.insert(stem.to_owned(), tile_id);
                if let Some(raw_bytes) = self.read_block_png_bytes(stem)
                    && let Some(frames) = decode_png_frames_16x16_rgba(&raw_bytes)
                    && !frames.is_empty()
                {
                    tile_list.push(frames[0]);
                    loaded_mojang_pngs += 1;
                    if frames.len() > 1 {
                        let meta = self
                            .read_block_mcmeta_string(stem)
                            .and_then(|s| parse_mcmeta_animation(&s, frames.len()))
                            .unwrap_or_else(|| default_strip_animation(frames.len(), 2));
                        if let Some(anim) = build_animated_sprite(tile_id, frames, &meta) {
                            animations.push(anim);
                        }
                    }
                    continue;
                }
            }
            let proc_tile = generate_procedural_tile(layer);
            tile_list.push(proc_tile);

            // Built-in clean-room procedural shimmer animation for water/lava when no Mojang assets exist!
            if layer == LAYER_WATER {
                let f1 = generate_procedural_water_frame(1);
                let f2 = generate_procedural_water_frame(2);
                let f3 = generate_procedural_water_frame(3);
                let frames = vec![proc_tile, f1, f2, f3];
                let meta = default_strip_animation(4, 4);
                if let Some(anim) = build_animated_sprite(tile_id, frames, &meta) {
                    animations.push(anim);
                }
            } else if layer == LAYER_LAVA {
                let f1 = generate_procedural_lava_frame(1);
                let f2 = generate_procedural_lava_frame(2);
                let f3 = generate_procedural_lava_frame(3);
                let frames = vec![proc_tile, f1, f2, f3];
                let meta = default_strip_animation(4, 6);
                if let Some(anim) = build_animated_sprite(tile_id, frames, &meta) {
                    animations.push(anim);
                }
            }
        }

        // Stitch every additional `minecraft/textures/block/*.png` present in `--assets-dir`!
        for stem in self.list_available_block_textures() {
            if tile_by_name.contains_key(&stem) || tile_list.len() >= 2040 {
                continue;
            }
            if let Some(raw_bytes) = self.read_block_png_bytes(&stem)
                && let Some(frames) = decode_png_frames_16x16_rgba(&raw_bytes)
                && !frames.is_empty()
            {
                let tile_id = tile_list.len() as u16;
                tile_list.push(frames[0]);
                tile_by_name.insert(stem.clone(), tile_id);
                loaded_mojang_pngs += 1;
                if frames.len() > 1 {
                    let meta = self
                        .read_block_mcmeta_string(&stem)
                        .and_then(|s| parse_mcmeta_animation(&s, frames.len()))
                        .unwrap_or_else(|| default_strip_animation(frames.len(), 2));
                    if let Some(anim) = build_animated_sprite(tile_id, frames, &meta) {
                        animations.push(anim);
                    }
                }
            }
        }

        let rows = tile_list.len().div_ceil(ATLAS_COLUMNS as usize).max(2);
        let height = (rows as u32) * TILE_SIZE;
        let mut pixels = vec![0u8; (ATLAS_WIDTH_PX as usize) * (height as usize) * 4];
        for (idx, tile) in tile_list.iter().enumerate() {
            BlockTextureAtlas::write_tile_into_sheet(&mut pixels, idx as u16, tile);
        }

        BlockTextureAtlas {
            width: ATLAS_WIDTH_PX,
            height,
            columns: ATLAS_COLUMNS,
            tile_count: tile_list.len(),
            pixels,
            loaded_mojang_pngs,
            tile_by_name,
            animations,
        }
    }
}

fn default_strip_animation(frame_count: usize, frametime: u32) -> McmetaAnimation {
    McmetaAnimation {
        frametime: frametime.max(1),
        interpolate: false,
        frames: (0..frame_count).map(|i| (i, None)).collect(),
    }
}

fn build_animated_sprite(
    tile_id: u16,
    frames: Vec<[u8; TILE_BYTES]>,
    meta: &McmetaAnimation,
) -> Option<AnimatedAtlasSprite> {
    if frames.len() < 2 {
        return None;
    }
    let default_ft = meta.frametime.max(1);
    let mut schedule = Vec::new();
    let mut total_ticks = 0u32;
    if meta.frames.is_empty() {
        for idx in 0..frames.len() {
            schedule.push((idx, default_ft));
            total_ticks = total_ticks.saturating_add(default_ft);
        }
    } else {
        for &(idx, custom_time) in &meta.frames {
            if idx < frames.len() {
                let dur = custom_time.unwrap_or(default_ft).max(1);
                schedule.push((idx, dur));
                total_ticks = total_ticks.saturating_add(dur);
            }
        }
    }
    if schedule.is_empty() || total_ticks == 0 {
        return None;
    }
    Some(AnimatedAtlasSprite {
        tile_id,
        frames,
        schedule,
        total_ticks,
        interpolate: meta.interpolate,
        last_uploaded_step: None,
    })
}

/// Parses a Mojang `.png.mcmeta` `{"animation": {"frametime": N, "interpolate": bool, "frames": [...]}}` file.
pub fn parse_mcmeta_animation(raw_json: &str, frame_count: usize) -> Option<McmetaAnimation> {
    let root: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let anim = root.get("animation")?;
    let frametime = anim
        .get("frametime")
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .clamp(1, 2400) as u32;
    let interpolate = anim
        .get("interpolate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut frames = Vec::new();
    if let Some(arr) = anim.get("frames").and_then(|v| v.as_array()) {
        for entry in arr {
            if let Some(idx) = entry.as_u64() {
                frames.push((idx as usize, None));
            } else if let Some(obj) = entry.as_object()
                && let Some(idx) = obj.get("index").and_then(|v| v.as_u64())
            {
                let ft = obj
                    .get("time")
                    .and_then(|v| v.as_u64())
                    .map(|t| t.clamp(1, 2400) as u32);
                frames.push((idx as usize, ft));
            }
        }
    } else {
        for idx in 0..frame_count {
            frames.push((idx, None));
        }
    }
    Some(McmetaAnimation {
        frametime,
        interpolate,
        frames,
    })
}

/// Decodes all vertical `16x16` frames from a PNG image (e.g. `16x16` static or `16x(16*N)` animated strip)
/// without panicking on malformed input.
pub fn decode_png_frames_16x16_rgba(bytes: &[u8]) -> Option<Vec<[u8; TILE_BYTES]>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size();
    if buf_size > 8 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.width < TILE_SIZE || info.height < TILE_SIZE {
        return None;
    }

    let frame_w = info.width as usize;
    let frame_count = ((info.height as usize) / frame_w).clamp(1, 128);
    let stride = info.line_size;
    let scale = (frame_w / 16).max(1);
    let mut frames = Vec::with_capacity(frame_count);

    for f in 0..frame_count {
        let y_base = f * frame_w;
        let mut out = [0u8; TILE_BYTES];
        for y in 0..16usize {
            let sy = (y_base + y * scale).min(info.height as usize - 1);
            let row = &buf[(sy * stride)..((sy + 1) * stride)];
            for x in 0..16usize {
                let sx = (x * scale).min(frame_w - 1);
                let o = (y * 16 + x) * 4;
                match info.color_type {
                    png::ColorType::Rgba => {
                        let s = sx * 4;
                        out[o..o + 4].copy_from_slice(&row[s..s + 4]);
                    }
                    png::ColorType::Rgb => {
                        let s = sx * 3;
                        out[o] = row[s];
                        out[o + 1] = row[s + 1];
                        out[o + 2] = row[s + 2];
                        out[o + 3] = 255;
                    }
                    png::ColorType::GrayscaleAlpha => {
                        let s = sx * 2;
                        out[o] = row[s];
                        out[o + 1] = row[s];
                        out[o + 2] = row[s];
                        out[o + 3] = row[s + 1];
                    }
                    png::ColorType::Grayscale => {
                        let v = row[sx];
                        out[o] = v;
                        out[o + 1] = v;
                        out[o + 2] = v;
                        out[o + 3] = 255;
                    }
                    png::ColorType::Indexed => return None,
                }
            }
        }
        frames.push(out);
    }
    Some(frames)
}

/// Decodes the top `16x16` frame of a PNG image into `RGBA8`.
pub fn decode_png_16x16_rgba(bytes: &[u8]) -> Option<[u8; TILE_BYTES]> {
    decode_png_frames_16x16_rgba(bytes).and_then(|mut f| (!f.is_empty()).then(|| f.swap_remove(0)))
}

fn decode_png_256x256_rgb(bytes: &[u8]) -> Option<Vec<[u8; 3]>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size();
    if buf_size > 2 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.width != 256 || info.height != 256 {
        return None;
    }
    let mut out = vec![[0u8; 3]; 256 * 256];
    let stride = info.line_size;
    for y in 0..256usize {
        let row = &buf[(y * stride)..((y + 1) * stride)];
        for x in 0..256usize {
            out[y * 256 + x] = match info.color_type {
                png::ColorType::Rgba => [row[x * 4], row[x * 4 + 1], row[x * 4 + 2]],
                png::ColorType::Rgb => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2]],
                png::ColorType::GrayscaleAlpha => [row[x * 2], row[x * 2], row[x * 2]],
                png::ColorType::Grayscale => [row[x], row[x], row[x]],
                png::ColorType::Indexed => return None,
            };
        }
    }
    Some(out)
}

#[inline]
fn pixel_hash(seed: u32, x: usize, y: usize) -> i16 {
    let mut h = seed
        .wrapping_add((x as u32).wrapping_mul(374761393))
        .wrapping_add((y as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (((h >> 16) & 0x1F) as i16) - 16
}

#[inline]
fn clamp_u8(v: i16) -> u8 {
    v.clamp(0, 255) as u8
}

fn generate_procedural_water_frame(phase: usize) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    for y in 0..16usize {
        for x in 0..16usize {
            let n = pixel_hash(10 * 977 + 17, x, (y + phase * 3) & 15);
            let crest = if ((y + phase * 2) * 2 + x / 2).is_multiple_of(7) {
                26
            } else {
                n / 2
            };
            // Neutral grayscale shimmer so `water_rgba(biome_id)` tints water per biome!
            let v = clamp_u8(214 + crest);
            let o = (y * 16 + x) * 4;
            out[o..o + 4].copy_from_slice(&[v, v, v, 212]);
        }
    }
    out
}

fn generate_procedural_lava_frame(phase: usize) -> [u8; TILE_BYTES] {
    let mut out = [0u8; TILE_BYTES];
    for y in 0..16usize {
        for x in 0..16usize {
            let n = pixel_hash(24 * 977 + 31, (x + phase) & 15, (y + phase * 2) & 15);
            let crust = ((x * 3 + y * 5 + phase * 3) % 11) < 3;
            let rgba = if crust {
                [clamp_u8(168 + n / 2), clamp_u8(48 + n / 3), 10, 255]
            } else {
                [248, clamp_u8(118 + n), clamp_u8(20 + n.max(0) / 3), 255]
            };
            let o = (y * 16 + x) * 4;
            out[o..o + 4].copy_from_slice(&rgba);
        }
    }
    out
}

/// Clean-room procedural `16x16` pixel-art voxel texture generator.
/// Note: `LAYER_GRASS_TOP`, `LAYER_OAK_LEAVES`, and `LAYER_WATER` are neutral grayscale detail
/// masks so per-vertex `BiomeColormaps` (`tintindex = 0` / water) tint them dynamically by biome!
pub fn generate_procedural_tile(layer: u8) -> [u8; TILE_BYTES] {
    if layer == LAYER_WATER {
        return generate_procedural_water_frame(0);
    }
    if layer == LAYER_LAVA {
        return generate_procedural_lava_frame(0);
    }
    let mut out = [0u8; TILE_BYTES];
    for y in 0..16usize {
        for x in 0..16usize {
            let n = pixel_hash(u32::from(layer) * 977 + 17, x, y);
            let rgba: [u8; 4] = match layer {
                LAYER_GRASS_TOP => {
                    let blade = if (x * 3 + y * 5).is_multiple_of(7) {
                        -16
                    } else {
                        n
                    };
                    let v = clamp_u8(224 + blade);
                    [v, v, v, 255]
                }
                LAYER_GRASS_SIDE => {
                    let overhang = 3 + ((x * 7 + 3) % 3);
                    if y < overhang {
                        [
                            clamp_u8(102 + n / 2),
                            clamp_u8(176 + n),
                            clamp_u8(74 + n / 2),
                            255,
                        ]
                    } else {
                        [
                            clamp_u8(134 + n),
                            clamp_u8(96 + (n * 2) / 3),
                            clamp_u8(67 + n / 2),
                            255,
                        ]
                    }
                }
                LAYER_DIRT => [
                    clamp_u8(134 + n),
                    clamp_u8(96 + (n * 2) / 3),
                    clamp_u8(67 + n / 2),
                    255,
                ],
                LAYER_STONE => {
                    let strata = if (y + x / 4).is_multiple_of(4) { -8 } else { 0 };
                    let v = clamp_u8(128 + n / 2 + strata);
                    [v, v, clamp_u8(i16::from(v) + 3), 255]
                }
                LAYER_COBBLESTONE => {
                    let mortar = (x + (y / 4) * 3).is_multiple_of(4) || y.is_multiple_of(4);
                    let base = if mortar { 82 } else { 122 + n };
                    let v = clamp_u8(base);
                    [v, v, clamp_u8(i16::from(v) + 2), 255]
                }
                LAYER_OAK_PLANKS => {
                    let seam = y.is_multiple_of(4) || (x == ((y / 4) * 7 + 5) % 16);
                    let d = if seam { -22 } else { n / 2 };
                    [clamp_u8(166 + d), clamp_u8(133 + d), clamp_u8(80 + d), 255]
                }
                LAYER_OAK_LOG_SIDE => {
                    let ridge = if x.is_multiple_of(3) { -14 } else { 6 };
                    [
                        clamp_u8(106 + ridge + n / 2),
                        clamp_u8(82 + ridge + n / 2),
                        clamp_u8(48 + ridge / 2),
                        255,
                    ]
                }
                LAYER_OAK_LOG_TOP => {
                    let border = x <= 1 || x >= 14 || y <= 1 || y >= 14;
                    if border {
                        [102, 79, 46, 255]
                    } else {
                        let ring = ((x.abs_diff(7).max(y.abs_diff(7))) % 2) as i16 * -10;
                        [
                            clamp_u8(176 + ring),
                            clamp_u8(142 + ring),
                            clamp_u8(88 + ring),
                            255,
                        ]
                    }
                }
                LAYER_OAK_LEAVES => {
                    let gap = (x * 5 + y * 3).is_multiple_of(11);
                    if gap {
                        [0, 0, 0, 0]
                    } else {
                        let d = if (x + y * 3).is_multiple_of(5) {
                            -26
                        } else {
                            n
                        };
                        let v = clamp_u8(216 + d);
                        [v, v, v, 255]
                    }
                }
                LAYER_SAND => {
                    let wave = if (y + x / 3).is_multiple_of(5) { -6 } else { 4 };
                    [
                        clamp_u8(222 + n / 2 + wave),
                        clamp_u8(210 + n / 2 + wave),
                        clamp_u8(164 + n / 2 + wave),
                        255,
                    ]
                }
                LAYER_GLASS => {
                    let frame = x == 0 || x == 15 || y == 0 || y == 15;
                    let streak = (x + y == 5) || (x + y == 6 && x > 1 && y > 1);
                    if frame {
                        [215, 240, 250, 220]
                    } else if streak {
                        [240, 252, 255, 180]
                    } else {
                        [190, 225, 240, 48]
                    }
                }
                LAYER_GLOWSTONE => {
                    let crystal = (((x * 5) ^ (y * 3)) & 3) == 0;
                    if crystal {
                        [255, 246, 188, 255]
                    } else {
                        [clamp_u8(218 + n), clamp_u8(172 + n), clamp_u8(84 + n), 255]
                    }
                }
                LAYER_DEEPSLATE => {
                    let v = clamp_u8(68 + n / 2);
                    [v, v, clamp_u8(i16::from(v) + 6), 255]
                }
                LAYER_BEDROCK => {
                    let dark = ((x * 13 + y * 7) & 3) == 0;
                    let v = if dark { 34 } else { clamp_u8(78 + n) };
                    [v, v, v, 255]
                }
                LAYER_TORCH => {
                    if y <= 2 {
                        [255, 244, 160, 255]
                    } else if y <= 4 {
                        [248, 168, 42, 255]
                    } else {
                        [clamp_u8(142 + n), clamp_u8(108 + n), clamp_u8(62 + n), 255]
                    }
                }
                LAYER_LANTERN => {
                    let frame = x <= 1 || x >= 14 || y <= 1 || y >= 14;
                    if frame {
                        [56, 60, 68, 255]
                    } else {
                        [255, 224, 132, 255]
                    }
                }
                LAYER_OAK_DOOR_TOP => {
                    let window = (3..=12).contains(&x)
                        && (3..=11).contains(&y)
                        && x != 7
                        && x != 8
                        && y != 7;
                    if window {
                        [0, 0, 0, 0]
                    } else {
                        [
                            clamp_u8(164 + n / 2),
                            clamp_u8(126 + n / 2),
                            clamp_u8(72 + n / 2),
                            255,
                        ]
                    }
                }
                LAYER_OAK_DOOR_BOTTOM => {
                    let panel = (3..=12).contains(&x) && (3..=12).contains(&y);
                    let d = if panel { -14 } else { n / 2 };
                    [clamp_u8(164 + d), clamp_u8(126 + d), clamp_u8(72 + d), 255]
                }
                LAYER_CHEST_FRONT => {
                    if (7..=8).contains(&x) && (5..=8).contains(&y) {
                        [216, 218, 224, 255]
                    } else if y == 5 || x == 0 || x == 15 || y == 0 || y == 15 {
                        [74, 52, 24, 255]
                    } else {
                        [
                            clamp_u8(176 + n / 2),
                            clamp_u8(128 + n / 2),
                            clamp_u8(56 + n / 2),
                            255,
                        ]
                    }
                }
                LAYER_FURNACE_FRONT => {
                    if (4..=11).contains(&x) && (8..=13).contains(&y) {
                        [38, 38, 42, 255]
                    } else {
                        let v = clamp_u8(118 + n / 2);
                        [v, v, clamp_u8(i16::from(v) + 4), 255]
                    }
                }
                LAYER_CRAFTING_TOP => {
                    let grid = x.is_multiple_of(5) || y.is_multiple_of(5);
                    if grid {
                        [88, 58, 30, 255]
                    } else {
                        [
                            clamp_u8(168 + n / 2),
                            clamp_u8(122 + n / 2),
                            clamp_u8(68 + n / 2),
                            255,
                        ]
                    }
                }
                LAYER_RED_WOOL => [
                    clamp_u8(196 + n / 2),
                    clamp_u8(42 + n / 3),
                    clamp_u8(48 + n / 3),
                    255,
                ],
                LAYER_FIRE => {
                    let h = 15usize.saturating_sub(y);
                    let tongue = ((x * 5 + y * 2) % 7) + h / 3;
                    if y < 4 || tongue < 3 {
                        [0, 0, 0, 0]
                    } else if y > 11 {
                        [255, 232, 92, 240]
                    } else {
                        [248, clamp_u8(122 + n / 2), 18, 228]
                    }
                }
                _ => {
                    let border = x == 0 || x == 15 || y == 0 || y == 15;
                    let v = if border { 236 } else { clamp_u8(248 + n / 4) };
                    [v, v, v, 255]
                }
            };
            let o = (y * 16 + x) * 4;
            out[o..o + 4].copy_from_slice(&rgba);
        }
    }
    out
}

/// Maps `(state_id, is_top_face, is_bottom_face, biome_id, colormaps)` to `(tile_id, vertex_tint_rgba)`.
pub fn block_face_material_biome(
    state_id: u32,
    is_top_face: bool,
    is_bottom_face: bool,
    biome_id: u32,
    colormaps: &BiomeColormaps,
) -> (u16, [u8; 4]) {
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    let Some(block) = generated_blocks::block_by_state_id(state_id) else {
        return (u16::from(LAYER_TINTED_SOLID), [200, 80, 200, 255]);
    };
    let bare = block.name.strip_prefix("minecraft:").unwrap_or(block.name);
    match bare {
        "grass_block" => {
            if is_top_face {
                (u16::from(LAYER_GRASS_TOP), colormaps.grass_rgba(biome_id))
            } else if is_bottom_face {
                (u16::from(LAYER_DIRT), WHITE)
            } else {
                (u16::from(LAYER_GRASS_SIDE), WHITE)
            }
        }
        "dirt" | "coarse_dirt" => (u16::from(LAYER_DIRT), WHITE),
        "stone" | "andesite" => (u16::from(LAYER_STONE), WHITE),
        "cobblestone" => (u16::from(LAYER_COBBLESTONE), WHITE),
        "oak_planks" => (u16::from(LAYER_OAK_PLANKS), WHITE),
        "oak_log" => {
            if is_top_face || is_bottom_face {
                (u16::from(LAYER_OAK_LOG_TOP), WHITE)
            } else {
                (u16::from(LAYER_OAK_LOG_SIDE), WHITE)
            }
        }
        s if s.ends_with("_leaves") => (
            u16::from(LAYER_OAK_LEAVES),
            colormaps.foliage_rgba(biome_id, s),
        ),
        "sand" => (u16::from(LAYER_SAND), WHITE),
        "water" => (u16::from(LAYER_WATER), colormaps.water_rgba(biome_id)),
        "lava" => (u16::from(LAYER_LAVA), WHITE),
        "fire" | "soul_fire" => (u16::from(LAYER_FIRE), WHITE),
        "glass" => (u16::from(LAYER_GLASS), WHITE),
        "glowstone" => (u16::from(LAYER_GLOWSTONE), WHITE),
        "deepslate" => (u16::from(LAYER_DEEPSLATE), WHITE),
        "bedrock" => (u16::from(LAYER_BEDROCK), WHITE),
        "crafting_table" => {
            if is_top_face {
                (u16::from(LAYER_CRAFTING_TOP), WHITE)
            } else {
                (u16::from(LAYER_OAK_PLANKS), WHITE)
            }
        }
        "furnace" | "smoker" | "blast_furnace" => {
            if is_top_face || is_bottom_face {
                (u16::from(LAYER_STONE), WHITE)
            } else {
                (u16::from(LAYER_FURNACE_FRONT), WHITE)
            }
        }
        _ => (
            u16::from(LAYER_TINTED_SOLID),
            procedural_block_color(state_id, is_top_face),
        ),
    }
}

/// Legacy compatibility helper returning `(u8, [u8; 4])` at temperate Plains (`biome_id = 41`).
pub fn block_face_material(
    state_id: u32,
    is_top_face: bool,
    is_bottom_face: bool,
) -> (u8, [u8; 4]) {
    let (tile, rgba) = block_face_material_biome(
        state_id,
        is_top_face,
        is_bottom_face,
        41,
        &BiomeColormaps::default(),
    );
    (tile.min(255) as u8, rgba)
}

/// Clean-room procedural RGBA color (`[r, g, b, a]`) used for HUD icons, minimaps, and fallback blocks.
pub fn procedural_block_color(state_id: u32, is_top_face: bool) -> [u8; 4] {
    let Some(block) = generated_blocks::block_by_state_id(state_id) else {
        return [200, 80, 200, 255];
    };
    let bare = block.name.strip_prefix("minecraft:").unwrap_or(block.name);
    match bare {
        "grass_block" => {
            if is_top_face {
                [106, 176, 76, 255]
            } else {
                [134, 96, 67, 255]
            }
        }
        "dirt" | "coarse_dirt" => [134, 96, 67, 255],
        "stone" | "andesite" | "stone_stairs" | "stone_slab" => [128, 128, 132, 255],
        "cobblestone" | "cobblestone_stairs" | "cobblestone_slab" => [110, 110, 114, 255],
        "deepslate" => [72, 72, 78, 255],
        "bedrock" => [52, 52, 56, 255],
        "sand" => [219, 207, 163, 255],
        "sandstone" | "sandstone_stairs" | "sandstone_slab" | "sandstone_wall" => {
            if is_top_face {
                [228, 216, 170, 255]
            } else {
                [216, 202, 154, 255]
            }
        }
        "cactus" => [64, 146, 48, 255],
        "snow_block" => [244, 248, 252, 255],
        "ice" => [148, 196, 250, 210],
        "water" => [52, 116, 212, 200],
        "lava" => [244, 112, 22, 255],
        "obsidian" => [32, 22, 48, 255],
        "fire" => [252, 148, 34, 240],
        "soul_fire" => [72, 218, 242, 240],
        "oak_log" => [109, 85, 50, 255],
        "oak_leaves" => [76, 153, 56, 255],
        "birch_log" => {
            if is_top_face {
                [208, 196, 158, 255]
            } else {
                [234, 232, 226, 255]
            }
        }
        "birch_leaves" => [112, 168, 78, 255],
        "spruce_log" => [68, 48, 28, 255],
        "spruce_leaves" => [52, 98, 62, 255],
        "oak_planks" | "oak_stairs" | "oak_slab" | "oak_fence" | "oak_fence_gate"
        | "oak_trapdoor" => [162, 130, 78, 255],
        "spruce_planks" | "spruce_stairs" | "spruce_slab" | "spruce_fence" | "spruce_trapdoor"
        | "spruce_door" => [114, 84, 48, 255],
        "birch_planks" | "birch_stairs" | "birch_slab" | "birch_fence" | "birch_trapdoor"
        | "birch_door" => [196, 178, 122, 255],
        "cobblestone_wall" | "mossy_cobblestone" => [96, 118, 92, 255],
        "glass" | "glass_pane" => [210, 235, 245, 140],
        "iron_bars" => [168, 172, 178, 255],
        "glowstone" | "torch" | "wall_torch" | "lantern" => [248, 212, 120, 255],
        "soul_torch" | "soul_wall_torch" | "soul_lantern" => [108, 224, 236, 255],
        "coal_ore" | "deepslate_coal_ore" => [62, 62, 68, 255],
        "iron_ore" | "deepslate_iron_ore" => [186, 148, 122, 255],
        "gold_ore" | "deepslate_gold_ore" => [238, 198, 72, 255],
        "diamond_ore" | "deepslate_diamond_ore" => [88, 232, 224, 255],
        "crafting_table" => [156, 108, 62, 255],
        "furnace" | "smoker" | "blast_furnace" => [118, 118, 124, 255],
        "chest" | "trapped_chest" => [174, 126, 56, 255],
        "oak_door" => [166, 124, 72, 255],
        "ladder" => [158, 126, 74, 255],
        "red_bed" => [208, 46, 52, 255],
        "white_wool" | "white_bed" => [242, 244, 248, 255],
        other => {
            let mut h = 2166136261u32;
            for &b in other.as_bytes() {
                h ^= u32::from(b);
                h = h.wrapping_mul(16777619);
            }
            [
                96 + ((h & 0x7F) as u8),
                96 + (((h >> 8) & 0x7F) as u8),
                96 + (((h >> 16) & 0x7F) as u8),
                255,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grass_block_has_green_top_and_brown_sides() {
        let grass = generated_blocks::default_state::GRASS_BLOCK;
        let top = procedural_block_color(grass, true);
        let side = procedural_block_color(grass, false);
        assert!(top[1] > top[0], "top of grass block should be green");
        assert!(
            side[0] > side[1],
            "side of grass block should be earthy brown"
        );
    }

    #[test]
    fn stitched_atlas_mcmeta_parser_and_biome_colormaps_work() {
        let mut atlas = BlockTextureAtlas::default();
        assert_eq!(atlas.width, 256);
        assert!(atlas.height >= 32);
        assert_eq!(
            atlas.pixels.len(),
            (atlas.width as usize) * (atlas.height as usize) * 4
        );
        assert_eq!(
            atlas.tile_for_texture("minecraft:block/stone"),
            Some(u16::from(LAYER_STONE))
        );
        // Procedural water animation updates frame on tick step!
        let step0 = atlas.step_animations(0);
        let step4 = atlas.step_animations(4);
        assert!(!step0.is_empty() || !step4.is_empty());

        let meta = parse_mcmeta_animation(
            r#"{"animation":{"frametime":3,"interpolate":true,"frames":[0,{"index":2,"time":5},1]}}"#,
            4,
        )
        .expect("parse mcmeta");
        assert_eq!(meta.frametime, 3);
        assert!(meta.interpolate);
        assert_eq!(meta.frames, vec![(0, None), (2, Some(5)), (1, None)]);

        // Encode a 16x32 2-frame vertical strip PNG and verify multi-frame decode
        let mut raw_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut raw_png, 16, 32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png header");
            let mut img = vec![0u8; TILE_BYTES * 2];
            img[0..4].copy_from_slice(&[12, 34, 56, 255]);
            img[TILE_BYTES..TILE_BYTES + 4].copy_from_slice(&[90, 80, 70, 255]);
            writer.write_image_data(&img).expect("png data");
        }
        let frames = decode_png_frames_16x16_rgba(&raw_png).expect("decode 2-frame strip");
        assert_eq!(frames.len(), 2);
        assert_eq!(&frames[0][0..4], &[12, 34, 56, 255]);
        assert_eq!(&frames[1][0..4], &[90, 80, 70, 255]);

        let cmaps = BiomeColormaps::default();
        let plains_grass = cmaps.grass_rgba(41);
        let badlands_grass = cmaps.grass_rgba(0);
        assert_ne!(plains_grass, badlands_grass);
    }
}
