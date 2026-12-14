//! Native `wgpu` + `winit` 3D voxel, GPU mega-buffer + `multi_draw_indexed_indirect`,
//! 3D players & mobs, target block selection outline, FPS mouse-look, and 2D Survival UI renderer
//! for Solara-Ground (Windows & Linux).

pub mod player_skin;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use ground_data::{generated_entities, generated_items, item_max_durability};
use ground_effects::ClientEffects;
use ground_particles::{Particle, ParticleWorld};
use ground_progression::ProgressionState;
use ground_ui::{
    AppScreen, ClientOptions, ContainerExtraHit, ContainerMenuKind, HudModel, KeyAction,
    MenuHitAction, MenuState, OptionsTab, QUICK_CRAFT_RECIPES, RecipeBookEntryUi,
    RecipeBookHitAction, ServerListEntry, ServerPingState, SingleplayerWorldEntry, UiSlotDisplay,
    UiVertex, build_full_ui_vertices, build_menu_ui_vertices, hit_test_container_extra,
    hit_test_container_slot, hit_test_menu, hit_test_pause_menu, hit_test_recipe_book,
    is_inside_container_panel, is_inside_recipe_book_panel,
};
use ground_world::assets::{BlockTextureAtlas, TILE_SIZE, procedural_block_color};
use ground_world::generated_blocks;
use ground_world::mesh::{PackedVoxelVertex, SectionMesh};
use ground_world::skins::{
    CAPE_HEIGHT, CAPE_WIDTH, SKIN_HEIGHT, SKIN_WIDTH, SkinModel, procedural_default_skin_64x64,
};
use player_skin::{build_player_cape_mesh, build_textured_player_mesh, skin_vertex_layout};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;
use uuid::Uuid;
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// 9-slot building block palette displayed in the client Hotbar HUD (matching Solara-Sky slots 0..=8).
pub const HUD_HOTBAR_BLOCKS: [u32; 9] = [
    generated_blocks::default_state::STONE,
    generated_blocks::default_state::COBBLESTONE,
    generated_blocks::default_state::OAK_PLANKS,
    generated_blocks::default_state::OAK_LOG,
    generated_blocks::default_state::DIRT,
    generated_blocks::default_state::GRASS_BLOCK,
    generated_blocks::default_state::SAND,
    generated_blocks::default_state::GLASS,
    generated_blocks::default_state::GLOWSTONE,
];

/// Rich item payload synced from `ground-client` to `ground-render` (damage, enchantments, potion contents, glint, custom name).
#[derive(Debug, Clone, Default)]
pub struct SceneItemStack {
    pub item_id: u32,
    pub count: u8,
    pub damage: u16,
    pub potion_id: Option<u8>,
    pub enchantments: Vec<(u8, u8)>,
    pub glint: bool,
    pub custom_name: Option<String>,
}

/// Non-blocking updates pushed from the background network & `rayon` worker to the render thread.
#[derive(Debug)]
pub enum RenderSceneUpdate {
    ReplaceSections {
        sections: Vec<WorldSectionMesh>,
        chunk_count: usize,
    },
    Entities(Vec<RemoteEntityVisual>),
    TeleportCamera {
        position: Vec3,
        yaw_rad: f32,
        pitch_rad: f32,
    },
    Vitals {
        health: f32,
        food: i32,
    },
    DayTime(i64),
    InventorySlot {
        slot: usize,
        item: SceneItemStack,
    },
    OpenScreen {
        container_id: i32,
        menu_type: i32,
        title: String,
    },
    OpenMountScreen {
        container_id: i32,
        columns: i32,
        entity_id: i32,
    },
    MountHud {
        jump_charge: Option<f32>,
        hint: Option<String>,
    },
    ContainerContent {
        container_id: i32,
        state_id: i32,
        items: Vec<SceneItemStack>,
        carried: SceneItemStack,
    },
    ContainerSlot {
        container_id: i32,
        state_id: i32,
        slot: i16,
        item: SceneItemStack,
    },
    ContainerData {
        container_id: i32,
        id: i16,
        value: i16,
    },
    ContainerClosed(i32),
    RecipeBookSettings {
        crafting_open: bool,
        crafting_filtering: bool,
        furnace_open: bool,
        furnace_filtering: bool,
    },
    RecipeBookAdd {
        entries: Vec<SceneRecipeBookEntry>,
        replace: bool,
    },
    RecipeBookRemove(Vec<u32>),
    PlaceGhostRecipe {
        container_id: i32,
        ghost_slots: Vec<(usize, u32)>,
    },
    ChatLine(String),
    TabHint(String),
    TargetBlock(Option<[i32; 3]>),
    LocalCrackOverlay(Option<([i32; 3], u8)>),
    RemoteCrackOverlay {
        breaker_id: i32,
        crack: Option<([i32; 3], u8)>,
    },
    SneakState(bool),
    BlockBreakParticles {
        pos: [i32; 3],
        state_id: u32,
    },
    LoveHeartParticles(Vec3),
    BoneMealParticles([i32; 3]),
    PotionSplashParticles {
        pos: Vec3,
        rgba: [u8; 4],
    },
    WeatherRain(bool),
    Experience {
        progress: f32,
        level: i32,
        total_xp: i32,
    },
    MobEffectUpdate {
        effect_id: u32,
        amplifier: u8,
        duration_ticks: i32,
    },
    MobEffectRemove(u32),
    FluidEnv {
        head_in_water: bool,
        head_in_lava: bool,
    },
    LocalFluidVitals {
        on_fire: bool,
        air_supply: i32,
    },
    PlayerSkin {
        entity_id: i32,
        model: SkinModel,
        skin_rgba: Vec<u8>,
        cape_rgba: Option<Vec<u8>>,
    },
    MenuServerPing {
        index: usize,
        ping: ServerPingState,
    },
    MenuWorldsUpdated(Vec<SingleplayerWorldEntry>),
    MenuConnectionStatus(String),
    MenuConnectionError(String),
    EnterWorld(Box<EnterWorldPayload>),
    DisconnectedToMenu(String),
    F3WorldInfo {
        sky_light: u8,
        block_light: u8,
        biome_name: String,
        targeted_block: Option<[i32; 3]>,
        targeted_block_name: String,
        targeted_block_props: Vec<String>,
    },
}

/// Complete initial world state pushed into `VoxelApp` when joining from Title/Singleplayer/Multiplayer.
#[derive(Debug)]
pub struct EnterWorldPayload {
    pub camera: VoxelCamera,
    pub sections: Vec<WorldSectionMesh>,
    pub entities: Vec<RemoteEntityVisual>,
    pub initial_health: (f32, i32),
    pub initial_day_time: i64,
    pub initial_inventory: [(u32, u8); 40],
    pub initial_inventory_damage: [u16; 40],
    pub initial_xp: (f32, i32, i32),
    pub initial_survival: bool,
    pub initial_chunks: usize,
    pub server_label: String,
}

#[derive(Debug, Clone)]
pub struct SceneRecipeBookEntry {
    pub id: u32,
    pub category_id: u32,
    pub result_item_id: u32,
    pub ingredients: Vec<Vec<u32>>,
    pub is_furnace: bool,
    pub width: u8,
    pub height: u8,
}

/// Non-blocking gameplay actions pushed from the `winit` window thread to the network worker.
#[derive(Debug, Clone)]
pub enum ClientWindowAction {
    TickCamera {
        eye_pos: [f64; 3],
        look_dir: [f64; 3],
        wish_xz: [f64; 2],
        jump: bool,
        sneak: bool,
        input_flags: u8,
        holding_attack: bool,
        selected_slot: usize,
        survival_physics: bool,
        yaw_deg: f32,
        pitch_deg: f32,
        dt: f64,
    },
    SelectHotbarSlot(u16),
    PrimaryAttackOrBreak {
        eye_pos: [f64; 3],
        look_dir: [f64; 3],
    },
    PlaceLook {
        eye_pos: [f64; 3],
        look_dir: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
    },
    SendChatOrCommand(String),
    RequestTabComplete(String),
    ContainerClick {
        container_id: i32,
        state_id: i32,
        slot_num: i16,
        button_num: i8,
        mode: i32,
        carried: (u32, u8),
    },
    ContainerButtonClick {
        container_id: i32,
        button_id: i32,
    },
    RenameItem {
        name: String,
    },
    ContainerClose(i32),
    PlaceRecipe {
        container_id: i32,
        recipe_id: u32,
        use_max: bool,
    },
    RecipeBookChangeSettings {
        book_type: u8,
        is_open: bool,
        is_filtering: bool,
    },
    OpenMountInventory,
    Respawn,
    SaveOptions(Box<ClientOptions>),
    SaveServerList(Vec<ServerListEntry>),
    PingServerList(Vec<(usize, String)>),
    ConnectMultiplayer {
        address: String,
    },
    LaunchSingleplayer {
        world: SingleplayerWorldEntry,
    },
    CreateAndLaunchWorld {
        name: String,
        seed: String,
        gamemode: String,
        difficulty: String,
    },
    DeleteSingleplayerWorld {
        folder_name: String,
    },
    DisconnectToMenu,
}

/// Live multiplayer channels wired into `run_voxel_window`.
pub struct LiveRenderBridge {
    pub scene_rx: Receiver<RenderSceneUpdate>,
    pub action_tx: Sender<ClientWindowAction>,
}

/// Returns the `wgpu` vertex buffer layout matching `PackedVoxelVertex` (16 bytes/vertex).
pub const fn packed_voxel_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Uint32x4];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<PackedVoxelVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

/// Exact 20-byte GPU `VkDrawIndexedIndirectCommand` / WebGPU `DrawIndexedIndirectArgs` struct.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
pub struct DrawIndexedIndirectCmd {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

const _: () = assert!(std::mem::size_of::<DrawIndexedIndirectCmd>() == 20);

#[derive(Debug, Clone, Copy)]
pub struct MegaSectionSlot {
    pub origin: Vec3,
    pub cmd: DrawIndexedIndirectCmd,
}

#[derive(Debug, Default)]
pub struct PackedMegaMesh {
    pub vertices: Vec<PackedVoxelVertex>,
    pub indices: Vec<u32>,
    pub origins: Vec<[f32; 4]>,
    pub slots: Vec<MegaSectionSlot>,
}

fn pack_mega_mesh_stream(world_sections: &[WorldSectionMesh], translucent: bool) -> PackedMegaMesh {
    let mut total_verts = 0usize;
    let mut total_indices = 0usize;
    let mut non_empty = 0usize;
    for s in world_sections {
        let (v_len, i_len) = if translucent {
            (
                s.mesh.translucent_vertices.len(),
                s.mesh.translucent_indices.len(),
            )
        } else {
            (s.mesh.vertices.len(), s.mesh.indices.len())
        };
        if i_len > 0 {
            total_verts += v_len;
            total_indices += i_len;
            non_empty += 1;
        }
    }

    let mut vertices = Vec::with_capacity(total_verts);
    let mut indices = Vec::with_capacity(total_indices);
    let mut origins = Vec::with_capacity(non_empty.max(1));
    let mut slots = Vec::with_capacity(non_empty);

    for ws in world_sections {
        let (verts_src, indices_src) = if translucent {
            (&ws.mesh.translucent_vertices, &ws.mesh.translucent_indices)
        } else {
            (&ws.mesh.vertices, &ws.mesh.indices)
        };
        if indices_src.is_empty() {
            continue;
        }
        let slot_idx = origins.len() as u32;
        let base_vertex = vertices.len() as i32;
        let first_index = indices.len() as u32;
        let index_count = indices_src.len() as u32;

        vertices.extend_from_slice(verts_src);
        indices.extend_from_slice(indices_src);
        origins.push([ws.origin.x, ws.origin.y, ws.origin.z, 0.0]);
        slots.push(MegaSectionSlot {
            origin: ws.origin,
            cmd: DrawIndexedIndirectCmd {
                index_count,
                instance_count: 1,
                first_index,
                base_vertex,
                first_instance: slot_idx,
            },
        });
    }

    if origins.is_empty() {
        origins.push([0.0, 0.0, 0.0, 0.0]);
    }

    PackedMegaMesh {
        vertices,
        indices,
        origins,
        slots,
    }
}

pub fn pack_mega_mesh_batch(world_sections: &[WorldSectionMesh]) -> PackedMegaMesh {
    pack_mega_mesh_stream(world_sections, false)
}

pub fn pack_translucent_mega_mesh_batch(world_sections: &[WorldSectionMesh]) -> PackedMegaMesh {
    pack_mega_mesh_stream(world_sections, true)
}

pub fn build_frustum_culled_indirect_cmds(
    slots: &[MegaSectionSlot],
    frustum: &Frustum,
    out_cmds: &mut Vec<DrawIndexedIndirectCmd>,
) {
    out_cmds.clear();
    for s in slots {
        if frustum.intersects_aabb(s.origin, s.origin + Vec3::splat(16.0)) {
            out_cmds.push(s.cmd);
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct EntityVertex {
    pub pos: [f32; 3],
    pub color: [u8; 4],
}

const fn entity_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<EntityVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

const fn ui_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<UiVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRS,
    }
}

/// Snapshot of a visible remote player, Overworld mob (with baby/sheared state), XP orb,
/// thrown potion, tipped arrow, or lingering `AreaEffectCloud` rendered in 3D.
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoteEntityVisual {
    pub entity_id: i32,
    pub entity_type: u32,
    pub feet_pos: Vec3,
    pub yaw_deg: f32,
    pub sneaking: bool,
    pub is_baby: bool,
    pub sheared: bool,
    pub xp_value: i32,
    pub cloud_radius: f32,
    pub effect_color: Option<[u8; 4]>,
    pub invisible: bool,
    pub glowing: bool,
    pub paddle_left: bool,
    pub paddle_right: bool,
    pub fishing_biting: bool,
    pub horse_tamed: bool,
    pub horse_variant: i32,
    pub has_saddle: bool,
    pub horse_armor_item: u32,
    pub has_chest: bool,
    pub rope_target: Option<Vec3>,
}

pub type RemotePlayerVisual = RemoteEntityVisual;

/// Active `0..=9` block-mining crack stage rendered across all 6 faces of `pos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockCrackVisual {
    pub pos: [i32; 3],
    pub stage: u8,
}

fn push_oriented_box(
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
    origin: Vec3,
    yaw_rad: f32,
    local_min: Vec3,
    local_max: Vec3,
    base_rgba: [u8; 4],
) {
    let (sy, cy) = yaw_rad.sin_cos();
    let rot = |p: Vec3| -> [f32; 3] {
        let rx = p.x * cy - p.z * sy;
        let rz = p.x * sy + p.z * cy;
        [origin.x + rx, origin.y + p.y, origin.z + rz]
    };

    let (x0, y0, z0) = (local_min.x, local_min.y, local_min.z);
    let (x1, y1, z1) = (local_max.x, local_max.y, local_max.z);

    let faces: [([Vec3; 4], f32); 6] = [
        (
            [
                Vec3::new(x0, y1, z0),
                Vec3::new(x0, y1, z1),
                Vec3::new(x1, y1, z1),
                Vec3::new(x1, y1, z0),
            ],
            1.0,
        ),
        (
            [
                Vec3::new(x0, y0, z1),
                Vec3::new(x0, y0, z0),
                Vec3::new(x1, y0, z0),
                Vec3::new(x1, y0, z1),
            ],
            0.55,
        ),
        (
            [
                Vec3::new(x0, y0, z1),
                Vec3::new(x1, y0, z1),
                Vec3::new(x1, y1, z1),
                Vec3::new(x0, y1, z1),
            ],
            0.86,
        ),
        (
            [
                Vec3::new(x1, y0, z0),
                Vec3::new(x0, y0, z0),
                Vec3::new(x0, y1, z0),
                Vec3::new(x1, y1, z0),
            ],
            0.72,
        ),
        (
            [
                Vec3::new(x1, y0, z1),
                Vec3::new(x1, y0, z0),
                Vec3::new(x1, y1, z0),
                Vec3::new(x1, y1, z1),
            ],
            0.78,
        ),
        (
            [
                Vec3::new(x0, y0, z0),
                Vec3::new(x0, y0, z1),
                Vec3::new(x0, y1, z1),
                Vec3::new(x0, y1, z0),
            ],
            0.78,
        ),
    ];

    for (quad, shade) in faces {
        let color = [
            ((f32::from(base_rgba[0]) * shade) as u8),
            ((f32::from(base_rgba[1]) * shade) as u8),
            ((f32::from(base_rgba[2]) * shade) as u8),
            base_rgba[3],
        ];
        let base = verts.len() as u32;
        for corner in quad {
            verts.push(EntityVertex {
                pos: rot(corner),
                color,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emits clean-room progressive `0..=9` fracture bars across all 6 faces of `pos`.
fn push_block_crack_overlay(
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
    pos: [i32; 3],
    stage: u8,
) {
    let clamped = stage.min(9);
    let span = 0.16 + (f32::from(clamped) * 0.088); // 0.16 at stage 0 -> 0.952 at stage 9
    let half = span * 0.5;
    let bar = 0.032 + (f32::from(clamped) * 0.004);
    let eps = 0.003f32;
    let crack_rgba = [18, 20, 26, 205 + clamped * 4];
    let origin = Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32);

    // Primary cross + progressive stage ribs on all 6 cube faces
    let offsets: &[f32] = match clamped {
        0..=2 => &[0.0],
        3..=5 => &[-0.18, 0.18],
        6..=7 => &[-0.26, 0.0, 0.26],
        _ => &[-0.32, -0.11, 0.11, 0.32],
    };

    for &off in offsets {
        let u0 = (0.5 - half).clamp(0.03, 0.97);
        let u1 = (0.5 + half).clamp(0.03, 0.97);
        let v0 = (0.5 + off - bar * 0.5).clamp(0.03, 0.97);
        let v1 = (0.5 + off + bar * 0.5).clamp(0.03, 0.97);

        // Top (+Y) & Bottom (-Y)
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(u0, 1.0, v0),
            Vec3::new(u1, 1.0 + eps, v1),
            crack_rgba,
        );
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(v0, 1.0, u0),
            Vec3::new(v1, 1.0 + eps, u1),
            crack_rgba,
        );
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(u0, -eps, v0),
            Vec3::new(u1, 0.0, v1),
            crack_rgba,
        );
        // South (+Z) & North (-Z)
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(u0, v0, 1.0),
            Vec3::new(u1, v1, 1.0 + eps),
            crack_rgba,
        );
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(v0, u0, 1.0),
            Vec3::new(v1, u1, 1.0 + eps),
            crack_rgba,
        );
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(u0, v0, -eps),
            Vec3::new(u1, v1, 0.0),
            crack_rgba,
        );
        // East (+X) & West (-X)
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(1.0, v0, u0),
            Vec3::new(1.0 + eps, v1, u1),
            crack_rgba,
        );
        push_oriented_box(
            verts,
            indices,
            origin,
            0.0,
            Vec3::new(-eps, v0, u0),
            Vec3::new(0.0, v1, u1),
            crack_rgba,
        );
    }
}

/// Builds a batched 3D mesh for all visible remote players, optional `F5` local player,
/// 8 Overworld mob species, 3D particles & rain streaks, target-block wireframe, and `0..=9` crack overlays!
pub fn build_scene_entities_particles_and_outline_mesh_with_cracks(
    entities: &[RemoteEntityVisual],
    local_player: Option<RemoteEntityVisual>,
    particles: &[Particle],
    target_block: Option<[i32; 3]>,
    cracks: &[BlockCrackVisual],
) -> (Vec<EntityVertex>, Vec<u32>) {
    let mut verts =
        Vec::with_capacity(entities.len() * 144 + particles.len() * 24 + cracks.len() * 192 + 432);
    let mut indices =
        Vec::with_capacity(entities.len() * 216 + particles.len() * 36 + cracks.len() * 288 + 648);

    for e in entities.iter().chain(local_player.as_ref()) {
        if e.invisible && !e.glowing {
            continue;
        }
        let yaw_rad = e.yaw_deg.to_radians();
        match e.entity_type {
            generated_entities::id::FISHING_BOBBER => {
                let dip = if e.fishing_biting { -0.09 } else { 0.0 };
                let p = e.feet_pos + Vec3::new(0.0, dip, 0.0);
                // White lower float + Crimson red upper cork
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    p,
                    0.0,
                    Vec3::new(-0.08, 0.0, -0.08),
                    Vec3::new(0.08, 0.09, 0.08),
                    [242, 244, 248, 255],
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    p,
                    0.0,
                    Vec3::new(-0.085, 0.09, -0.085),
                    Vec3::new(0.085, 0.18, 0.085),
                    if e.fishing_biting {
                        [255, 76, 68, 255]
                    } else {
                        [212, 42, 38, 255]
                    },
                );
            }
            generated_entities::id::LEASH_KNOT => {
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    0.0,
                    Vec3::new(-0.12, 0.0, -0.12),
                    Vec3::new(0.12, 0.34, 0.12),
                    [188, 146, 86, 255],
                );
            }
            t if ground_data::is_boat_entity_type(t) => {
                let hull_color: [u8; 4] = match t {
                    generated_entities::id::SPRUCE_BOAT
                    | generated_entities::id::SPRUCE_CHEST_BOAT => [116, 86, 48, 255],
                    generated_entities::id::BIRCH_BOAT
                    | generated_entities::id::BIRCH_CHEST_BOAT => [206, 192, 132, 255],
                    generated_entities::id::JUNGLE_BOAT
                    | generated_entities::id::JUNGLE_CHEST_BOAT => [168, 122, 86, 255],
                    generated_entities::id::ACACIA_BOAT
                    | generated_entities::id::ACACIA_CHEST_BOAT => [174, 96, 54, 255],
                    generated_entities::id::CHERRY_BOAT
                    | generated_entities::id::CHERRY_CHEST_BOAT => [226, 174, 178, 255],
                    generated_entities::id::DARK_OAK_BOAT
                    | generated_entities::id::DARK_OAK_CHEST_BOAT => [74, 48, 26, 255],
                    generated_entities::id::MANGROVE_BOAT
                    | generated_entities::id::MANGROVE_CHEST_BOAT => [124, 58, 52, 255],
                    generated_entities::id::PALE_OAK_BOAT
                    | generated_entities::id::PALE_OAK_CHEST_BOAT => [224, 218, 214, 255],
                    _ => [162, 130, 78, 255],
                };
                let trim_color = [
                    hull_color[0].saturating_sub(26),
                    hull_color[1].saturating_sub(24),
                    hull_color[2].saturating_sub(20),
                    255,
                ];
                // Boat bottom + port/starboard/bow/stern walls
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.62, 0.0, -0.82),
                    Vec3::new(0.62, 0.14, 0.82),
                    trim_color,
                );
                for &(mx0, mx1, mz0, mz1) in &[
                    (-0.66, -0.52, -0.82, 0.82),
                    (0.52, 0.66, -0.82, 0.82),
                    (-0.52, 0.52, -0.86, -0.70),
                    (-0.52, 0.52, 0.70, 0.86),
                ] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(mx0, 0.14, mz0),
                        Vec3::new(mx1, 0.52, mz1),
                        hull_color,
                    );
                }
                // Left & Right Paddles (`DATA_ID_PADDLE_LEFT / RIGHT`)
                let l_off = if e.paddle_left { 0.24 } else { 0.0 };
                let r_off = if e.paddle_right { 0.24 } else { 0.0 };
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.98, 0.26, -0.10 + l_off),
                    Vec3::new(-0.56, 0.36, 0.48 + l_off),
                    trim_color,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(0.56, 0.26, -0.10 + r_off),
                    Vec3::new(0.98, 0.36, 0.48 + r_off),
                    trim_color,
                );
                if ground_data::is_chest_boat_entity_type(t) {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(-0.34, 0.16, -0.62),
                        Vec3::new(0.34, 0.76, -0.02),
                        [172, 122, 54, 255],
                    );
                }
            }
            t if ground_data::is_minecart_entity_type(t) => {
                let iron = [92, 98, 108, 255];
                let iron_dark = [58, 62, 70, 255];
                // Bottom floor + 4 iron tub walls + 4 wheels
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.46, 0.08, -0.54),
                    Vec3::new(0.46, 0.20, 0.54),
                    iron_dark,
                );
                for &(mx0, mx1, mz0, mz1) in &[
                    (-0.48, -0.38, -0.54, 0.54),
                    (0.38, 0.48, -0.54, 0.54),
                    (-0.38, 0.38, -0.56, -0.46),
                    (-0.38, 0.38, 0.46, 0.56),
                ] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(mx0, 0.20, mz0),
                        Vec3::new(mx1, 0.68, mz1),
                        iron,
                    );
                }
                for &(wx, wz) in &[(-0.44, -0.36), (0.34, -0.36), (-0.44, 0.24), (0.34, 0.24)] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(wx, 0.0, wz),
                        Vec3::new(wx + 0.10, 0.14, wz + 0.14),
                        [34, 36, 40, 255],
                    );
                }
                match t {
                    generated_entities::id::CHEST_MINECART => {
                        push_oriented_box(
                            &mut verts,
                            &mut indices,
                            e.feet_pos,
                            yaw_rad,
                            Vec3::new(-0.34, 0.22, -0.34),
                            Vec3::new(0.34, 0.86, 0.34),
                            [174, 122, 54, 255],
                        );
                    }
                    generated_entities::id::FURNACE_MINECART => {
                        push_oriented_box(
                            &mut verts,
                            &mut indices,
                            e.feet_pos,
                            yaw_rad,
                            Vec3::new(-0.34, 0.22, -0.34),
                            Vec3::new(0.34, 0.86, 0.34),
                            [116, 118, 124, 255],
                        );
                    }
                    generated_entities::id::TNT_MINECART => {
                        push_oriented_box(
                            &mut verts,
                            &mut indices,
                            e.feet_pos,
                            yaw_rad,
                            Vec3::new(-0.34, 0.22, -0.34),
                            Vec3::new(0.34, 0.86, 0.34),
                            [210, 58, 48, 255],
                        );
                    }
                    generated_entities::id::HOPPER_MINECART => {
                        push_oriented_box(
                            &mut verts,
                            &mut indices,
                            e.feet_pos,
                            yaw_rad,
                            Vec3::new(-0.36, 0.22, -0.36),
                            Vec3::new(0.36, 0.82, 0.36),
                            [66, 68, 76, 255],
                        );
                    }
                    _ => {}
                }
            }
            t if ground_data::is_equine_entity_type(t) => {
                let coat: [u8; 4] = match t {
                    generated_entities::id::DONKEY => [128, 118, 108, 255],
                    generated_entities::id::MULE => [116, 78, 52, 255],
                    generated_entities::id::SKELETON_HORSE => [212, 212, 204, 255],
                    generated_entities::id::ZOMBIE_HORSE => [94, 134, 72, 255],
                    _ => match e.horse_variant & 0xFF {
                        0 => [238, 238, 240, 255],
                        1 => [214, 184, 138, 255],
                        2 => [164, 92, 50, 255],
                        3 => [112, 74, 42, 255],
                        4 => [42, 42, 46, 255],
                        5 => [168, 168, 174, 255],
                        _ => [68, 46, 32, 255],
                    },
                };
                let mane = [
                    coat[0].saturating_sub(36),
                    coat[1].saturating_sub(34),
                    coat[2].saturating_sub(30),
                    255,
                ];
                let bs = if e.is_baby { 0.56f32 } else { 1.0 };
                // 4 tall equine legs
                for &(lx, lz) in &[(-0.24, -0.58), (0.10, -0.58), (-0.24, 0.42), (0.10, 0.42)] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(lx * bs, 0.0, lz * bs),
                        Vec3::new((lx + 0.14) * bs, 0.72 * bs, (lz + 0.14) * bs),
                        mane,
                    );
                }
                // Equine torso
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.30 * bs, 0.70 * bs, -0.66 * bs),
                    Vec3::new(0.30 * bs, 1.32 * bs, 0.64 * bs),
                    coat,
                );
                // Neck + Elongated Head + Ears
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.18 * bs, 1.16 * bs, 0.36 * bs),
                    Vec3::new(0.18 * bs, 1.72 * bs, 0.72 * bs),
                    coat,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.18 * bs, 1.56 * bs, 0.48 * bs),
                    Vec3::new(0.18 * bs, 1.94 * bs, 1.06 * bs),
                    coat,
                );
                // Ears (longer for Donkey/Mule)
                let ear_h = if matches!(
                    t,
                    generated_entities::id::DONKEY | generated_entities::id::MULE
                ) {
                    2.22
                } else {
                    2.08
                };
                for &ex in &[-0.16f32, 0.06] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(ex * bs, 1.92 * bs, 0.50 * bs),
                        Vec3::new((ex + 0.09) * bs, ear_h * bs, 0.60 * bs),
                        mane,
                    );
                }
                // Mane & Tail
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.07 * bs, 1.24 * bs, 0.28 * bs),
                    Vec3::new(0.07 * bs, 1.96 * bs, 0.44 * bs),
                    mane,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.07 * bs, 0.66 * bs, -0.82 * bs),
                    Vec3::new(0.07 * bs, 1.24 * bs, -0.66 * bs),
                    mane,
                );
                // Leather Saddle
                if e.has_saddle {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(-0.32 * bs, 1.18 * bs, -0.22 * bs),
                        Vec3::new(0.32 * bs, 1.38 * bs, 0.24 * bs),
                        [142, 68, 32, 255],
                    );
                }
                // Horse Armor Barding
                if e.horse_armor_item > 0 {
                    let armor_rgba = match e.horse_armor_item {
                        generated_items::id::COPPER_HORSE_ARMOR => [212, 126, 78, 255],
                        generated_items::id::IRON_HORSE_ARMOR => [210, 216, 224, 255],
                        generated_items::id::GOLDEN_HORSE_ARMOR => [246, 212, 68, 255],
                        generated_items::id::DIAMOND_HORSE_ARMOR => [74, 232, 222, 255],
                        generated_items::id::NETHERITE_HORSE_ARMOR => [66, 58, 66, 255],
                        _ => [146, 94, 52, 255],
                    };
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(-0.33 * bs, 0.84 * bs, -0.64 * bs),
                        Vec3::new(0.33 * bs, 1.34 * bs, 0.66 * bs),
                        armor_rgba,
                    );
                }
                // Donkey / Mule Chest Saddlebags
                if e.has_chest {
                    for &cx in &[-0.44f32, 0.30] {
                        push_oriented_box(
                            &mut verts,
                            &mut indices,
                            e.feet_pos,
                            yaw_rad,
                            Vec3::new(cx * bs, 0.80 * bs, -0.52 * bs),
                            Vec3::new((cx + 0.14) * bs, 1.24 * bs, -0.10 * bs),
                            [168, 120, 58, 255],
                        );
                    }
                }
            }
            generated_entities::id::ARROW => {
                let fletching = e.effect_color.unwrap_or([246, 248, 252, 255]);
                // 3D wooden shaft + steel arrowhead + tinted/white feather fletching!
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.025, -0.025, -0.34),
                    Vec3::new(0.025, 0.025, 0.24),
                    [168, 126, 72, 255],
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.045, -0.045, 0.24),
                    Vec3::new(0.045, 0.045, 0.36),
                    [210, 218, 228, 255],
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.06, -0.06, -0.40),
                    Vec3::new(0.06, 0.06, -0.30),
                    fletching,
                );
            }
            generated_entities::id::SPLASH_POTION | generated_entities::id::LINGERING_POTION => {
                let c = e.effect_color.unwrap_or([120, 175, 250, 255]);
                let spin = (e.entity_id as f32) * 0.7 + e.yaw_deg.to_radians();
                let pos = e.feet_pos + Vec3::new(0.0, 0.14, 0.0);
                // Glass body filled with colored potion + cork neck
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    pos,
                    spin,
                    Vec3::new(-0.11, -0.11, -0.11),
                    Vec3::new(0.11, 0.10, 0.11),
                    c,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    pos,
                    spin,
                    Vec3::new(-0.05, 0.10, -0.05),
                    Vec3::new(0.05, 0.18, 0.05),
                    [224, 236, 248, 230],
                );
            }
            generated_entities::id::AREA_EFFECT_CLOUD => {
                let c = e.effect_color.unwrap_or([150, 195, 248, 170]);
                let r = e.cloud_radius.clamp(0.25, 6.0);
                // Luminous translucent potion mist disc resting above impact ground
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos + Vec3::new(0.0, 0.04, 0.0),
                    0.0,
                    Vec3::new(-r * 0.72, 0.0, -r * 0.72),
                    Vec3::new(r * 0.72, 0.10, r * 0.72),
                    [c[0], c[1], c[2], 145],
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos + Vec3::new(0.0, 0.04, 0.0),
                    std::f32::consts::FRAC_PI_4,
                    Vec3::new(-r * 0.65, 0.02, -r * 0.65),
                    Vec3::new(r * 0.65, 0.12, r * 0.65),
                    [c[0], c[1], c[2], 110],
                );
            }
            generated_entities::id::EXPERIENCE_ORB => {
                // Glowing pulsing lime-yellow 3D Experience Orb scaled by xp_value
                let size_factor = match e.xp_value {
                    ..=2 => 0.11f32,
                    3..=6 => 0.15,
                    7..=16 => 0.19,
                    _ => 0.24,
                };
                let spin = (e.entity_id as f32) * 0.9 + e.yaw_deg.to_radians();
                let orb_pos = e.feet_pos + Vec3::new(0.0, size_factor + 0.10, 0.0);
                // Bright yellow-white core
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    orb_pos,
                    spin,
                    Vec3::splat(-size_factor * 0.62),
                    Vec3::splat(size_factor * 0.62),
                    [236, 255, 118, 255],
                );
                // Luminous green translucent outer aura
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    orb_pos,
                    -spin * 0.6,
                    Vec3::splat(-size_factor),
                    Vec3::splat(size_factor),
                    [112, 248, 86, 175],
                );
            }
            generated_entities::id::ITEM => {
                let spin = (e.entity_id as f32) * 0.75 + e.yaw_deg.to_radians();
                let loot_pos = e.feet_pos + Vec3::new(0.0, 0.16, 0.0);
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    loot_pos,
                    spin,
                    Vec3::new(-0.14, 0.0, -0.14),
                    Vec3::new(0.14, 0.28, 0.14),
                    [246, 214, 92, 255],
                );
            }
            generated_entities::id::CHICKEN => {
                let feathers = [248, 248, 250, 255];
                let beak = [232, 168, 42, 255];
                let wattle = [214, 48, 48, 255];
                let bs = if e.is_baby { 0.50f32 } else { 1.0 };
                let hs = if e.is_baby { 0.78f32 } else { 1.0 };
                for &lx in &[-0.09, 0.05] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(lx * bs, 0.0, -0.04 * bs),
                        Vec3::new((lx + 0.04) * bs, 0.24 * bs, 0.04 * bs),
                        beak,
                    );
                }
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.18 * bs, 0.24 * bs, -0.22 * bs),
                    Vec3::new(0.18 * bs, 0.52 * bs, 0.22 * bs),
                    feathers,
                );
                let head_base_y = 0.44 * bs;
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.12 * hs, head_base_y, 0.14 * bs),
                    Vec3::new(0.12 * hs, head_base_y + 0.26 * hs, 0.14 * bs + 0.20 * hs),
                    feathers,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.08 * hs, head_base_y + 0.08 * hs, 0.14 * bs + 0.20 * hs),
                    Vec3::new(0.08 * hs, head_base_y + 0.16 * hs, 0.14 * bs + 0.30 * hs),
                    beak,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.05 * hs, head_base_y, 0.14 * bs + 0.20 * hs),
                    Vec3::new(0.05 * hs, head_base_y + 0.08 * hs, 0.14 * bs + 0.26 * hs),
                    wattle,
                );
            }
            generated_entities::id::PIG
            | generated_entities::id::COW
            | generated_entities::id::SHEEP => {
                let (coat, head_c, leg_h, body_half_w) = match e.entity_type {
                    generated_entities::id::PIG => {
                        ([242, 168, 178, 255], [246, 178, 186, 255], 0.35, 0.32)
                    }
                    generated_entities::id::COW => {
                        ([92, 62, 42, 255], [120, 88, 66, 255], 0.50, 0.32)
                    }
                    _ => {
                        if e.sheared {
                            ([220, 196, 172, 255], [214, 192, 168, 255], 0.45, 0.24)
                        } else {
                            ([242, 242, 246, 255], [214, 192, 168, 255], 0.45, 0.34)
                        }
                    }
                };
                let bs = if e.is_baby { 0.50f32 } else { 1.0 };
                let hs = if e.is_baby { 0.78f32 } else { 1.0 };
                let lh = leg_h * bs;
                // 4 legs
                for &(lx, lz) in &[(-0.22, -0.30), (0.10, -0.30), (-0.22, 0.22), (0.10, 0.22)] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(lx * bs, 0.0, lz * bs),
                        Vec3::new((lx + 0.14) * bs, lh, (lz + 0.14) * bs),
                        head_c,
                    );
                }
                // Body
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-body_half_w * bs, lh, -0.42 * bs),
                    Vec3::new(body_half_w * bs, lh + 0.48 * bs, 0.42 * bs),
                    coat,
                );
                // Head (proportionally larger on babies like Vanilla!)
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.22 * hs, lh + 0.22 * bs, 0.36 * bs),
                    Vec3::new(0.22 * hs, lh + 0.22 * bs + 0.40 * hs, 0.36 * bs + 0.36 * hs),
                    head_c,
                );
            }
            generated_entities::id::CREEPER => {
                let creeper_green = [74, 168, 66, 255];
                let creeper_dark = [52, 128, 46, 255];
                for &(lx, lz) in &[(-0.24, -0.24), (0.04, -0.24), (-0.24, 0.06), (0.04, 0.06)] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(lx, 0.0, lz),
                        Vec3::new(lx + 0.20, 0.38, lz + 0.18),
                        creeper_dark,
                    );
                }
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.22, 0.38, -0.14),
                    Vec3::new(0.22, 1.22, 0.14),
                    creeper_green,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 1.22, -0.25),
                    Vec3::new(0.25, 1.72, 0.25),
                    creeper_green,
                );
            }
            generated_entities::id::SKELETON => {
                let bone = [226, 224, 214, 255];
                let rib = [194, 192, 182, 255];
                for &lx in &[-0.16, 0.06] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(lx, 0.0, -0.06),
                        Vec3::new(lx + 0.10, 0.76, 0.06),
                        bone,
                    );
                }
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.22, 0.76, -0.10),
                    Vec3::new(0.22, 1.48, 0.10),
                    rib,
                );
                for &ax in &[-0.34, 0.22] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(ax, 1.24, 0.0),
                        Vec3::new(ax + 0.12, 1.46, 0.62),
                        bone,
                    );
                }
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.24, 1.48, -0.24),
                    Vec3::new(0.24, 1.96, 0.24),
                    bone,
                );
            }
            generated_entities::id::SPIDER => {
                let chitin = [48, 42, 46, 255];
                let eyes = [224, 36, 36, 255];
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.32, 0.22, -0.52),
                    Vec3::new(0.32, 0.66, 0.08),
                    chitin,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.24, 0.24, 0.08),
                    Vec3::new(0.24, 0.62, 0.48),
                    chitin,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.18, 0.40, 0.48),
                    Vec3::new(0.18, 0.52, 0.53),
                    eyes,
                );
                for &lz in &[-0.36, -0.14, 0.08, 0.28] {
                    push_oriented_box(
                        &mut verts,
                        &mut indices,
                        e.feet_pos,
                        yaw_rad,
                        Vec3::new(-0.68, 0.04, lz),
                        Vec3::new(0.68, 0.16, lz + 0.09),
                        chitin,
                    );
                }
            }
            generated_entities::id::ZOMBIE => {
                let green_skin = [92, 152, 82, 255];
                let shirt = [56, 146, 162, 255];
                let pants = [62, 58, 132, 255];
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 0.0, -0.125),
                    Vec3::new(0.25, 0.75, 0.125),
                    pants,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 0.75, -0.125),
                    Vec3::new(0.25, 1.50, 0.125),
                    shirt,
                );
                // Zombie outstretched arms (+Z)
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.50, 1.25, 0.0),
                    Vec3::new(-0.25, 1.50, 0.68),
                    green_skin,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(0.25, 1.25, 0.0),
                    Vec3::new(0.50, 1.50, 0.68),
                    green_skin,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 1.45, -0.25),
                    Vec3::new(0.25, 1.95, 0.25),
                    green_skin,
                );
            }
            _ => {
                let hue = (e.entity_id.unsigned_abs().wrapping_mul(2654435761)) & 0xFF;
                let tunic = [
                    48 + ((hue & 0x3F) as u8),
                    156 + (((hue >> 2) & 0x3F) as u8),
                    188,
                    255,
                ];
                let skin = [226, 178, 146, 255];
                let trousers = [58, 66, 128, 255];
                let crouch_drop = if e.sneaking { 0.25 } else { 0.0 };
                let leg_top = 0.75 - crouch_drop * 0.4;

                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 0.0, -0.125),
                    Vec3::new(0.0, leg_top, 0.125),
                    trousers,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(0.0, 0.0, -0.125),
                    Vec3::new(0.25, leg_top, 0.125),
                    trousers,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, leg_top, -0.125),
                    Vec3::new(0.25, 1.50 - crouch_drop, 0.125),
                    tunic,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.50, leg_top, -0.125),
                    Vec3::new(-0.25, 1.50 - crouch_drop, 0.125),
                    tunic,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(0.25, leg_top, -0.125),
                    Vec3::new(0.50, 1.50 - crouch_drop, 0.125),
                    tunic,
                );
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    e.feet_pos,
                    yaw_rad,
                    Vec3::new(-0.25, 1.35 - crouch_drop, -0.25),
                    Vec3::new(0.25, 1.85 - crouch_drop, 0.25),
                    skin,
                );
            }
        }

        // Phase 20: 3D Connecting Rope (Fishing Line from bobber to hand / Leash from mob to holder)
        if let Some(target) = e.rope_target {
            let is_fishing = e.entity_type == generated_entities::id::FISHING_BOBBER;
            let start = e.feet_pos + Vec3::new(0.0, if is_fishing { 0.16 } else { 0.85 }, 0.0);
            let color = if is_fishing {
                [42, 46, 52, 255]
            } else {
                [192, 150, 88, 255]
            };
            let segments = 6usize;
            for i in 0..segments {
                let t0 = (i as f32) / (segments as f32);
                let t1 = ((i + 1) as f32) / (segments as f32);
                let sag0 = (t0 * std::f32::consts::PI).sin() * if is_fishing { 0.22 } else { 0.18 };
                let sag1 = (t1 * std::f32::consts::PI).sin() * if is_fishing { 0.22 } else { 0.18 };
                let p0 = start.lerp(target, t0) - Vec3::new(0.0, sag0, 0.0);
                let p1 = start.lerp(target, t1) - Vec3::new(0.0, sag1, 0.0);
                let mid = (p0 + p1) * 0.5;
                let half = ((p1 - p0).length() * 0.5).max(0.04);
                let d = (p1 - p0).normalize_or_zero();
                let seg_yaw = d.x.atan2(d.z);
                push_oriented_box(
                    &mut verts,
                    &mut indices,
                    mid,
                    seg_yaw,
                    Vec3::new(-0.025, -0.025, -half),
                    Vec3::new(0.025, 0.025, half),
                    color,
                );
            }
        }
    }

    // 12-edge 3D target block wireframe box
    if let Some([bx, by, bz]) = target_block {
        let base = Vec3::new(bx as f32 - 0.004, by as f32 - 0.004, bz as f32 - 0.004);
        let s = 1.008f32;
        let t = 0.016f32;
        let wire = [16, 18, 22, 235];

        // 4 X-edges
        for &(ey, ez) in &[(0.0, 0.0), (s - t, 0.0), (0.0, s - t), (s - t, s - t)] {
            push_oriented_box(
                &mut verts,
                &mut indices,
                base,
                0.0,
                Vec3::new(0.0, ey, ez),
                Vec3::new(s, ey + t, ez + t),
                wire,
            );
        }
        // 4 Y-edges
        for &(ex, ez) in &[(0.0, 0.0), (s - t, 0.0), (0.0, s - t), (s - t, s - t)] {
            push_oriented_box(
                &mut verts,
                &mut indices,
                base,
                0.0,
                Vec3::new(ex, 0.0, ez),
                Vec3::new(ex + t, s, ez + t),
                wire,
            );
        }
        // 4 Z-edges
        for &(ex, ey) in &[(0.0, 0.0), (s - t, 0.0), (0.0, s - t), (s - t, s - t)] {
            push_oriented_box(
                &mut verts,
                &mut indices,
                base,
                0.0,
                Vec3::new(ex, ey, 0.0),
                Vec3::new(ex + t, ey + t, s),
                wire,
            );
        }
    }

    // 3D voxel block-break shards, melee hit sparks & falling Overworld rain streaks
    for p in particles {
        push_oriented_box(
            &mut verts,
            &mut indices,
            p.pos,
            0.0,
            -p.half_extents,
            p.half_extents,
            p.color,
        );
    }

    // Progressive 0..=9 3D mining crack overlays (local & remote breakers)
    for c in cracks {
        push_block_crack_overlay(&mut verts, &mut indices, c.pos, c.stage);
    }

    (verts, indices)
}

/// Builds a batched 3D mesh for all visible remote players, optional `F5` local player,
/// 8 Overworld mob species, 3D particles & rain streaks, and target-block selection wireframe!
pub fn build_scene_entities_particles_and_outline_mesh(
    entities: &[RemoteEntityVisual],
    local_player: Option<RemoteEntityVisual>,
    particles: &[Particle],
    target_block: Option<[i32; 3]>,
) -> (Vec<EntityVertex>, Vec<u32>) {
    build_scene_entities_particles_and_outline_mesh_with_cracks(
        entities,
        local_player,
        particles,
        target_block,
        &[],
    )
}

/// Builds a batched 3D mesh for entities and optional target-block wireframe.
pub fn build_entities_and_outline_mesh(
    entities: &[RemoteEntityVisual],
    target_block: Option<[i32; 3]>,
) -> (Vec<EntityVertex>, Vec<u32>) {
    build_scene_entities_particles_and_outline_mesh(entities, None, &[], target_block)
}

pub fn build_remote_players_mesh(players: &[RemoteEntityVisual]) -> (Vec<EntityVertex>, Vec<u32>) {
    build_entities_and_outline_mesh(players, None)
}

/// First-person 3D voxel camera producing `[0, 1]` depth view-projection matrices for `wgpu`.
#[derive(Debug, Clone)]
pub struct VoxelCamera {
    pub position: Vec3,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub fov_y_rad: f32,
    pub aspect: f32,
    pub z_near: f32,
    pub z_far: f32,
}

impl Default for VoxelCamera {
    fn default() -> Self {
        Self {
            position: Vec3::new(8.0, -56.0, 8.0),
            yaw_rad: 0.0,
            pitch_rad: -0.25,
            fov_y_rad: 70.0_f32.to_radians(),
            aspect: 16.0 / 9.0,
            z_near: 0.05,
            z_far: 512.0,
        }
    }
}

impl VoxelCamera {
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw_rad.sin_cos();
        let (sp, cp) = self.pitch_rad.sin_cos();
        Vec3::new(cy * cp, sp, sy * cp).normalize()
    }

    pub fn forward_xz(&self) -> Vec3 {
        let (sy, cy) = self.yaw_rad.sin_cos();
        Vec3::new(cy, 0.0, sy).normalize()
    }

    pub fn right_xz(&self) -> Vec3 {
        let (sy, cy) = self.yaw_rad.sin_cos();
        Vec3::new(-sy, 0.0, cy).normalize()
    }

    pub fn view_proj_matrix(&self) -> Mat4 {
        let dir = self.forward();
        let view = Mat4::look_to_rh(self.position, dir, Vec3::Y);
        let proj = Mat4::perspective_rh(self.fov_y_rad, self.aspect, self.z_near, self.z_far);
        proj * view
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    pub fn from_view_proj(vp: Mat4) -> Self {
        let r0 = vp.row(0);
        let r1 = vp.row(1);
        let r2 = vp.row(2);
        let r3 = vp.row(3);

        let raw = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2];
        let mut planes = [Vec4::ZERO; 6];
        for (i, p) in raw.into_iter().enumerate() {
            let inv_len = p.truncate().length().recip();
            planes[i] = p * inv_len;
        }
        Self { planes }
    }

    #[inline]
    pub fn intersects_aabb(&self, min: Vec3, max: Vec3) -> bool {
        for plane in &self.planes {
            let px = if plane.x >= 0.0 { max.x } else { min.x };
            let py = if plane.y >= 0.0 { max.y } else { min.y };
            let pz = if plane.z >= 0.0 { max.z } else { min.z };
            if plane.x * px + plane.y * py + plane.z * pz + plane.w < 0.0 {
                return false;
            }
        }
        true
    }
}

pub fn preferred_backends() -> wgpu::Backends {
    wgpu::Backends::VULKAN | wgpu::Backends::DX12
}

#[derive(Debug, Clone)]
pub struct WorldSectionMesh {
    pub origin: Vec3,
    pub mesh: SectionMesh,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniformRaw {
    view_proj: [[f32; 4]; 4],
    camera_pos_fog: [f32; 4],
    sky_fog_sun: [f32; 4],
}

/// Computes dynamic Overworld `(sky_rgb, sunlight_multiplier)` from MC `26.3` `day_time` (`0..24000`).
pub fn compute_sky_fog_and_sun(day_time_ticks: i64) -> ([f32; 3], f32) {
    let t = (day_time_ticks.rem_euclid(24_000) as f32) / 24_000.0;
    // t=0.0 (06:00 dawn), t=0.25 (12:00 noon), t=0.52 (sunset), t=0.75 (midnight)
    if t < 0.45 {
        ([0.20, 0.44, 0.96], 1.0)
    } else if t < 0.56 {
        let k = (t - 0.45) / 0.11;
        (
            [0.20 + 0.62 * k, 0.44 - 0.10 * k, 0.96 - 0.58 * k],
            1.0 - 0.45 * k,
        )
    } else if t < 0.64 {
        let k = (t - 0.56) / 0.08;
        (
            [0.82 - 0.78 * k, 0.34 - 0.29 * k, 0.38 - 0.24 * k],
            0.55 - 0.33 * k,
        )
    } else if t < 0.92 {
        ([0.04, 0.05, 0.14], 0.22)
    } else {
        let k = (t - 0.92) / 0.08;
        (
            [0.04 + 0.16 * k, 0.05 + 0.39 * k, 0.14 + 0.82 * k],
            0.22 + 0.78 * k,
        )
    }
}

/// Resolves zero-allocation `UiSlotDisplay` metadata & clean-room colors for any MC `26.3` item ID!
pub fn ui_slot_for_item(item_id: u32, count: u8) -> UiSlotDisplay {
    ui_slot_for_item_damaged(item_id, count, 0)
}

/// Resolves zero-allocation `UiSlotDisplay` metadata including `damage` and `max_damage` durability bar info!
pub fn ui_slot_for_item_damaged(item_id: u32, count: u8, damage: u16) -> UiSlotDisplay {
    if item_id == 0 || count == 0 {
        return UiSlotDisplay::default();
    }
    let max_damage = item_max_durability(item_id).unwrap_or(0);
    let Some(def) = generated_items::by_id(item_id) else {
        return UiSlotDisplay {
            item_id,
            count,
            damage,
            max_damage,
            label: "item",
            top_color: [180, 180, 190, 255],
            side_color: [140, 140, 150, 255],
            ..Default::default()
        };
    };
    let short = def.key.strip_prefix("minecraft:").unwrap_or(def.key);
    if let Some(st) = generated_blocks::BLOCK_RANGES
        .iter()
        .find(|r| r.name == def.key)
        .map(|r| r.default_state_id)
    {
        return UiSlotDisplay {
            item_id,
            count,
            damage,
            max_damage,
            label: short,
            top_color: procedural_block_color(st, true),
            side_color: procedural_block_color(st, false),
            ..Default::default()
        };
    }
    let (top_color, side_color) = if short.contains("diamond") {
        ([110, 246, 238, 255], [72, 198, 192, 255])
    } else if short == "lapis_lazuli" {
        ([48, 92, 232, 255], [32, 62, 184, 255])
    } else if short == "enchanted_book" || short == "book" {
        ([146, 98, 56, 255], [116, 74, 42, 255])
    } else if short.contains("iron") || short == "shears" {
        ([228, 232, 238, 255], [178, 184, 192, 255])
    } else if short.contains("gold") || short == "wheat" {
        ([250, 216, 86, 255], [212, 168, 48, 255])
    } else if short == "carrot" {
        ([244, 134, 42, 255], [212, 102, 28, 255])
    } else if short == "potato" || short == "baked_potato" {
        ([214, 168, 96, 255], [178, 134, 68, 255])
    } else if short.contains("beetroot") {
        ([188, 56, 72, 255], [148, 38, 54, 255])
    } else if short.contains("seeds") {
        ([116, 178, 62, 255], [88, 142, 44, 255])
    } else if short == "bone_meal" {
        ([242, 240, 232, 255], [212, 208, 196, 255])
    } else if short.contains("stone_") {
        ([156, 158, 164, 255], [116, 118, 124, 255])
    } else if short.contains("wooden_") || short == "stick" {
        ([182, 142, 86, 255], [138, 102, 58, 255])
    } else if short == "coal" {
        ([54, 54, 60, 255], [36, 36, 42, 255])
    } else if short.contains("bread") || short.contains("cooked") {
        ([218, 152, 74, 255], [172, 108, 46, 255])
    } else {
        ([226, 116, 106, 255], [182, 82, 74, 255])
    };
    UiSlotDisplay {
        item_id,
        count,
        damage,
        max_damage,
        label: short,
        top_color,
        side_color,
        enchanted: short == "enchanted_book",
        ..Default::default()
    }
}

/// Resolves full `UiSlotDisplay` metadata including enchantments, potion color/name, glint flag & custom name!
pub fn ui_slot_for_scene_item(item: &SceneItemStack) -> UiSlotDisplay {
    let mut disp = ui_slot_for_item_damaged(item.item_id, item.count, item.damage);
    disp.potion_id = item.potion_id;
    if let Some(pid) = item.potion_id {
        let (pcol, _) = ground_data::potion_color_and_name(pid);
        disp.top_color = pcol;
        disp.side_color = [
            ((u16::from(pcol[0]) * 3) / 4) as u8,
            ((u16::from(pcol[1]) * 3) / 4) as u8,
            ((u16::from(pcol[2]) * 3) / 4) as u8,
            255,
        ];
        if pid >= 4 {
            disp.enchanted = true;
        }
    }
    if !item.enchantments.is_empty() {
        disp.set_enchantments(&item.enchantments);
    }
    if item.glint {
        disp.enchanted = true;
    }
    if let Some(name) = item.custom_name.as_deref() {
        disp.set_custom_name(Some(name));
    }
    disp
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("solara-ground-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn hotbar_icon_colors() -> ([[u8; 4]; 9], [[u8; 4]; 9]) {
    let mut tops = [[0u8; 4]; 9];
    let mut sides = [[0u8; 4]; 9];
    for (i, &st) in HUD_HOTBAR_BLOCKS.iter().enumerate() {
        tops[i] = procedural_block_color(st, true);
        sides[i] = procedural_block_color(st, false);
    }
    (tops, sides)
}

/// Sodium-class single-VBO Mega-Buffer `wgpu` renderer with `multi_draw_indexed_indirect`,
/// 3D players & mobs, target block selection outline, and full 2D `ground-ui` Survival HUD.
struct PlayerSkinGpu {
    model: SkinModel,
    skin_bg: wgpu::BindGroup,
    cape_bg: Option<wgpu::BindGroup>,
}

struct SkinDrawBatch {
    entity_id: i32,
    skin_vbo: wgpu::Buffer,
    skin_ibo: wgpu::Buffer,
    skin_index_count: u32,
    cape_vbo: Option<wgpu::Buffer>,
    cape_ibo: Option<wgpu::Buffer>,
    cape_index_count: u32,
}

pub struct VoxelRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    atlas_cpu: BlockTextureAtlas,
    atlas_tex: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_sampler: wgpu::Sampler,
    anim_tick_accum: f32,
    anim_tick_counter: u64,
    voxel_global_bgl: wgpu::BindGroupLayout,
    voxel_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    entity_pipeline: wgpu::RenderPipeline,
    glint_pipeline: wgpu::RenderPipeline,
    glint_uniform_buf: wgpu::Buffer,
    glint_bg: wgpu::BindGroup,
    glint_vbo: Option<wgpu::Buffer>,
    glint_ibo: Option<wgpu::Buffer>,
    glint_index_count: u32,
    glint_time_sec: f32,
    skin_pipeline: wgpu::RenderPipeline,
    skin_tex_bgl: wgpu::BindGroupLayout,
    skin_sampler: wgpu::Sampler,
    default_skin_bg: wgpu::BindGroup,
    player_skins: HashMap<i32, PlayerSkinGpu>,
    skin_draws: Vec<SkinDrawBatch>,
    hud_pipeline: wgpu::RenderPipeline,
    camera_buf: wgpu::Buffer,
    voxel_global_bg: wgpu::BindGroup,
    translucent_global_bg: wgpu::BindGroup,
    entity_camera_bg: wgpu::BindGroup,
    supports_mdi: bool,
    mega_vbo: Option<wgpu::Buffer>,
    mega_ibo: Option<wgpu::Buffer>,
    indirect_buf: wgpu::Buffer,
    indirect_capacity: usize,
    section_slots: Vec<MegaSectionSlot>,
    visible_cmds: Vec<DrawIndexedIndirectCmd>,
    translucent_vbo: Option<wgpu::Buffer>,
    translucent_ibo: Option<wgpu::Buffer>,
    translucent_indirect_buf: wgpu::Buffer,
    translucent_indirect_capacity: usize,
    translucent_slots: Vec<MegaSectionSlot>,
    visible_translucent_cmds: Vec<DrawIndexedIndirectCmd>,
    last_visible_sections: usize,
    entities_cache: Vec<RemoteEntityVisual>,
    local_player_model: Option<RemoteEntityVisual>,
    particle_world: ParticleWorld,
    progression: ProgressionState,
    client_effects: ClientEffects,
    target_block: Option<[i32; 3]>,
    local_crack: Option<BlockCrackVisual>,
    remote_cracks: HashMap<i32, BlockCrackVisual>,
    entity_vbo: Option<wgpu::Buffer>,
    entity_ibo: Option<wgpu::Buffer>,
    entity_index_count: u32,
    hud_vbo: Option<wgpu::Buffer>,
    hud_vertex_count: u32,
    hud_model: HudModel,
}

impl VoxelRenderer {
    #[allow(clippy::too_many_arguments)]
    pub async fn new(
        window: Arc<Window>,
        atlas: &BlockTextureAtlas,
        initial_sections: &[WorldSectionMesh],
        initial_entities: &[RemoteEntityVisual],
        initial_health: (f32, i32),
        initial_day_time: i64,
        initial_inventory: &[(u32, u8); 40],
        initial_inventory_damage: &[u16; 40],
        initial_xp: (f32, i32, i32),
        initial_survival: bool,
        initial_chunk_count: usize,
    ) -> Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: preferred_backends(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .context("create wgpu window surface")?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .context("no compatible Vulkan/DX12 GPU adapter found")?;

        let desired_mdi =
            wgpu::Features::MULTI_DRAW_INDIRECT | wgpu::Features::INDIRECT_FIRST_INSTANCE;
        let supports_mdi = adapter.features().contains(desired_mdi);
        let required_features = if supports_mdi {
            desired_mdi
        } else {
            wgpu::Features::empty()
        };

        tracing::info!(
            adapter = ?adapter.get_info(),
            multi_draw_indirect = supports_mdi,
            "initialized Solara-Ground GPU adapter"
        );

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("solara-ground-device"),
                    required_features,
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .context("request wgpu logical device")?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let depth_view = create_depth_view(&device, config.width, config.height);

        let atlas_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("block-stitched-atlas-2d"),
                size: wgpu::Extent3d {
                    width: atlas.width,
                    height: atlas.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &atlas.pixels,
        );
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor {
            label: Some("block-stitched-atlas-view"),
            dimension: Some(wgpu::TextureViewDimension::D2),
            ..Default::default()
        });
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("block-atlas-nearest-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let voxel_global_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel-global-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let entity_camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("entity-camera-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let camera_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera-uniform"),
            contents: bytemuck::bytes_of(&CameraUniformRaw {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos_fog: [0.0, 0.0, 0.0, 256.0],
                sky_fog_sun: [0.20, 0.44, 0.96, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let dummy_origins_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("origins-storage-init"),
            contents: bytemuck::cast_slice(&[[0.0f32; 4]]),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let voxel_global_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-global-bg"),
            layout: &voxel_global_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&atlas_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: dummy_origins_buf.as_entire_binding(),
                },
            ],
        });

        let translucent_global_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("translucent-global-bg"),
            layout: &voxel_global_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&atlas_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: dummy_origins_buf.as_entire_binding(),
                },
            ],
        });

        let entity_camera_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("entity-camera-bg"),
            layout: &entity_camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buf.as_entire_binding(),
            }],
        });

        let indirect_capacity = 4096usize;
        let indirect_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mega-indirect-draw-buf"),
            size: (indirect_capacity * std::mem::size_of::<DrawIndexedIndirectCmd>())
                as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let translucent_indirect_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("translucent-indirect-draw-buf"),
            size: (indirect_capacity * std::mem::size_of::<DrawIndexedIndirectCmd>())
                as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let voxel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("voxel.wgsl").into()),
        });
        let entity_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("entity-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("entity.wgsl").into()),
        });
        let skin_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("skin-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("skin.wgsl").into()),
        });
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("hud.wgsl").into()),
        });

        let voxel_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel-pipeline-layout"),
            bind_group_layouts: &[&voxel_global_bgl],
            push_constant_ranges: &[],
        });
        let voxel_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel-pipeline"),
            layout: Some(&voxel_layout),
            vertex: wgpu::VertexState {
                module: &voxel_shader,
                entry_point: Some("vs_main"),
                buffers: &[packed_voxel_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &voxel_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let translucent_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("translucent-fluid-pipeline"),
            layout: Some(&voxel_layout),
            vertex: wgpu::VertexState {
                module: &voxel_shader,
                entry_point: Some("vs_main"),
                buffers: &[packed_voxel_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &voxel_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let entity_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("entity-pipeline-layout"),
            bind_group_layouts: &[&entity_camera_bgl],
            push_constant_ranges: &[],
        });
        let entity_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("entity-pipeline"),
            layout: Some(&entity_layout),
            vertex: wgpu::VertexState {
                module: &entity_shader,
                entry_point: Some("vs_entity"),
                buffers: &[entity_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &entity_shader,
                entry_point: Some("fs_entity"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let glint_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("enchanted-glint-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("glint.wgsl").into()),
        });
        let glint_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glint-uniform-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let glint_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glint-uniform-buf"),
            contents: bytemuck::cast_slice(&[0.0f32; 4]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let glint_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glint-uniform-bg"),
            layout: &glint_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: glint_uniform_buf.as_entire_binding(),
            }],
        });
        let glint_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glint-pipeline-layout"),
            bind_group_layouts: &[&entity_camera_bgl, &glint_bgl],
            push_constant_ranges: &[],
        });
        let glint_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("enchanted-glint-pipeline"),
            layout: Some(&glint_layout),
            vertex: wgpu::VertexState {
                module: &glint_shader,
                entry_point: Some("vs_glint"),
                buffers: &[entity_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &glint_shader,
                entry_point: Some("fs_glint"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let skin_tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin-tex-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let skin_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("skin-nearest-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let default_skin_rgba = procedural_default_skin_64x64(Uuid::nil(), SkinModel::Classic);
        let default_skin_bg = Self::create_rgba_texture_bg_with(
            &device,
            &queue,
            &skin_tex_bgl,
            &skin_sampler,
            "default-player-skin",
            SKIN_WIDTH as u32,
            SKIN_HEIGHT as u32,
            &default_skin_rgba,
        );
        let skin_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skin-pipeline-layout"),
            bind_group_layouts: &[&entity_camera_bgl, &skin_tex_bgl],
            push_constant_ranges: &[],
        });
        let skin_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("skin-pipeline"),
            layout: Some(&skin_layout),
            vertex: wgpu::VertexState {
                module: &skin_shader,
                entry_point: Some("vs_skin"),
                buffers: &[skin_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &skin_shader,
                entry_point: Some("fs_skin"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let hud_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud-pipeline-layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let hud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud-pipeline"),
            layout: Some(&hud_layout),
            vertex: wgpu::VertexState {
                module: &hud_shader,
                entry_point: Some("vs_hud"),
                buffers: &[ui_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hud_shader,
                entry_point: Some("fs_hud"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let (tops, sides) = hotbar_icon_colors();
        let mut inv_slots = [UiSlotDisplay::default(); 36];
        for (idx, &(iid, cnt)) in initial_inventory.iter().take(36).enumerate() {
            inv_slots[idx] = ui_slot_for_item_damaged(iid, cnt, initial_inventory_damage[idx]);
        }
        let mut progression = ProgressionState {
            armor_items: [0; 4],
            xp_progress: initial_xp.0,
            xp_level: initial_xp.1,
            total_xp: initial_xp.2,
        };
        for (a_idx, &(iid, cnt)) in initial_inventory[36..40].iter().enumerate() {
            if cnt > 0 {
                progression.set_armor_slot(a_idx, iid);
            }
        }
        let hud_model = HudModel {
            width: config.width,
            height: config.height,
            selected_slot: 0,
            hotbar_top_colors: tops,
            hotbar_side_colors: sides,
            inventory_slots: inv_slots,
            health: initial_health.0,
            food: initial_health.1,
            air_supply: 300,
            head_in_water: false,
            head_in_lava: false,
            on_fire: false,
            anim_phase: 0.0,
            armor_points: progression.total_armor_points(),
            xp_level: progression.xp_level,
            xp_progress: progression.xp_progress,
            mount_jump_charge: None,
            mount_hint: None,
            day_time_ticks: initial_day_time,
            hand_swing: 0.0,
            survival_physics: initial_survival,
            sneaking: false,
            paused: false,
            inventory_open: false,
            chat_open: false,
            f3_open: false,
            f3: Default::default(),
            chat_input: String::new(),
            tab_hint: String::new(),
            fps: 0,
            frame_ms: 0.0,
            camera_pos: [8.0, -56.0, 8.0],
            chunk_count: initial_chunk_count,
            entity_count: initial_entities.len(),
            effect_badges: Vec::new(),
            chat_lines: Vec::new(),
            container: Default::default(),
        };

        let mut renderer = Self {
            surface,
            device,
            queue,
            config,
            depth_view,
            atlas_cpu: atlas.clone(),
            atlas_tex,
            atlas_view,
            atlas_sampler,
            anim_tick_accum: 0.0,
            anim_tick_counter: 0,
            voxel_global_bgl,
            voxel_pipeline,
            translucent_pipeline,
            entity_pipeline,
            glint_pipeline,
            glint_uniform_buf,
            glint_bg,
            glint_vbo: None,
            glint_ibo: None,
            glint_index_count: 0,
            glint_time_sec: 0.0,
            skin_pipeline,
            skin_tex_bgl,
            skin_sampler,
            default_skin_bg,
            player_skins: HashMap::new(),
            skin_draws: Vec::new(),
            hud_pipeline,
            camera_buf,
            voxel_global_bg,
            translucent_global_bg,
            entity_camera_bg,
            supports_mdi,
            mega_vbo: None,
            mega_ibo: None,
            indirect_buf,
            indirect_capacity,
            section_slots: Vec::new(),
            visible_cmds: Vec::with_capacity(indirect_capacity),
            translucent_vbo: None,
            translucent_ibo: None,
            translucent_indirect_buf,
            translucent_indirect_capacity: indirect_capacity,
            translucent_slots: Vec::new(),
            visible_translucent_cmds: Vec::with_capacity(indirect_capacity),
            last_visible_sections: 0,
            entities_cache: initial_entities.to_vec(),
            local_player_model: None,
            particle_world: ParticleWorld::new(),
            progression,
            client_effects: ClientEffects::new(),
            target_block: None,
            local_crack: None,
            remote_cracks: HashMap::new(),
            entity_vbo: None,
            entity_ibo: None,
            entity_index_count: 0,
            hud_vbo: None,
            hud_vertex_count: 0,
            hud_model,
        };
        renderer.upload_sections(initial_sections);
        renderer.rebuild_entity_and_outline_buffers();
        renderer.rebuild_skin_draw_batches();
        renderer.rebuild_hud();
        Ok(renderer)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_rgba_texture_bg_with(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        label: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> wgpu::BindGroup {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    pub fn set_player_skin(
        &mut self,
        entity_id: i32,
        model: SkinModel,
        skin_rgba: &[u8],
        cape_rgba: Option<&[u8]>,
    ) {
        if skin_rgba.len() != SKIN_WIDTH * SKIN_HEIGHT * 4 {
            return;
        }
        let skin_bg = Self::create_rgba_texture_bg_with(
            &self.device,
            &self.queue,
            &self.skin_tex_bgl,
            &self.skin_sampler,
            "player-skin-64x64",
            SKIN_WIDTH as u32,
            SKIN_HEIGHT as u32,
            skin_rgba,
        );
        let cape_bg = cape_rgba
            .filter(|b| b.len() == CAPE_WIDTH * CAPE_HEIGHT * 4)
            .map(|bytes| {
                Self::create_rgba_texture_bg_with(
                    &self.device,
                    &self.queue,
                    &self.skin_tex_bgl,
                    &self.skin_sampler,
                    "player-cape-64x32",
                    CAPE_WIDTH as u32,
                    CAPE_HEIGHT as u32,
                    bytes,
                )
            });
        self.player_skins.insert(
            entity_id,
            PlayerSkinGpu {
                model,
                skin_bg,
                cape_bg,
            },
        );
        self.rebuild_skin_draw_batches();
    }

    pub fn hud_mut(&mut self) -> &mut HudModel {
        &mut self.hud_model
    }

    pub fn draw_stats(&self) -> (usize, usize, usize, bool) {
        (
            self.last_visible_sections,
            self.section_slots.len(),
            self.entities_cache.len(),
            self.supports_mdi,
        )
    }

    pub fn set_selected_slot(&mut self, slot: usize) {
        let clamped = slot.min(8);
        if self.hud_model.selected_slot != clamped {
            self.hud_model.selected_slot = clamped;
            self.rebuild_hud();
        }
    }

    pub fn rebuild_hud(&mut self) {
        self.hud_model.width = self.config.width;
        self.hud_model.height = self.config.height;
        self.hud_model.entity_count = self.entities_cache.len();
        let verts = build_full_ui_vertices(&self.hud_model);
        self.hud_vertex_count = verts.len() as u32;
        if verts.is_empty() {
            self.hud_vbo = None;
            return;
        }
        self.hud_vbo = Some(
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("hud-vbo"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
        );
    }

    pub fn set_entities(&mut self, entities: Vec<RemoteEntityVisual>) {
        self.entities_cache = entities;
        self.rebuild_entity_and_outline_buffers();
        self.rebuild_skin_draw_batches();
    }

    pub fn set_target_block(&mut self, block: Option<[i32; 3]>) {
        if self.target_block != block {
            self.target_block = block;
            self.rebuild_entity_and_outline_buffers();
        }
    }

    pub fn set_local_crack(&mut self, crack: Option<([i32; 3], u8)>) {
        let next = crack.map(|(pos, stage)| BlockCrackVisual { pos, stage });
        if self.local_crack != next {
            self.local_crack = next;
            self.rebuild_entity_and_outline_buffers();
        }
    }

    pub fn set_remote_crack(&mut self, breaker_id: i32, crack: Option<([i32; 3], u8)>) {
        let changed = match crack {
            Some((pos, stage)) => {
                let next = BlockCrackVisual { pos, stage };
                self.remote_cracks.insert(breaker_id, next) != Some(next)
            }
            None => self.remote_cracks.remove(&breaker_id).is_some(),
        };
        if changed {
            self.rebuild_entity_and_outline_buffers();
        }
    }

    pub fn set_local_player_model(&mut self, model: Option<RemoteEntityVisual>) {
        self.local_player_model = model;
        self.rebuild_entity_and_outline_buffers();
        self.rebuild_skin_draw_batches();
    }

    pub fn spawn_block_break_particles(&mut self, pos: [i32; 3], state_id: u32) {
        let rgba = procedural_block_color(state_id, true);
        self.particle_world.spawn_block_break(pos, rgba);
        self.rebuild_entity_and_outline_buffers();
    }

    pub fn spawn_love_hearts(&mut self, pos: Vec3) {
        self.particle_world.spawn_love_hearts(pos);
        self.rebuild_entity_and_outline_buffers();
    }

    pub fn spawn_bonemeal_sparkles(&mut self, pos: [i32; 3]) {
        self.particle_world.spawn_bonemeal_sparkles(pos);
        self.rebuild_entity_and_outline_buffers();
    }

    pub fn spawn_potion_splash(&mut self, pos: Vec3, rgba: [u8; 4]) {
        self.particle_world.spawn_potion_splash(pos, rgba);
        self.rebuild_entity_and_outline_buffers();
    }

    pub fn set_weather_rain(&mut self, raining: bool) {
        self.particle_world.set_raining(raining);
    }

    pub fn update_armor_slot(&mut self, armor_idx: usize, item_id: u32, count: u8) {
        self.progression
            .set_armor_slot(armor_idx, if count > 0 { item_id } else { 0 });
        self.hud_model.armor_points = self.progression.total_armor_points();
    }

    pub fn update_experience(&mut self, progress: f32, level: i32, total_xp: i32) {
        self.progression.xp_progress = progress;
        self.progression.xp_level = level;
        self.progression.total_xp = total_xp;
        self.hud_model.xp_progress = progress;
        self.hud_model.xp_level = level;
    }

    pub fn apply_mob_effect(&mut self, effect_id: u32, amplifier: u8, duration_ticks: i32) {
        self.client_effects
            .apply_or_refresh(effect_id, amplifier, duration_ticks);
        self.hud_model.effect_badges = self.client_effects.hud_badges();
    }

    pub fn remove_mob_effect(&mut self, effect_id: u32) {
        self.client_effects.remove(effect_id);
        self.hud_model.effect_badges = self.client_effects.hud_badges();
    }

    pub fn step_effects(&mut self, dt: f32) -> bool {
        if self.client_effects.step(dt) {
            self.hud_model.effect_badges = self.client_effects.hud_badges();
            true
        } else {
            false
        }
    }

    pub fn speed_multiplier(&self) -> f32 {
        self.client_effects.speed_multiplier()
    }

    pub fn step_particles(&mut self, dt: f32, camera_pos: Vec3) {
        self.glint_time_sec = (self.glint_time_sec + dt) % 10_000.0;
        self.queue.write_buffer(
            &self.glint_uniform_buf,
            0,
            bytemuck::cast_slice(&[self.glint_time_sec, 0.0f32, 0.0, 0.0]),
        );
        self.hud_model.container.glint_time = self.glint_time_sec;
        let any_enchanted_visible = self.hud_model.inventory_slots[..9]
            .iter()
            .any(|s| s.enchanted)
            || (self.hud_model.container.open
                && self.hud_model.container.slots.iter().any(|s| s.enchanted));
        if any_enchanted_visible {
            self.rebuild_hud();
        }
        self.anim_tick_accum += dt;
        while self.anim_tick_accum >= 0.05 {
            self.anim_tick_accum -= 0.05;
            self.anim_tick_counter = self.anim_tick_counter.wrapping_add(1);
            for (tile_id, rgba) in self.atlas_cpu.step_animations(self.anim_tick_counter) {
                let (ox, oy) = BlockTextureAtlas::tile_pixel_origin(tile_id);
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.atlas_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: ox, y: oy, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(TILE_SIZE * 4),
                        rows_per_image: Some(TILE_SIZE),
                    },
                    wgpu::Extent3d {
                        width: TILE_SIZE,
                        height: TILE_SIZE,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let mut has_cloud_emitters = false;
        for e in &self.entities_cache {
            if e.entity_type == generated_entities::id::AREA_EFFECT_CLOUD {
                let col = e.effect_color.unwrap_or([150, 195, 248, 220]);
                self.particle_world
                    .spawn_potion_cloud(e.feet_pos, e.cloud_radius.max(0.5), col);
                has_cloud_emitters = true;
            }
        }
        let had_active = has_cloud_emitters
            || !self.particle_world.particles().is_empty()
            || self.particle_world.is_raining();
        if had_active {
            self.particle_world.step(dt, camera_pos);
            self.rebuild_entity_and_outline_buffers();
        }
    }

    fn rebuild_skin_draw_batches(&mut self) {
        self.skin_draws.clear();
        for e in self
            .entities_cache
            .iter()
            .chain(self.local_player_model.as_ref())
        {
            if e.entity_type != generated_entities::id::PLAYER {
                continue;
            }
            let skin_entry = self.player_skins.get(&e.entity_id);
            let model = skin_entry.map(|s| s.model).unwrap_or(SkinModel::Classic);
            let skin_mesh = build_textured_player_mesh(e.feet_pos, e.yaw_deg, e.sneaking, model);
            let skin_vbo = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("player-skin-vbo"),
                    contents: bytemuck::cast_slice(&skin_mesh.verts),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let skin_ibo = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("player-skin-ibo"),
                    contents: bytemuck::cast_slice(&skin_mesh.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
            let (cape_vbo, cape_ibo, cape_index_count) =
                if skin_entry.is_some_and(|s| s.cape_bg.is_some()) {
                    let cm = build_player_cape_mesh(e.feet_pos, e.yaw_deg, e.sneaking);
                    let cv = self
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("player-cape-vbo"),
                            contents: bytemuck::cast_slice(&cm.verts),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                    let ci = self
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("player-cape-ibo"),
                            contents: bytemuck::cast_slice(&cm.indices),
                            usage: wgpu::BufferUsages::INDEX,
                        });
                    (Some(cv), Some(ci), cm.indices.len() as u32)
                } else {
                    (None, None, 0)
                };
            self.skin_draws.push(SkinDrawBatch {
                entity_id: e.entity_id,
                skin_vbo,
                skin_ibo,
                skin_index_count: skin_mesh.indices.len() as u32,
                cape_vbo,
                cape_ibo,
                cape_index_count,
            });
        }
    }

    fn rebuild_entity_and_outline_buffers(&mut self) {
        let mut active_cracks = Vec::with_capacity(self.remote_cracks.len() + 1);
        if let Some(lc) = self.local_crack {
            active_cracks.push(lc);
        }
        active_cracks.extend(self.remote_cracks.values().copied());
        let non_player_entities: Vec<RemoteEntityVisual> = self
            .entities_cache
            .iter()
            .copied()
            .filter(|e| e.entity_type != generated_entities::id::PLAYER)
            .collect();
        let (verts, indices) = build_scene_entities_particles_and_outline_mesh_with_cracks(
            &non_player_entities,
            None,
            self.particle_world.particles(),
            self.target_block,
            &active_cracks,
        );
        self.entity_index_count = indices.len() as u32;
        if indices.is_empty() {
            self.entity_vbo = None;
            self.entity_ibo = None;
            return;
        }
        self.entity_vbo = Some(
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("entities-outline-vbo"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
        );
        self.entity_ibo = Some(
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("entities-outline-ibo"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                }),
        );

        // Build 3D enchanted glint overlay shells for enchanted dropped items / XP aura
        let mut gverts = Vec::new();
        let mut gindices = Vec::new();
        for e in &non_player_entities {
            if e.entity_type == generated_entities::id::EXPERIENCE_ORB {
                let r = 0.22f32;
                push_oriented_box(
                    &mut gverts,
                    &mut gindices,
                    e.feet_pos + Vec3::new(0.0, r + 0.08, 0.0),
                    (e.entity_id as f32) * 0.5,
                    Vec3::splat(-r),
                    Vec3::splat(r),
                    [200, 128, 255, 160],
                );
            }
        }
        self.glint_index_count = gindices.len() as u32;
        if gindices.is_empty() {
            self.glint_vbo = None;
            self.glint_ibo = None;
        } else {
            self.glint_vbo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("enchanted-glint-vbo"),
                    contents: bytemuck::cast_slice(&gverts),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
            self.glint_ibo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("enchanted-glint-ibo"),
                    contents: bytemuck::cast_slice(&gindices),
                    usage: wgpu::BufferUsages::INDEX,
                },
            ));
        }
    }

    pub fn upload_sections(&mut self, world_sections: &[WorldSectionMesh]) {
        let packed = pack_mega_mesh_batch(world_sections);
        self.section_slots = packed.slots;

        if packed.indices.is_empty() {
            self.mega_vbo = None;
            self.mega_ibo = None;
        } else {
            if self.section_slots.len() > self.indirect_capacity {
                self.indirect_capacity = self.section_slots.len().next_power_of_two();
                self.indirect_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("mega-indirect-draw-buf"),
                    size: (self.indirect_capacity * std::mem::size_of::<DrawIndexedIndirectCmd>())
                        as wgpu::BufferAddress,
                    usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }

            self.mega_vbo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("mega-voxel-vbo"),
                    contents: bytemuck::cast_slice(&packed.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
            self.mega_ibo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("mega-voxel-ibo"),
                    contents: bytemuck::cast_slice(&packed.indices),
                    usage: wgpu::BufferUsages::INDEX,
                },
            ));
            let origins_buf = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mega-section-origins-ssbo"),
                    contents: bytemuck::cast_slice(&packed.origins),
                    usage: wgpu::BufferUsages::STORAGE,
                });

            self.voxel_global_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("voxel-global-bg"),
                layout: &self.voxel_global_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.camera_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.atlas_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: origins_buf.as_entire_binding(),
                    },
                ],
            });
        }

        let trans = pack_translucent_mega_mesh_batch(world_sections);
        self.translucent_slots = trans.slots;
        if trans.indices.is_empty() {
            self.translucent_vbo = None;
            self.translucent_ibo = None;
        } else {
            if self.translucent_slots.len() > self.translucent_indirect_capacity {
                self.translucent_indirect_capacity =
                    self.translucent_slots.len().next_power_of_two();
                self.translucent_indirect_buf =
                    self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("translucent-indirect-draw-buf"),
                        size: (self.translucent_indirect_capacity
                            * std::mem::size_of::<DrawIndexedIndirectCmd>())
                            as wgpu::BufferAddress,
                        usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
            }
            self.translucent_vbo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("translucent-voxel-vbo"),
                    contents: bytemuck::cast_slice(&trans.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
            self.translucent_ibo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("translucent-voxel-ibo"),
                    contents: bytemuck::cast_slice(&trans.indices),
                    usage: wgpu::BufferUsages::INDEX,
                },
            ));
            let trans_origins_buf =
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("translucent-origins-ssbo"),
                        contents: bytemuck::cast_slice(&trans.origins),
                        usage: wgpu::BufferUsages::STORAGE,
                    });
            self.translucent_global_bg =
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("translucent-global-bg"),
                    layout: &self.voxel_global_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.camera_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.atlas_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.atlas_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: trans_origins_buf.as_entire_binding(),
                        },
                    ],
                });
        }
    }

    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.surface.configure(&self.device, &self.config);
            self.depth_view =
                create_depth_view(&self.device, self.config.width, self.config.height);
            self.rebuild_hud();
        }
    }

    pub fn render(&mut self, camera: &VoxelCamera) -> std::result::Result<(), wgpu::SurfaceError> {
        let vp = camera.view_proj_matrix();
        let frustum = Frustum::from_view_proj(vp);
        let (mut sky_rgb, mut sun_mult) = compute_sky_fog_and_sun(self.hud_model.day_time_ticks);
        if self.particle_world.is_raining() {
            sky_rgb = [sky_rgb[0] * 0.62, sky_rgb[1] * 0.66, sky_rgb[2] * 0.72];
            sun_mult = (sun_mult * 0.72).max(0.20);
        }
        if self.client_effects.has_night_vision() {
            sky_rgb = [
                sky_rgb[0].max(0.16),
                sky_rgb[1].max(0.22),
                sky_rgb[2].max(0.38),
            ];
            sun_mult = sun_mult.max(0.88);
        }
        let mut fog_dist = camera.z_far * 0.65;
        if self.hud_model.head_in_lava {
            sky_rgb = [0.64, 0.14, 0.02];
            fog_dist = 10.0;
        } else if self.hud_model.head_in_water {
            sky_rgb = [0.05, 0.20, 0.44];
            fog_dist = 32.0;
        }

        self.queue.write_buffer(
            &self.camera_buf,
            0,
            bytemuck::bytes_of(&CameraUniformRaw {
                view_proj: vp.to_cols_array_2d(),
                camera_pos_fog: [
                    camera.position.x,
                    camera.position.y,
                    camera.position.z,
                    fog_dist,
                ],
                sky_fog_sun: [sky_rgb[0], sky_rgb[1], sky_rgb[2], sun_mult],
            }),
        );

        build_frustum_culled_indirect_cmds(&self.section_slots, &frustum, &mut self.visible_cmds);
        self.last_visible_sections = self.visible_cmds.len();

        // Sort visible translucent fluid sections back-to-front for clean alpha blending!
        let mut sorted_trans: Vec<(f32, DrawIndexedIndirectCmd)> = self
            .translucent_slots
            .iter()
            .filter(|s| frustum.intersects_aabb(s.origin, s.origin + Vec3::splat(16.0)))
            .map(|s| {
                let d2 = (s.origin + Vec3::splat(8.0)).distance_squared(camera.position);
                (d2, s.cmd)
            })
            .collect();
        sorted_trans.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.visible_translucent_cmds.clear();
        self.visible_translucent_cmds
            .extend(sorted_trans.into_iter().map(|(_, cmd)| cmd));

        if self.supports_mdi && !self.visible_cmds.is_empty() {
            self.queue.write_buffer(
                &self.indirect_buf,
                0,
                bytemuck::cast_slice(&self.visible_cmds),
            );
        }
        if self.supports_mdi && !self.visible_translucent_cmds.is_empty() {
            self.queue.write_buffer(
                &self.translucent_indirect_buf,
                0,
                bytemuck::cast_slice(&self.visible_translucent_cmds),
            );
        }

        let frame = self.surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxel-frame-encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel-3d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(sky_rgb[0]),
                            g: f64::from(sky_rgb[1]),
                            b: f64::from(sky_rgb[2]),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if !self.visible_cmds.is_empty()
                && let (Some(vbo), Some(ibo)) = (&self.mega_vbo, &self.mega_ibo)
            {
                rpass.set_pipeline(&self.voxel_pipeline);
                rpass.set_bind_group(0, &self.voxel_global_bg, &[]);
                rpass.set_vertex_buffer(0, vbo.slice(..));
                rpass.set_index_buffer(ibo.slice(..), wgpu::IndexFormat::Uint32);

                if self.supports_mdi {
                    rpass.multi_draw_indexed_indirect(
                        &self.indirect_buf,
                        0,
                        self.visible_cmds.len() as u32,
                    );
                } else {
                    for cmd in &self.visible_cmds {
                        rpass.draw_indexed(
                            cmd.first_index..(cmd.first_index + cmd.index_count),
                            cmd.base_vertex,
                            cmd.first_instance..(cmd.first_instance + 1),
                        );
                    }
                }
            }

            if self.entity_index_count > 0
                && let (Some(vbo), Some(ibo)) = (&self.entity_vbo, &self.entity_ibo)
            {
                rpass.set_pipeline(&self.entity_pipeline);
                rpass.set_bind_group(0, &self.entity_camera_bg, &[]);
                rpass.set_vertex_buffer(0, vbo.slice(..));
                rpass.set_index_buffer(ibo.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..self.entity_index_count, 0, 0..1);
            }

            if self.glint_index_count > 0
                && let (Some(gvbo), Some(gibo)) = (&self.glint_vbo, &self.glint_ibo)
            {
                rpass.set_pipeline(&self.glint_pipeline);
                rpass.set_bind_group(0, &self.entity_camera_bg, &[]);
                rpass.set_bind_group(1, &self.glint_bg, &[]);
                rpass.set_vertex_buffer(0, gvbo.slice(..));
                rpass.set_index_buffer(gibo.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..self.glint_index_count, 0, 0..1);
            }

            if !self.skin_draws.is_empty() {
                rpass.set_pipeline(&self.skin_pipeline);
                rpass.set_bind_group(0, &self.entity_camera_bg, &[]);
                for draw in &self.skin_draws {
                    let skin_entry = self.player_skins.get(&draw.entity_id);
                    let skin_bg = skin_entry
                        .map(|s| &s.skin_bg)
                        .unwrap_or(&self.default_skin_bg);
                    rpass.set_bind_group(1, skin_bg, &[]);
                    rpass.set_vertex_buffer(0, draw.skin_vbo.slice(..));
                    rpass.set_index_buffer(draw.skin_ibo.slice(..), wgpu::IndexFormat::Uint32);
                    rpass.draw_indexed(0..draw.skin_index_count, 0, 0..1);
                    if let (Some(cape_bg), Some(cv), Some(ci)) = (
                        skin_entry.and_then(|s| s.cape_bg.as_ref()),
                        &draw.cape_vbo,
                        &draw.cape_ibo,
                    ) {
                        rpass.set_bind_group(1, cape_bg, &[]);
                        rpass.set_vertex_buffer(0, cv.slice(..));
                        rpass.set_index_buffer(ci.slice(..), wgpu::IndexFormat::Uint32);
                        rpass.draw_indexed(0..draw.cape_index_count, 0, 0..1);
                    }
                }
            }

            if !self.visible_translucent_cmds.is_empty()
                && let (Some(vbo), Some(ibo)) = (&self.translucent_vbo, &self.translucent_ibo)
            {
                rpass.set_pipeline(&self.translucent_pipeline);
                rpass.set_bind_group(0, &self.translucent_global_bg, &[]);
                rpass.set_vertex_buffer(0, vbo.slice(..));
                rpass.set_index_buffer(ibo.slice(..), wgpu::IndexFormat::Uint32);

                if self.supports_mdi {
                    rpass.multi_draw_indexed_indirect(
                        &self.translucent_indirect_buf,
                        0,
                        self.visible_translucent_cmds.len() as u32,
                    );
                } else {
                    for cmd in &self.visible_translucent_cmds {
                        rpass.draw_indexed(
                            cmd.first_index..(cmd.first_index + cmd.index_count),
                            cmd.base_vertex,
                            cmd.first_instance..(cmd.first_instance + 1),
                        );
                    }
                }
            }
        }

        if self.hud_vertex_count > 0
            && let Some(hud_vbo) = &self.hud_vbo
        {
            let mut hpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud-2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            hpass.set_pipeline(&self.hud_pipeline);
            hpass.set_vertex_buffer(0, hud_vbo.slice(..));
            hpass.draw(0..self.hud_vertex_count, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        Ok(())
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        let mode = if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn rebuild_menu_ui(&mut self, menu: &MenuState) {
        let sw = self.config.width.max(1) as f32;
        let sh = self.config.height.max(1) as f32;
        let verts = build_menu_ui_vertices(sw, sh, menu);
        self.hud_vertex_count = verts.len() as u32;
        if verts.is_empty() {
            self.hud_vbo = None;
        } else {
            self.hud_vbo = Some(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("menu-2d-vbo"),
                    contents: bytemuck::cast_slice(&verts),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            ));
        }
    }

    pub fn render_menu_only(&mut self) -> std::result::Result<(), wgpu::SurfaceError> {
        let frame = self.surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("menu-frame-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("menu-2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.06,
                            g: 0.09,
                            b: 0.16,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if self.hud_vertex_count > 0
                && let Some(hud_vbo) = &self.hud_vbo
            {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, hud_vbo.slice(..));
                pass.draw(0..self.hud_vertex_count, 0..1);
            }
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        Ok(())
    }

    pub fn enter_world_session(&mut self, payload: &EnterWorldPayload) {
        self.upload_sections(&payload.sections);
        self.hud_model.chunk_count = payload.initial_chunks;
        self.set_entities(payload.entities.clone());
        self.hud_model.health = payload.initial_health.0;
        self.hud_model.food = payload.initial_health.1;
        self.hud_model.day_time_ticks = payload.initial_day_time;
        self.hud_model.survival_physics = payload.initial_survival;
        self.hud_model.paused = false;
        self.hud_model.inventory_open = false;
        self.hud_model.chat_open = false;
        self.hud_model.container.open = false;
        self.hud_model.f3.server_label = payload.server_label.clone();
        self.update_experience(
            payload.initial_xp.0,
            payload.initial_xp.1,
            payload.initial_xp.2,
        );
        for (slot, &(item_id, count)) in payload.initial_inventory.iter().enumerate() {
            let dmg = payload
                .initial_inventory_damage
                .get(slot)
                .copied()
                .unwrap_or(0);
            if slot < self.hud_model.inventory_slots.len() {
                self.hud_model.inventory_slots[slot] =
                    ui_slot_for_item_damaged(item_id, count, dmg);
            } else if (36..40).contains(&slot) {
                self.update_armor_slot(slot - 36, item_id, count);
            }
        }
        self.rebuild_hud();
    }
}

pub struct WindowLaunchConfig {
    pub title: String,
    pub atlas: BlockTextureAtlas,
    pub camera: VoxelCamera,
    pub sections: Vec<WorldSectionMesh>,
    pub entities: Vec<RemoteEntityVisual>,
    pub initial_health: (f32, i32),
    pub initial_day_time: i64,
    pub initial_inventory: [(u32, u8); 40],
    pub initial_inventory_damage: [u16; 40],
    pub initial_xp: (f32, i32, i32),
    pub initial_survival: bool,
    pub initial_chunks: usize,
    pub bridge: Option<LiveRenderBridge>,
    pub initial_screen: AppScreen,
    pub initial_options: ClientOptions,
    pub initial_servers: Vec<ServerListEntry>,
    pub initial_worlds: Vec<SingleplayerWorldEntry>,
    pub singleplayer_server_found: bool,
    pub server_label: String,
}

struct VoxelApp {
    cfg: Option<WindowLaunchConfig>,
    base_title: String,
    bridge: Option<LiveRenderBridge>,
    camera: VoxelCamera,
    window: Option<Arc<Window>>,
    renderer: Option<VoxelRenderer>,
    menu: MenuState,
    f3_open: bool,
    pressed_keys: HashSet<KeyCode>,
    lmb_held: bool,
    drag_button: Option<u8>,
    recipe_book_search_focused: bool,
    last_slot_click: Option<(Instant, usize)>,
    paused: bool,
    inventory_open: bool,
    chat_open: bool,
    cursor_locked: bool,
    survival_physics: bool,
    third_person: bool,
    swing_timer: f32,
    backpack_cycle_idx: usize,
    last_frame: Instant,
    fps_timer: f32,
    fps_frames: u32,
}

fn keycode_to_mc_name(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::KeyA => "key.keyboard.a",
        KeyCode::KeyB => "key.keyboard.b",
        KeyCode::KeyC => "key.keyboard.c",
        KeyCode::KeyD => "key.keyboard.d",
        KeyCode::KeyE => "key.keyboard.e",
        KeyCode::KeyF => "key.keyboard.f",
        KeyCode::KeyG => "key.keyboard.g",
        KeyCode::KeyH => "key.keyboard.h",
        KeyCode::KeyI => "key.keyboard.i",
        KeyCode::KeyJ => "key.keyboard.j",
        KeyCode::KeyK => "key.keyboard.k",
        KeyCode::KeyL => "key.keyboard.l",
        KeyCode::KeyM => "key.keyboard.m",
        KeyCode::KeyN => "key.keyboard.n",
        KeyCode::KeyO => "key.keyboard.o",
        KeyCode::KeyP => "key.keyboard.p",
        KeyCode::KeyQ => "key.keyboard.q",
        KeyCode::KeyR => "key.keyboard.r",
        KeyCode::KeyS => "key.keyboard.s",
        KeyCode::KeyT => "key.keyboard.t",
        KeyCode::KeyU => "key.keyboard.u",
        KeyCode::KeyV => "key.keyboard.v",
        KeyCode::KeyW => "key.keyboard.w",
        KeyCode::KeyX => "key.keyboard.x",
        KeyCode::KeyY => "key.keyboard.y",
        KeyCode::KeyZ => "key.keyboard.z",
        KeyCode::Space => "key.keyboard.space",
        KeyCode::ShiftLeft => "key.keyboard.left.shift",
        KeyCode::ShiftRight => "key.keyboard.right.shift",
        KeyCode::ControlLeft => "key.keyboard.left.control",
        KeyCode::ControlRight => "key.keyboard.right.control",
        KeyCode::AltLeft => "key.keyboard.left.alt",
        KeyCode::AltRight => "key.keyboard.right.alt",
        KeyCode::Tab => "key.keyboard.tab",
        KeyCode::F1 => "key.keyboard.f1",
        KeyCode::F2 => "key.keyboard.f2",
        KeyCode::F3 => "key.keyboard.f3",
        KeyCode::F4 => "key.keyboard.f4",
        KeyCode::F5 => "key.keyboard.f5",
        KeyCode::F6 => "key.keyboard.f6",
        KeyCode::F7 => "key.keyboard.f7",
        KeyCode::F8 => "key.keyboard.f8",
        KeyCode::F9 => "key.keyboard.f9",
        KeyCode::F10 => "key.keyboard.f10",
        KeyCode::F11 => "key.keyboard.f11",
        KeyCode::F12 => "key.keyboard.f12",
        _ => return None,
    })
}

fn mc_name_to_keycode(name: &str) -> Option<KeyCode> {
    Some(match name {
        "key.keyboard.a" => KeyCode::KeyA,
        "key.keyboard.b" => KeyCode::KeyB,
        "key.keyboard.c" => KeyCode::KeyC,
        "key.keyboard.d" => KeyCode::KeyD,
        "key.keyboard.e" => KeyCode::KeyE,
        "key.keyboard.f" => KeyCode::KeyF,
        "key.keyboard.g" => KeyCode::KeyG,
        "key.keyboard.h" => KeyCode::KeyH,
        "key.keyboard.i" => KeyCode::KeyI,
        "key.keyboard.j" => KeyCode::KeyJ,
        "key.keyboard.k" => KeyCode::KeyK,
        "key.keyboard.l" => KeyCode::KeyL,
        "key.keyboard.m" => KeyCode::KeyM,
        "key.keyboard.n" => KeyCode::KeyN,
        "key.keyboard.o" => KeyCode::KeyO,
        "key.keyboard.p" => KeyCode::KeyP,
        "key.keyboard.q" => KeyCode::KeyQ,
        "key.keyboard.r" => KeyCode::KeyR,
        "key.keyboard.s" => KeyCode::KeyS,
        "key.keyboard.t" => KeyCode::KeyT,
        "key.keyboard.u" => KeyCode::KeyU,
        "key.keyboard.v" => KeyCode::KeyV,
        "key.keyboard.w" => KeyCode::KeyW,
        "key.keyboard.x" => KeyCode::KeyX,
        "key.keyboard.y" => KeyCode::KeyY,
        "key.keyboard.z" => KeyCode::KeyZ,
        "key.keyboard.space" => KeyCode::Space,
        "key.keyboard.left.shift" => KeyCode::ShiftLeft,
        "key.keyboard.right.shift" => KeyCode::ShiftRight,
        "key.keyboard.left.control" => KeyCode::ControlLeft,
        "key.keyboard.right.control" => KeyCode::ControlRight,
        "key.keyboard.left.alt" => KeyCode::AltLeft,
        "key.keyboard.right.alt" => KeyCode::AltRight,
        "key.keyboard.tab" => KeyCode::Tab,
        "key.keyboard.f1" => KeyCode::F1,
        "key.keyboard.f2" => KeyCode::F2,
        "key.keyboard.f3" => KeyCode::F3,
        "key.keyboard.f4" => KeyCode::F4,
        "key.keyboard.f5" => KeyCode::F5,
        "key.keyboard.f6" => KeyCode::F6,
        "key.keyboard.f7" => KeyCode::F7,
        "key.keyboard.f8" => KeyCode::F8,
        "key.keyboard.f9" => KeyCode::F9,
        "key.keyboard.f10" => KeyCode::F10,
        "key.keyboard.f11" => KeyCode::F11,
        "key.keyboard.f12" => KeyCode::F12,
        _ => return None,
    })
}

impl VoxelApp {
    fn is_action_pressed(&self, action: KeyAction) -> bool {
        mc_name_to_keycode(self.menu.options.keybinds.get(action))
            .is_some_and(|kc| self.pressed_keys.contains(&kc))
    }

    fn matches_action(&self, code: KeyCode, action: KeyAction) -> bool {
        mc_name_to_keycode(self.menu.options.keybinds.get(action)) == Some(code)
    }

    fn apply_options_live(&mut self) {
        self.camera.fov_y_rad = self.menu.options.fov_deg.to_radians();
        if let Some(r) = &mut self.renderer {
            r.set_vsync(self.menu.options.vsync);
            r.hud_mut().f3.render_distance = self.menu.options.render_distance;
            r.hud_mut().f3.fov_deg = self.menu.options.fov_deg;
            r.hud_mut().f3.vsync = self.menu.options.vsync;
            r.hud_mut().f3.max_fps = self.menu.options.max_fps;
            r.hud_mut().f3.gui_scale = self.menu.options.gui_scale;
        }
    }

    fn trigger_server_pings(&mut self) {
        let mut req = Vec::with_capacity(self.menu.servers.len());
        for (idx, s) in self.menu.servers.iter_mut().enumerate() {
            s.ping = ServerPingState::Pinging;
            req.push((idx, s.address.clone()));
        }
        if let Some(b) = &self.bridge {
            let _ = b.action_tx.send(ClientWindowAction::PingServerList(req));
        }
    }

    fn handle_menu_action(&mut self, event_loop: &ActiveEventLoop, action: MenuHitAction) {
        self.menu.error_message.clear();
        match action {
            MenuHitAction::OpenSingleplayer => {
                self.menu.screen = AppScreen::Singleplayer;
                if self.menu.selected_world.is_none() && !self.menu.worlds.is_empty() {
                    self.menu.selected_world = Some(0);
                }
            }
            MenuHitAction::OpenMultiplayer => {
                self.menu.screen = AppScreen::Multiplayer;
                if self.menu.selected_server.is_none() && !self.menu.servers.is_empty() {
                    self.menu.selected_server = Some(0);
                }
                self.trigger_server_pings();
            }
            MenuHitAction::OpenOptionsFromTitle => {
                self.menu.rebinding_action = None;
                self.menu.screen = AppScreen::Options {
                    return_to_game: false,
                    tab: OptionsTab::Video,
                };
            }
            MenuHitAction::QuitGame | MenuHitAction::PauseQuit => {
                event_loop.exit();
                return;
            }
            MenuHitAction::BackToTitle => {
                self.menu.screen = AppScreen::Title;
            }
            MenuHitAction::SelectWorld(idx) => {
                if idx < self.menu.worlds.len() {
                    self.menu.selected_world = Some(idx);
                }
            }
            MenuHitAction::PlaySelectedWorld => {
                if let Some(idx) = self.menu.selected_world
                    && let Some(world) = self.menu.worlds.get(idx).cloned()
                {
                    self.menu.status_message =
                        format!("STARTING LOCAL SERVER FOR '{}'...", world.display_name);
                    self.menu.screen = AppScreen::Connecting;
                    if let Some(b) = &self.bridge {
                        let _ = b
                            .action_tx
                            .send(ClientWindowAction::LaunchSingleplayer { world });
                    }
                }
            }
            MenuHitAction::OpenCreateWorld => {
                self.menu.input_primary = "New World".into();
                self.menu.input_secondary.clear();
                self.menu.active_field = 0;
                self.menu.screen = AppScreen::CreateWorld;
            }
            MenuHitAction::DeleteSelectedWorld => {
                if let Some(idx) = self.menu.selected_world
                    && idx < self.menu.worlds.len()
                {
                    let removed = self.menu.worlds.remove(idx);
                    self.menu.selected_world = if self.menu.worlds.is_empty() {
                        None
                    } else {
                        Some(idx.min(self.menu.worlds.len() - 1))
                    };
                    if let Some(b) = &self.bridge {
                        let _ = b
                            .action_tx
                            .send(ClientWindowAction::DeleteSingleplayerWorld {
                                folder_name: removed.folder_name,
                            });
                    }
                }
            }
            MenuHitAction::FocusField(f) => {
                self.menu.active_field = f;
            }
            MenuHitAction::ToggleCreateGamemode => {
                self.menu.create_gamemode = 1 - self.menu.create_gamemode;
            }
            MenuHitAction::CycleCreateDifficulty => {
                self.menu.create_difficulty = (self.menu.create_difficulty + 1) % 4;
            }
            MenuHitAction::ConfirmCreateWorld => {
                let name = if self.menu.input_primary.trim().is_empty() {
                    "New World".to_string()
                } else {
                    self.menu.input_primary.trim().to_string()
                };
                let seed = self.menu.input_secondary.trim().to_string();
                let gamemode = self.menu.gamemode_str().to_string();
                let difficulty = self.menu.difficulty_str().to_string();
                self.menu.status_message = format!("CREATING & LAUNCHING '{}'...", name);
                self.menu.screen = AppScreen::Connecting;
                if let Some(b) = &self.bridge {
                    let _ = b.action_tx.send(ClientWindowAction::CreateAndLaunchWorld {
                        name,
                        seed,
                        gamemode,
                        difficulty,
                    });
                }
            }
            MenuHitAction::CancelCreateWorld => {
                self.menu.screen = AppScreen::Singleplayer;
            }
            MenuHitAction::SelectServer(idx) => {
                if idx < self.menu.servers.len() {
                    self.menu.selected_server = Some(idx);
                }
            }
            MenuHitAction::JoinSelectedServer => {
                if let Some(idx) = self.menu.selected_server
                    && let Some(srv) = self.menu.servers.get(idx)
                {
                    let address = srv.address.clone();
                    self.menu.status_message = format!("CONNECTING TO {address}...");
                    self.menu.screen = AppScreen::Connecting;
                    if let Some(b) = &self.bridge {
                        let _ = b
                            .action_tx
                            .send(ClientWindowAction::ConnectMultiplayer { address });
                    }
                }
            }
            MenuHitAction::OpenDirectConnect => {
                self.menu.input_primary = "127.0.0.1:25565".into();
                self.menu.active_field = 0;
                self.menu.screen = AppScreen::DirectConnect;
            }
            MenuHitAction::OpenAddServer => {
                self.menu.input_primary = "Minecraft Server".into();
                self.menu.input_secondary = "127.0.0.1:25565".into();
                self.menu.active_field = 0;
                self.menu.screen = AppScreen::AddServer { editing_idx: None };
            }
            MenuHitAction::OpenEditServer => {
                if let Some(idx) = self.menu.selected_server
                    && let Some(srv) = self.menu.servers.get(idx)
                {
                    self.menu.input_primary = srv.name.clone();
                    self.menu.input_secondary = srv.address.clone();
                    self.menu.active_field = 0;
                    self.menu.screen = AppScreen::AddServer {
                        editing_idx: Some(idx),
                    };
                }
            }
            MenuHitAction::DeleteSelectedServer => {
                if let Some(idx) = self.menu.selected_server
                    && idx < self.menu.servers.len()
                {
                    self.menu.servers.remove(idx);
                    self.menu.selected_server = if self.menu.servers.is_empty() {
                        None
                    } else {
                        Some(idx.min(self.menu.servers.len() - 1))
                    };
                    if let Some(b) = &self.bridge {
                        let _ = b.action_tx.send(ClientWindowAction::SaveServerList(
                            self.menu.servers.clone(),
                        ));
                    }
                }
            }
            MenuHitAction::RefreshServers => {
                self.trigger_server_pings();
            }
            MenuHitAction::ConfirmSaveServer => {
                let name = if self.menu.input_primary.trim().is_empty() {
                    "Minecraft Server".to_string()
                } else {
                    self.menu.input_primary.trim().to_string()
                };
                let addr = self.menu.input_secondary.trim().to_string();
                if addr.is_empty() {
                    self.menu.error_message = "SERVER ADDRESS CANNOT BE EMPTY".into();
                } else {
                    if let AppScreen::AddServer {
                        editing_idx: Some(idx),
                    } = self.menu.screen
                        && idx < self.menu.servers.len()
                    {
                        self.menu.servers[idx] = ServerListEntry::new(name, addr);
                        self.menu.selected_server = Some(idx);
                    } else {
                        self.menu.servers.push(ServerListEntry::new(name, addr));
                        self.menu.selected_server = Some(self.menu.servers.len() - 1);
                    }
                    if let Some(b) = &self.bridge {
                        let _ = b.action_tx.send(ClientWindowAction::SaveServerList(
                            self.menu.servers.clone(),
                        ));
                    }
                    self.menu.screen = AppScreen::Multiplayer;
                    self.trigger_server_pings();
                }
            }
            MenuHitAction::CancelAddServer | MenuHitAction::CancelDirectConnect => {
                self.menu.screen = AppScreen::Multiplayer;
            }
            MenuHitAction::ConfirmDirectConnect => {
                let address = self.menu.input_primary.trim().to_string();
                if address.is_empty() {
                    self.menu.error_message = "ENTER A SERVER ADDRESS".into();
                } else {
                    self.menu.status_message = format!("CONNECTING TO {address}...");
                    self.menu.screen = AppScreen::Connecting;
                    if let Some(b) = &self.bridge {
                        let _ = b
                            .action_tx
                            .send(ClientWindowAction::ConnectMultiplayer { address });
                    }
                }
            }
            MenuHitAction::SelectOptionsTab(tab) => {
                if let AppScreen::Options { return_to_game, .. } = self.menu.screen {
                    self.menu.rebinding_action = None;
                    self.menu.screen = AppScreen::Options {
                        return_to_game,
                        tab,
                    };
                }
            }
            MenuHitAction::AdjustRenderDistance(delta) => {
                let cur = i16::from(self.menu.options.render_distance) + i16::from(delta);
                self.menu.options.render_distance = cur.clamp(2, 32) as u8;
                self.apply_options_live();
            }
            MenuHitAction::AdjustFov(delta) => {
                self.menu.options.fov_deg =
                    (self.menu.options.fov_deg + f32::from(delta)).clamp(50.0, 110.0);
                self.apply_options_live();
            }
            MenuHitAction::CycleGuiScale => {
                self.menu.options.gui_scale = (self.menu.options.gui_scale % 4) + 1;
                self.apply_options_live();
            }
            MenuHitAction::ToggleVsync => {
                self.menu.options.vsync = !self.menu.options.vsync;
                self.apply_options_live();
            }
            MenuHitAction::CycleMaxFps => {
                self.menu.options.cycle_max_fps(true);
                self.apply_options_live();
            }
            MenuHitAction::AdjustAudioSlider(idx, delta) => {
                self.menu
                    .options
                    .audio
                    .adjust_slider(idx, f32::from(delta) * 0.10);
            }
            MenuHitAction::AdjustMouseSensitivity(delta) => {
                let next = self.menu.options.mouse_sensitivity + f32::from(delta) * 0.10;
                self.menu.options.mouse_sensitivity = (next * 20.0).round().clamp(2.0, 40.0) / 20.0;
            }
            MenuHitAction::StartRebindKey(key_action) => {
                self.menu.rebinding_action = Some(key_action);
            }
            MenuHitAction::ResetKeybinds => {
                self.menu.options.keybinds = ground_ui::KeyBindings::default();
                self.menu.rebinding_action = None;
            }
            MenuHitAction::OptionsDone => {
                self.menu.rebinding_action = None;
                self.apply_options_live();
                if let Some(b) = &self.bridge {
                    let _ = b.action_tx.send(ClientWindowAction::SaveOptions(Box::new(
                        self.menu.options.clone(),
                    )));
                }
                let ret_game = matches!(
                    self.menu.screen,
                    AppScreen::Options {
                        return_to_game: true,
                        ..
                    }
                );
                if ret_game {
                    self.menu.screen = AppScreen::InGame;
                    self.paused = true;
                    if let Some(r) = &mut self.renderer {
                        r.hud_mut().paused = true;
                        r.rebuild_hud();
                    }
                } else {
                    self.menu.screen = AppScreen::Title;
                }
            }
            MenuHitAction::CancelConnecting => {
                if let Some(b) = &self.bridge {
                    let _ = b.action_tx.send(ClientWindowAction::DisconnectToMenu);
                }
                self.menu.screen = AppScreen::Title;
            }
            MenuHitAction::PauseResume => {
                self.paused = false;
                self.set_cursor_locked(true);
                if let Some(r) = &mut self.renderer {
                    r.hud_mut().paused = false;
                    r.rebuild_hud();
                }
            }
            MenuHitAction::PauseOptions => {
                self.menu.rebinding_action = None;
                self.menu.screen = AppScreen::Options {
                    return_to_game: true,
                    tab: OptionsTab::Video,
                };
            }
            MenuHitAction::PauseToggleMode => {
                self.survival_physics = !self.survival_physics;
                if let Some(r) = &mut self.renderer {
                    r.hud_mut().survival_physics = self.survival_physics;
                    r.rebuild_hud();
                }
            }
            MenuHitAction::PauseDisconnectToTitle => {
                self.paused = false;
                self.inventory_open = false;
                self.chat_open = false;
                self.set_cursor_locked(false);
                if let Some(b) = &self.bridge {
                    let _ = b.action_tx.send(ClientWindowAction::DisconnectToMenu);
                }
                self.menu.screen = AppScreen::Title;
            }
        }
        if self.menu.screen != AppScreen::InGame
            && let Some(r) = &mut self.renderer
        {
            r.rebuild_menu_ui(&self.menu);
        }
    }

    fn set_cursor_locked(&mut self, lock: bool) {
        if let Some(win) = &self.window {
            if lock {
                if win.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                    let _ = win.set_cursor_grab(CursorGrabMode::Confined);
                }
                win.set_cursor_visible(false);
                self.cursor_locked = true;
            } else {
                let _ = win.set_cursor_grab(CursorGrabMode::None);
                win.set_cursor_visible(true);
                self.cursor_locked = false;
            }
        }
    }
}

impl ApplicationHandler for VoxelApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let Some(cfg) = self.cfg.take() else {
            return;
        };
        self.base_title = cfg.title;
        self.camera = cfg.camera;
        self.bridge = cfg.bridge;
        self.survival_physics = cfg.initial_survival;
        self.menu = MenuState {
            screen: cfg.initial_screen,
            options: cfg.initial_options,
            servers: cfg.initial_servers,
            selected_server: None,
            worlds: cfg.initial_worlds,
            selected_world: None,
            singleplayer_server_found: cfg.singleplayer_server_found,
            ..Default::default()
        };
        if !self.menu.servers.is_empty() {
            self.menu.selected_server = Some(0);
        }
        if !self.menu.worlds.is_empty() {
            self.menu.selected_world = Some(0);
        }
        let server_label = cfg.server_label;

        let attrs = Window::default_attributes()
            .with_title(self.base_title.clone())
            .with_inner_size(PhysicalSize::new(1280, 720));
        match event_loop.create_window(attrs) {
            Ok(win) => {
                let win = Arc::new(win);
                let size = win.inner_size();
                self.camera.aspect = size.width.max(1) as f32 / size.height.max(1) as f32;
                match pollster::block_on(VoxelRenderer::new(
                    Arc::clone(&win),
                    &cfg.atlas,
                    &cfg.sections,
                    &cfg.entities,
                    cfg.initial_health,
                    cfg.initial_day_time,
                    &cfg.initial_inventory,
                    &cfg.initial_inventory_damage,
                    cfg.initial_xp,
                    cfg.initial_survival,
                    cfg.initial_chunks,
                )) {
                    Ok(mut renderer) => {
                        renderer.hud_mut().f3.server_label = server_label;
                        self.window = Some(win);
                        self.renderer = Some(renderer);
                        self.apply_options_live();
                        if self.menu.screen == AppScreen::InGame {
                            self.set_cursor_locked(true);
                        } else {
                            self.set_cursor_locked(false);
                            if let Some(r) = &mut self.renderer {
                                r.rebuild_menu_ui(&self.menu);
                            }
                        }
                        self.last_frame = Instant::now();
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "failed to initialize wgpu renderer");
                        event_loop.exit();
                    }
                }
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to create window");
                event_loop.exit();
            }
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if self.menu.screen == AppScreen::InGame
            && !self.paused
            && !self.inventory_open
            && !self.chat_open
            && self.cursor_locked
            && let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
        {
            let sens = self.menu.options.mouse_rad_per_px();
            self.camera.yaw_rad += (dx as f32) * sens;
            self.camera.pitch_rad = (self.camera.pitch_rad - (dy as f32) * sens).clamp(-1.54, 1.54);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.camera.aspect = size.width as f32 / size.height as f32;
                }
                if let Some(r) = &mut self.renderer {
                    r.resize(size);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cx = position.x as f32;
                let cy = position.y as f32;
                self.menu.cursor_px = [cx, cy];
                if self.menu.screen != AppScreen::InGame {
                    if let Some(r) = &mut self.renderer {
                        r.rebuild_menu_ui(&self.menu);
                    }
                    return;
                }
                if let Some(r) = &mut self.renderer
                    && r.hud_model.container.open
                {
                    r.hud_model.container.cursor_px = [cx, cy];
                    let sw = r.config.width.max(1) as f32;
                    let sh = r.config.height.max(1) as f32;
                    let menu = r.hud_model.container.menu;
                    let hov = hit_test_container_slot(sw, sh, menu, [cx, cy]);
                    r.hud_model.container.hovered_slot = hov;
                    if let (Some(btn), Some(slot_idx)) = (self.drag_button, hov)
                        && let Some(bridge) = &self.bridge
                    {
                        let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                            container_id: r.hud_model.container.container_id,
                            state_id: r.hud_model.container.state_id,
                            slot_num: slot_idx as i16,
                            button_num: ((btn << 2) | 1) as i8,
                            mode: 5, // QUICK_CRAFT phase 1 (add slot)
                            carried: (
                                r.hud_model.container.carried.item_id,
                                r.hud_model.container.carried.count,
                            ),
                        });
                    }
                    r.rebuild_hud();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let container_open = self
                    .renderer
                    .as_ref()
                    .is_some_and(|r| r.hud_model.container.open);
                if self.paused || self.inventory_open || container_open || self.chat_open {
                    return;
                }
                let step: isize = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        if y > 0.1 {
                            -1
                        } else if y < -0.1 {
                            1
                        } else {
                            0
                        }
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        if p.y > 4.0 {
                            -1
                        } else if p.y < -4.0 {
                            1
                        } else {
                            0
                        }
                    }
                };
                if step != 0
                    && let Some(r) = &mut self.renderer
                {
                    let cur = r.hud_mut().selected_slot as isize;
                    let next = (cur + step).rem_euclid(9) as usize;
                    r.set_selected_slot(next);
                    if let Some(b) = &self.bridge {
                        let _ = b
                            .action_tx
                            .send(ClientWindowAction::SelectHotbarSlot(next as u16));
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.menu.screen != AppScreen::InGame {
                    if state == ElementState::Pressed
                        && button == MouseButton::Left
                        && let Some(r) = &self.renderer
                    {
                        let sw = r.config.width.max(1) as f32;
                        let sh = r.config.height.max(1) as f32;
                        if let Some(action) = hit_test_menu(sw, sh, &self.menu, self.menu.cursor_px)
                        {
                            self.handle_menu_action(event_loop, action);
                        }
                    }
                    return;
                }
                if self.paused {
                    if state == ElementState::Pressed
                        && button == MouseButton::Left
                        && let Some(r) = &self.renderer
                    {
                        let sw = r.config.width.max(1) as f32;
                        let sh = r.config.height.max(1) as f32;
                        if let Some(action) = hit_test_pause_menu(sw, sh, self.menu.cursor_px) {
                            self.handle_menu_action(event_loop, action);
                        }
                    }
                    return;
                }
                if let Some(r) = &mut self.renderer
                    && r.hud_model.container.open
                {
                    let cid = r.hud_model.container.container_id;
                    let sid = r.hud_model.container.state_id;
                    let carried = (
                        r.hud_model.container.carried.item_id,
                        r.hud_model.container.carried.count,
                    );
                    let sw = r.config.width.max(1) as f32;
                    let sh = r.config.height.max(1) as f32;
                    let cursor = r.hud_model.container.cursor_px;
                    let menu = r.hud_model.container.menu;
                    let rb_hit = if state == ElementState::Pressed {
                        hit_test_recipe_book(sw, sh, &r.hud_model.container, cursor)
                    } else {
                        None
                    };
                    if let Some(action) = rb_hit {
                        let shift_held = self.pressed_keys.contains(&KeyCode::ShiftLeft)
                            || self.pressed_keys.contains(&KeyCode::ShiftRight);
                        let book_type = match menu {
                            ContainerMenuKind::Furnace => 1,
                            ContainerMenuKind::BlastFurnace => 2,
                            ContainerMenuKind::Smoker => 3,
                            _ => 0,
                        };
                        self.recipe_book_search_focused =
                            matches!(action, RecipeBookHitAction::FocusSearch);
                        match action {
                            RecipeBookHitAction::ToggleOpen => {
                                r.hud_mut().container.recipe_book.open =
                                    !r.hud_model.container.recipe_book.open;
                                let is_open = r.hud_model.container.recipe_book.open;
                                let is_filt = r.hud_model.container.recipe_book.craftable_only;
                                if let Some(b) = &self.bridge {
                                    let _ = b.action_tx.send(
                                        ClientWindowAction::RecipeBookChangeSettings {
                                            book_type,
                                            is_open,
                                            is_filtering: is_filt,
                                        },
                                    );
                                }
                            }
                            RecipeBookHitAction::ToggleCraftable => {
                                r.hud_mut().container.recipe_book.craftable_only =
                                    !r.hud_model.container.recipe_book.craftable_only;
                                r.hud_mut().container.recipe_book.page = 0;
                                let is_open = r.hud_model.container.recipe_book.open;
                                let is_filt = r.hud_model.container.recipe_book.craftable_only;
                                if let Some(b) = &self.bridge {
                                    let _ = b.action_tx.send(
                                        ClientWindowAction::RecipeBookChangeSettings {
                                            book_type,
                                            is_open,
                                            is_filtering: is_filt,
                                        },
                                    );
                                }
                            }
                            RecipeBookHitAction::SelectTab(tab) => {
                                r.hud_mut().container.recipe_book.active_tab = tab;
                                r.hud_mut().container.recipe_book.page = 0;
                            }
                            RecipeBookHitAction::PrevPage => {
                                let p = r.hud_model.container.recipe_book.page;
                                r.hud_mut().container.recipe_book.page = p.saturating_sub(1);
                            }
                            RecipeBookHitAction::NextPage => {
                                r.hud_mut().container.recipe_book.page += 1;
                            }
                            RecipeBookHitAction::FocusSearch => {}
                            RecipeBookHitAction::ClickRecipe(recipe_id) => {
                                r.hud_mut().container.recipe_book.ghost_slots.clear();
                                if let Some(b) = &self.bridge {
                                    let _ = b.action_tx.send(ClientWindowAction::PlaceRecipe {
                                        container_id: cid,
                                        recipe_id,
                                        use_max: shift_held,
                                    });
                                }
                            }
                        }
                        r.rebuild_hud();
                        return;
                    }
                    if state == ElementState::Pressed {
                        self.recipe_book_search_focused = false;
                        if let Some(extra_hit) =
                            hit_test_container_extra(sw, sh, &r.hud_model.container, cursor)
                        {
                            match extra_hit {
                                ContainerExtraHit::EnchantButton(btn_idx) => {
                                    r.hud_mut().container.anvil_rename_focused = false;
                                    if let Some(b) = &self.bridge {
                                        let _ = b.action_tx.send(
                                            ClientWindowAction::ContainerButtonClick {
                                                container_id: cid,
                                                button_id: btn_idx as i32,
                                            },
                                        );
                                    }
                                    r.rebuild_hud();
                                    return;
                                }
                                ContainerExtraHit::AnvilRenameBox => {
                                    r.hud_mut().container.anvil_rename_focused = true;
                                    r.rebuild_hud();
                                    return;
                                }
                            }
                        } else if r.hud_model.container.anvil_rename_focused {
                            r.hud_mut().container.anvil_rename_focused = false;
                            r.rebuild_hud();
                        }
                    }
                    let inside_rb =
                        is_inside_recipe_book_panel(sw, sh, &r.hud_model.container, cursor);
                    let hov = hit_test_container_slot(sw, sh, menu, cursor);

                    if state == ElementState::Released {
                        if let Some(btn) = self.drag_button.take()
                            && let Some(bridge) = &self.bridge
                        {
                            let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                container_id: cid,
                                state_id: sid,
                                slot_num: -999,
                                button_num: ((btn << 2) | 2) as i8,
                                mode: 5, // QUICK_CRAFT phase 2 (end)
                                carried,
                            });
                        }
                        if button == MouseButton::Left {
                            self.lmb_held = false;
                        }
                        return;
                    }

                    let shift_held = self.pressed_keys.contains(&KeyCode::ShiftLeft)
                        || self.pressed_keys.contains(&KeyCode::ShiftRight);
                    if let Some(bridge) = &self.bridge {
                        if let Some(slot_idx) = hov {
                            if shift_held {
                                let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                    container_id: cid,
                                    state_id: sid,
                                    slot_num: slot_idx as i16,
                                    button_num: if button == MouseButton::Right { 1 } else { 0 },
                                    mode: 1, // QUICK_MOVE
                                    carried,
                                });
                            } else if button == MouseButton::Left
                                && carried.0 > 0
                                && self.last_slot_click.is_some_and(|(t, s)| {
                                    s == slot_idx && t.elapsed().as_millis() < 320
                                })
                            {
                                self.last_slot_click = None;
                                let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                    container_id: cid,
                                    state_id: sid,
                                    slot_num: slot_idx as i16,
                                    button_num: 0,
                                    mode: 6, // PICKUP_ALL (double-click collect)
                                    carried,
                                });
                            } else {
                                if button == MouseButton::Left {
                                    self.last_slot_click = Some((Instant::now(), slot_idx));
                                }
                                let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                    container_id: cid,
                                    state_id: sid,
                                    slot_num: slot_idx as i16,
                                    button_num: if button == MouseButton::Right { 1 } else { 0 },
                                    mode: 0, // PICKUP
                                    carried,
                                });
                                if carried.0 > 0 {
                                    let btn_code = if button == MouseButton::Right { 1 } else { 0 };
                                    self.drag_button = Some(btn_code);
                                    let _ =
                                        bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                            container_id: cid,
                                            state_id: sid,
                                            slot_num: -999,
                                            button_num: (btn_code << 2) as i8,
                                            mode: 5, // QUICK_CRAFT phase 0 (start)
                                            carried,
                                        });
                                }
                            }
                        } else if !inside_rb
                            && !is_inside_container_panel(sw, sh, menu, cursor)
                            && carried.0 > 0
                        {
                            let _ = bridge.action_tx.send(ClientWindowAction::ContainerClick {
                                container_id: cid,
                                state_id: sid,
                                slot_num: -999,
                                button_num: if button == MouseButton::Right { 1 } else { 0 },
                                mode: 0, // drop carried outside window
                                carried,
                            });
                        }
                    }
                    return;
                }
                if state == ElementState::Released {
                    if button == MouseButton::Left {
                        self.lmb_held = false;
                    }
                    return;
                }
                if self.chat_open || self.inventory_open {
                    return;
                }
                if self.paused {
                    self.paused = false;
                    self.set_cursor_locked(true);
                    if let Some(r) = &mut self.renderer {
                        r.hud_mut().paused = false;
                        r.rebuild_hud();
                    }
                    return;
                }
                if !self.cursor_locked {
                    self.set_cursor_locked(true);
                }
                self.swing_timer = 1.0;
                if let Some(bridge) = &self.bridge {
                    let eye = [
                        f64::from(self.camera.position.x),
                        f64::from(self.camera.position.y),
                        f64::from(self.camera.position.z),
                    ];
                    let fwd = self.camera.forward();
                    let dir = [f64::from(fwd.x), f64::from(fwd.y), f64::from(fwd.z)];
                    match button {
                        MouseButton::Left => {
                            self.lmb_held = true;
                            let _ =
                                bridge
                                    .action_tx
                                    .send(ClientWindowAction::PrimaryAttackOrBreak {
                                        eye_pos: eye,
                                        look_dir: dir,
                                    });
                        }
                        MouseButton::Right => {
                            let _ = bridge.action_tx.send(ClientWindowAction::PlaceLook {
                                eye_pos: eye,
                                look_dir: dir,
                                yaw_deg: self.camera.yaw_rad.to_degrees(),
                                pitch_deg: self.camera.pitch_rad.to_degrees(),
                            });
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        text,
                        ..
                    },
                ..
            } => {
                if self.menu.screen != AppScreen::InGame {
                    if state == ElementState::Pressed {
                        if let Some(rebind) = self.menu.rebinding_action {
                            if code == KeyCode::Escape {
                                self.menu.rebinding_action = None;
                            } else if let Some(mc_key) = keycode_to_mc_name(code) {
                                self.menu.options.keybinds.set(rebind, mc_key.into());
                                self.menu.rebinding_action = None;
                            }
                            if let Some(r) = &mut self.renderer {
                                r.rebuild_menu_ui(&self.menu);
                            }
                            return;
                        }
                        let is_text_screen = matches!(
                            self.menu.screen,
                            AppScreen::CreateWorld
                                | AppScreen::AddServer { .. }
                                | AppScreen::DirectConnect
                        );
                        if is_text_screen {
                            match code {
                                KeyCode::Escape => match self.menu.screen {
                                    AppScreen::CreateWorld => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::CancelCreateWorld,
                                        );
                                    }
                                    AppScreen::AddServer { .. } => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::CancelAddServer,
                                        );
                                    }
                                    AppScreen::DirectConnect => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::CancelDirectConnect,
                                        );
                                    }
                                    _ => {}
                                },
                                KeyCode::Tab => {
                                    self.menu.active_field = 1 - self.menu.active_field;
                                    if let Some(r) = &mut self.renderer {
                                        r.rebuild_menu_ui(&self.menu);
                                    }
                                }
                                KeyCode::Enter | KeyCode::NumpadEnter => match self.menu.screen {
                                    AppScreen::CreateWorld => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::ConfirmCreateWorld,
                                        );
                                    }
                                    AppScreen::AddServer { .. } => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::ConfirmSaveServer,
                                        );
                                    }
                                    AppScreen::DirectConnect => {
                                        self.handle_menu_action(
                                            event_loop,
                                            MenuHitAction::ConfirmDirectConnect,
                                        );
                                    }
                                    _ => {}
                                },
                                KeyCode::Backspace => {
                                    let target = if self.menu.active_field == 0
                                        || self.menu.screen == AppScreen::DirectConnect
                                    {
                                        &mut self.menu.input_primary
                                    } else {
                                        &mut self.menu.input_secondary
                                    };
                                    target.pop();
                                    if let Some(r) = &mut self.renderer {
                                        r.rebuild_menu_ui(&self.menu);
                                    }
                                }
                                _ => {
                                    if let Some(txt) = text.as_deref() {
                                        let target = if self.menu.active_field == 0
                                            || self.menu.screen == AppScreen::DirectConnect
                                        {
                                            &mut self.menu.input_primary
                                        } else {
                                            &mut self.menu.input_secondary
                                        };
                                        let mut changed = false;
                                        for ch in txt.chars() {
                                            if ch.is_ascii()
                                                && !ch.is_ascii_control()
                                                && target.len() < 48
                                            {
                                                target.push(ch);
                                                changed = true;
                                            }
                                        }
                                        if changed && let Some(r) = &mut self.renderer {
                                            r.rebuild_menu_ui(&self.menu);
                                        }
                                    }
                                }
                            }
                            return;
                        }
                        if code == KeyCode::Escape {
                            match self.menu.screen {
                                AppScreen::Options { .. } => {
                                    self.handle_menu_action(event_loop, MenuHitAction::OptionsDone);
                                }
                                AppScreen::Singleplayer | AppScreen::Multiplayer => {
                                    self.handle_menu_action(event_loop, MenuHitAction::BackToTitle);
                                }
                                AppScreen::Connecting => {
                                    self.handle_menu_action(
                                        event_loop,
                                        MenuHitAction::CancelConnecting,
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                    return;
                }
                if self.chat_open {
                    if state == ElementState::Pressed {
                        match code {
                            KeyCode::Escape => {
                                self.chat_open = false;
                                self.set_cursor_locked(true);
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().chat_open = false;
                                    r.hud_mut().chat_input.clear();
                                    r.hud_mut().tab_hint.clear();
                                    r.rebuild_hud();
                                }
                            }
                            KeyCode::Enter => {
                                let msg = self
                                    .renderer
                                    .as_mut()
                                    .map(|r| std::mem::take(&mut r.hud_mut().chat_input))
                                    .unwrap_or_default();
                                self.chat_open = false;
                                self.set_cursor_locked(true);
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().chat_open = false;
                                    r.hud_mut().tab_hint.clear();
                                    r.rebuild_hud();
                                }
                                if !msg.trim().is_empty()
                                    && let Some(b) = &self.bridge
                                {
                                    let _ = b
                                        .action_tx
                                        .send(ClientWindowAction::SendChatOrCommand(msg));
                                }
                            }
                            KeyCode::Backspace => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().chat_input.pop();
                                    let cur = r.hud_mut().chat_input.clone();
                                    r.rebuild_hud();
                                    if cur.starts_with('/')
                                        && let Some(b) = &self.bridge
                                    {
                                        let _ = b
                                            .action_tx
                                            .send(ClientWindowAction::RequestTabComplete(cur));
                                    }
                                }
                            }
                            KeyCode::Tab => {
                                if let Some(r) = &mut self.renderer {
                                    let hint = r.hud_mut().tab_hint.clone();
                                    if !hint.is_empty() {
                                        let input = &mut r.hud_mut().chat_input;
                                        if let Some((prefix, _)) = input.rsplit_once(' ') {
                                            *input = format!("{prefix} {hint}");
                                        } else {
                                            *input = format!("/{hint} ");
                                        }
                                        r.hud_mut().tab_hint.clear();
                                        r.rebuild_hud();
                                    } else if r.hud_mut().chat_input.starts_with('/')
                                        && let Some(b) = &self.bridge
                                    {
                                        let _ = b.action_tx.send(
                                            ClientWindowAction::RequestTabComplete(
                                                r.hud_mut().chat_input.clone(),
                                            ),
                                        );
                                    }
                                }
                            }
                            _ => {
                                if let Some(txt) = text.as_deref()
                                    && let Some(r) = &mut self.renderer
                                {
                                    let mut changed = false;
                                    for ch in txt.chars() {
                                        if ch.is_ascii() && !ch.is_ascii_control() {
                                            r.hud_mut().chat_input.push(ch);
                                            changed = true;
                                        }
                                    }
                                    if changed {
                                        let cur = r.hud_mut().chat_input.clone();
                                        r.rebuild_hud();
                                        if cur.starts_with('/')
                                            && let Some(b) = &self.bridge
                                        {
                                            let _ = b
                                                .action_tx
                                                .send(ClientWindowAction::RequestTabComplete(cur));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return;
                }

                if state == ElementState::Pressed {
                    if self.renderer.as_ref().is_some_and(|r| {
                        r.hud_model.container.open && r.hud_model.container.anvil_rename_focused
                    }) {
                        match code {
                            KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().container.anvil_rename_focused = false;
                                    r.rebuild_hud();
                                }
                                return;
                            }
                            KeyCode::Backspace => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().container.anvil_rename_text.pop();
                                    let name = r.hud_model.container.anvil_rename_text.clone();
                                    r.rebuild_hud();
                                    if let Some(b) = &self.bridge {
                                        let _ = b
                                            .action_tx
                                            .send(ClientWindowAction::RenameItem { name });
                                    }
                                }
                                return;
                            }
                            _ => {
                                if let Some(txt) = text.as_deref() {
                                    let chars: String = txt
                                        .chars()
                                        .filter(|c| c.is_ascii_graphic() || *c == ' ')
                                        .collect();
                                    if !chars.is_empty()
                                        && let Some(r) = &mut self.renderer
                                    {
                                        let q = &mut r.hud_mut().container.anvil_rename_text;
                                        for ch in chars.chars() {
                                            if q.len() < 50 {
                                                q.push(ch);
                                            }
                                        }
                                        let name = q.clone();
                                        r.rebuild_hud();
                                        if let Some(b) = &self.bridge {
                                            let _ = b
                                                .action_tx
                                                .send(ClientWindowAction::RenameItem { name });
                                        }
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    if self.recipe_book_search_focused
                        && self
                            .renderer
                            .as_ref()
                            .is_some_and(|r| r.hud_model.container.open)
                    {
                        match code {
                            KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter => {
                                self.recipe_book_search_focused = false;
                                return;
                            }
                            KeyCode::Backspace => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().container.recipe_book.search_query.pop();
                                    r.hud_mut().container.recipe_book.page = 0;
                                    r.rebuild_hud();
                                }
                                return;
                            }
                            _ => {
                                if let Some(txt) = text.as_deref() {
                                    let chars: String = txt
                                        .chars()
                                        .filter(|c| c.is_ascii_graphic() || *c == ' ')
                                        .collect();
                                    if !chars.is_empty()
                                        && let Some(r) = &mut self.renderer
                                    {
                                        let q = &mut r.hud_mut().container.recipe_book.search_query;
                                        if q.len() < 24 {
                                            q.push_str(&chars);
                                        }
                                        r.hud_mut().container.recipe_book.page = 0;
                                        r.rebuild_hud();
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    match code {
                        KeyCode::Escape => {
                            let open_cid = self.renderer.as_ref().and_then(|r| {
                                r.hud_model
                                    .container
                                    .open
                                    .then_some(r.hud_model.container.container_id)
                            });
                            if let Some(cid) = open_cid {
                                self.drag_button = None;
                                if let Some(b) = &self.bridge {
                                    let _ =
                                        b.action_tx.send(ClientWindowAction::ContainerClose(cid));
                                }
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().container.open = false;
                                    r.hud_mut().container.carried = UiSlotDisplay::default();
                                    r.rebuild_hud();
                                }
                                self.set_cursor_locked(true);
                                return;
                            }
                            if self.inventory_open {
                                self.inventory_open = false;
                                self.set_cursor_locked(true);
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().inventory_open = false;
                                    r.rebuild_hud();
                                }
                                return;
                            }
                            self.paused = !self.paused;
                            self.set_cursor_locked(!self.paused);
                            if let Some(r) = &mut self.renderer {
                                r.hud_mut().paused = self.paused;
                                r.rebuild_hud();
                            }
                            return;
                        }
                        KeyCode::KeyE => {
                            self.paused = false;
                            let was_container_open = self
                                .renderer
                                .as_ref()
                                .is_some_and(|r| r.hud_model.container.open);
                            if was_container_open {
                                self.drag_button = None;
                                if let Some(r) = &mut self.renderer {
                                    let cid = r.hud_model.container.container_id;
                                    if let Some(b) = &self.bridge {
                                        let _ = b
                                            .action_tx
                                            .send(ClientWindowAction::ContainerClose(cid));
                                    }
                                    r.hud_mut().container.open = false;
                                    r.hud_mut().container.carried = UiSlotDisplay::default();
                                    r.rebuild_hud();
                                }
                                self.set_cursor_locked(true);
                                return;
                            }
                            if self
                                .renderer
                                .as_ref()
                                .is_some_and(|r| r.hud_model.mount_jump_charge.is_some())
                                && !self.paused
                                && !self.inventory_open
                                && !self.chat_open
                                && let Some(b) = &self.bridge
                            {
                                let _ = b.action_tx.send(ClientWindowAction::OpenMountInventory);
                                return;
                            }
                            self.inventory_open = !self.inventory_open;
                            self.set_cursor_locked(!self.inventory_open);
                            self.pressed_keys.clear();
                            if let Some(r) = &mut self.renderer {
                                r.hud_mut().paused = false;
                                r.hud_mut().inventory_open = self.inventory_open;
                                r.rebuild_hud();
                            }
                            return;
                        }
                        KeyCode::KeyT | KeyCode::Slash if !self.paused && !self.inventory_open => {
                            self.chat_open = true;
                            self.set_cursor_locked(false);
                            self.pressed_keys.clear();
                            if let Some(r) = &mut self.renderer {
                                r.hud_mut().chat_open = true;
                                r.hud_mut().chat_input = if code == KeyCode::Slash {
                                    "/".into()
                                } else {
                                    String::new()
                                };
                                r.hud_mut().tab_hint.clear();
                                r.rebuild_hud();
                            }
                            return;
                        }
                        KeyCode::KeyX if self.inventory_open => {
                            if let Some(r) = &mut self.renderer {
                                let sel = r.hud_mut().selected_slot.min(8);
                                for off in 0..27usize {
                                    let bp_idx = 9 + ((self.backpack_cycle_idx + off) % 27);
                                    if r.hud_mut().inventory_slots[bp_idx].count > 0 {
                                        r.hud_mut().inventory_slots.swap(sel, bp_idx);
                                        self.backpack_cycle_idx = (bp_idx - 9 + 1) % 27;
                                        r.rebuild_hud();
                                        break;
                                    }
                                }
                            }
                            return;
                        }
                        KeyCode::KeyQ if self.paused => {
                            event_loop.exit();
                            return;
                        }
                        KeyCode::KeyO if self.paused => {
                            self.handle_menu_action(event_loop, MenuHitAction::PauseOptions);
                            return;
                        }
                        KeyCode::KeyM if self.paused => {
                            self.handle_menu_action(
                                event_loop,
                                MenuHitAction::PauseDisconnectToTitle,
                            );
                            return;
                        }
                        KeyCode::KeyQ => {
                            if let Some(r) = &self.renderer
                                && r.hud_model.container.open
                                && let Some(hov) = r.hud_model.container.hovered_slot
                                && let Some(b) = &self.bridge
                            {
                                let ctrl = self.pressed_keys.contains(&KeyCode::ControlLeft)
                                    || self.pressed_keys.contains(&KeyCode::ControlRight);
                                let _ = b.action_tx.send(ClientWindowAction::ContainerClick {
                                    container_id: r.hud_model.container.container_id,
                                    state_id: r.hud_model.container.state_id,
                                    slot_num: hov as i16,
                                    button_num: if ctrl { 1 } else { 0 },
                                    mode: 4, // THROW
                                    carried: (
                                        r.hud_model.container.carried.item_id,
                                        r.hud_model.container.carried.count,
                                    ),
                                });
                                return;
                            }
                        }
                        KeyCode::KeyF => {
                            self.survival_physics = !self.survival_physics;
                            if let Some(r) = &mut self.renderer {
                                r.hud_mut().survival_physics = self.survival_physics;
                                r.rebuild_hud();
                            }
                        }
                        KeyCode::F5 => {
                            self.third_person = !self.third_person;
                            if !self.third_person
                                && let Some(r) = &mut self.renderer
                            {
                                r.set_local_player_model(None);
                            }
                        }
                        KeyCode::KeyR => {
                            if let Some(b) = &self.bridge {
                                let _ = b.action_tx.send(ClientWindowAction::Respawn);
                            }
                        }
                        _ if self.matches_action(code, KeyAction::DebugScreen) => {
                            self.f3_open = !self.f3_open;
                            if let Some(r) = &mut self.renderer {
                                r.hud_mut().f3_open = self.f3_open;
                                r.rebuild_hud();
                            }
                        }
                        _ if self.matches_action(code, KeyAction::TogglePerspective) => {
                            self.third_person = !self.third_person;
                            if !self.third_person
                                && let Some(r) = &mut self.renderer
                            {
                                r.set_local_player_model(None);
                            }
                        }
                        _ => {}
                    }

                    let digit_key = match code {
                        KeyCode::Digit1 => Some(0usize),
                        KeyCode::Digit2 => Some(1),
                        KeyCode::Digit3 => Some(2),
                        KeyCode::Digit4 => Some(3),
                        KeyCode::Digit5 => Some(4),
                        KeyCode::Digit6 => Some(5),
                        KeyCode::Digit7 => Some(6),
                        KeyCode::Digit8 => Some(7),
                        KeyCode::Digit9 => Some(8),
                        _ => None,
                    };
                    if let Some(slot) = digit_key {
                        if let Some(r) = &self.renderer
                            && r.hud_model.container.open
                        {
                            if let Some(hov) = r.hud_model.container.hovered_slot
                                && let Some(b) = &self.bridge
                            {
                                let _ = b.action_tx.send(ClientWindowAction::ContainerClick {
                                    container_id: r.hud_model.container.container_id,
                                    state_id: r.hud_model.container.state_id,
                                    slot_num: hov as i16,
                                    button_num: slot as i8,
                                    mode: 2, // SWAP (hotbar 0..=8)
                                    carried: (
                                        r.hud_model.container.carried.item_id,
                                        r.hud_model.container.carried.count,
                                    ),
                                });
                            }
                        } else if self.inventory_open {
                            if let Some(&(recipe_key, _)) = QUICK_CRAFT_RECIPES.get(slot)
                                && let Some(b) = &self.bridge
                            {
                                let _ = b.action_tx.send(ClientWindowAction::SendChatOrCommand(
                                    format!("/craft {recipe_key}"),
                                ));
                            }
                        } else {
                            if let Some(r) = &mut self.renderer {
                                r.set_selected_slot(slot);
                            }
                            if let Some(b) = &self.bridge {
                                let _ = b
                                    .action_tx
                                    .send(ClientWindowAction::SelectHotbarSlot(slot as u16));
                            }
                        }
                    }
                }

                match state {
                    ElementState::Pressed => {
                        self.pressed_keys.insert(code);
                    }
                    ElementState::Released => {
                        self.pressed_keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().min(0.1);
                self.last_frame = now;

                let mut hud_dirty = false;
                let mut unlock_cursor = false;
                let mut lock_cursor = false;
                if let Some(bridge) = &self.bridge {
                    while let Ok(update) = bridge.scene_rx.try_recv() {
                        match update {
                            RenderSceneUpdate::ReplaceSections {
                                sections,
                                chunk_count,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().chunk_count = chunk_count;
                                    r.upload_sections(&sections);
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::Entities(list) => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_entities(list);
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::TeleportCamera {
                                position,
                                yaw_rad,
                                pitch_rad,
                            } => {
                                self.camera.position = position;
                                self.camera.yaw_rad = yaw_rad;
                                self.camera.pitch_rad = pitch_rad;
                            }
                            RenderSceneUpdate::Vitals { health, food } => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().health = health;
                                    r.hud_mut().food = food;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::DayTime(dt_ticks) => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().day_time_ticks = dt_ticks;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::InventorySlot { slot, item } => {
                                if let Some(r) = &mut self.renderer {
                                    if slot < r.hud_mut().inventory_slots.len() {
                                        r.hud_mut().inventory_slots[slot] =
                                            ui_slot_for_scene_item(&item);
                                        hud_dirty = true;
                                    } else if (36..40).contains(&slot) {
                                        r.update_armor_slot(slot - 36, item.item_id, item.count);
                                        hud_dirty = true;
                                    }
                                }
                            }
                            RenderSceneUpdate::OpenScreen {
                                container_id,
                                menu_type,
                                title,
                            } => {
                                if let Some(menu) = ContainerMenuKind::from_protocol_id(menu_type)
                                    && let Some(r) = &mut self.renderer
                                {
                                    self.paused = false;
                                    self.inventory_open = false;
                                    self.chat_open = false;
                                    self.pressed_keys.clear();
                                    let c = &mut r.hud_mut().container;
                                    c.open = true;
                                    c.container_id = container_id;
                                    c.state_id = 0;
                                    c.menu = menu;
                                    c.title = title;
                                    c.slots = vec![UiSlotDisplay::default(); menu.total_slots()];
                                    c.carried = UiSlotDisplay::default();
                                    c.furnace_data = [0, 0, 0, 60];
                                    c.brewing_data = [0, 0, 400, 20];
                                    c.enchant_costs = [0; 3];
                                    c.enchant_clue_ids = [-1; 3];
                                    c.enchant_clue_lvls = [-1; 3];
                                    c.anvil_cost = 0;
                                    c.anvil_rename_text.clear();
                                    c.anvil_rename_focused = false;
                                    c.hovered_slot = None;
                                    unlock_cursor = true;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::OpenMountScreen {
                                container_id,
                                columns,
                                entity_id: _,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    self.paused = false;
                                    self.inventory_open = false;
                                    self.chat_open = false;
                                    self.pressed_keys.clear();
                                    let cols = columns.clamp(0, 5) as u8;
                                    let menu = ContainerMenuKind::Mount { columns: cols };
                                    let c = &mut r.hud_mut().container;
                                    c.open = true;
                                    c.container_id = container_id;
                                    c.state_id = 0;
                                    c.menu = menu;
                                    c.title = if cols > 0 {
                                        "DONKEY / MULE CHEST".to_owned()
                                    } else {
                                        "HORSE INVENTORY".to_owned()
                                    };
                                    c.slots = vec![UiSlotDisplay::default(); menu.total_slots()];
                                    c.carried = UiSlotDisplay::default();
                                    c.hovered_slot = None;
                                    unlock_cursor = true;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::MountHud { jump_charge, hint } => {
                                if let Some(r) = &mut self.renderer {
                                    let hud = r.hud_mut();
                                    hud.mount_jump_charge = jump_charge;
                                    hud.mount_hint = hint;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::ContainerContent {
                                container_id,
                                state_id,
                                items,
                                carried,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    let c = &mut r.hud_mut().container;
                                    if c.open && c.container_id == container_id {
                                        c.state_id = state_id;
                                        c.slots =
                                            items.iter().map(ui_slot_for_scene_item).collect();
                                        c.carried = ui_slot_for_scene_item(&carried);
                                        hud_dirty = true;
                                    }
                                }
                            }
                            RenderSceneUpdate::ContainerSlot {
                                container_id,
                                state_id,
                                slot,
                                item,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    let c = &mut r.hud_mut().container;
                                    if c.open && c.container_id == container_id {
                                        c.state_id = state_id;
                                        let disp = ui_slot_for_scene_item(&item);
                                        if slot == -1 {
                                            c.carried = disp;
                                        } else if let Some(dst) = c.slots.get_mut(slot as usize) {
                                            *dst = disp;
                                        }
                                        hud_dirty = true;
                                    }
                                }
                            }
                            RenderSceneUpdate::ContainerData {
                                container_id,
                                id,
                                value,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    let c = &mut r.hud_mut().container;
                                    if c.open && c.container_id == container_id {
                                        match c.menu {
                                            ContainerMenuKind::Enchantment => {
                                                match id {
                                                    0..=2 => c.enchant_costs[id as usize] = value,
                                                    4..=6 => {
                                                        c.enchant_clue_ids[(id - 4) as usize] =
                                                            value
                                                    }
                                                    7..=9 => {
                                                        c.enchant_clue_lvls[(id - 7) as usize] =
                                                            value
                                                    }
                                                    _ => {}
                                                }
                                                hud_dirty = true;
                                            }
                                            ContainerMenuKind::Anvil => {
                                                if id == 0 {
                                                    c.anvil_cost = value;
                                                    hud_dirty = true;
                                                }
                                            }
                                            ContainerMenuKind::BrewingStand => {
                                                if (0..4).contains(&id) {
                                                    c.brewing_data[id as usize] = value;
                                                    hud_dirty = true;
                                                }
                                            }
                                            _ => {
                                                if (0..4).contains(&id) {
                                                    c.furnace_data[id as usize] = value;
                                                    hud_dirty = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            RenderSceneUpdate::ContainerClosed(cid) => {
                                if let Some(r) = &mut self.renderer
                                    && r.hud_mut().container.open
                                    && r.hud_mut().container.container_id == cid
                                {
                                    r.hud_mut().container.open = false;
                                    r.hud_mut().container.carried = UiSlotDisplay::default();
                                    r.hud_mut().container.recipe_book.ghost_slots.clear();
                                    self.recipe_book_search_focused = false;
                                    lock_cursor = true;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::RecipeBookSettings {
                                crafting_open,
                                crafting_filtering,
                                ..
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().container.recipe_book.open = crafting_open;
                                    r.hud_mut().container.recipe_book.craftable_only =
                                        crafting_filtering;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::RecipeBookAdd { entries, replace } => {
                                if let Some(r) = &mut self.renderer {
                                    let rb = &mut r.hud_mut().container.recipe_book;
                                    if replace {
                                        rb.entries.clear();
                                    }
                                    for e in entries {
                                        let disp = ui_slot_for_item(e.result_item_id, 1);
                                        rb.entries.push(RecipeBookEntryUi {
                                            id: e.id,
                                            category_id: e.category_id,
                                            result_item_id: e.result_item_id,
                                            result_label: disp.label,
                                            top_color: disp.top_color,
                                            side_color: disp.side_color,
                                            ingredients: e.ingredients,
                                            is_furnace: e.is_furnace,
                                            width: e.width,
                                            height: e.height,
                                        });
                                    }
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::RecipeBookRemove(ids) => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut()
                                        .container
                                        .recipe_book
                                        .entries
                                        .retain(|e| !ids.contains(&e.id));
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::PlaceGhostRecipe {
                                container_id,
                                ghost_slots,
                            } => {
                                if let Some(r) = &mut self.renderer
                                    && r.hud_model.container.container_id == container_id
                                {
                                    r.hud_mut().container.recipe_book.ghost_slots = ghost_slots
                                        .into_iter()
                                        .map(|(slot, id)| (slot, ui_slot_for_item(id, 1)))
                                        .collect();
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::LocalCrackOverlay(crack) => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_local_crack(crack);
                                }
                            }
                            RenderSceneUpdate::RemoteCrackOverlay { breaker_id, crack } => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_remote_crack(breaker_id, crack);
                                }
                            }
                            RenderSceneUpdate::SneakState(sneaking) => {
                                if let Some(r) = &mut self.renderer
                                    && r.hud_mut().sneaking != sneaking
                                {
                                    r.hud_mut().sneaking = sneaking;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::ChatLine(line) => {
                                if let Some(r) = &mut self.renderer {
                                    let lines = &mut r.hud_mut().chat_lines;
                                    lines.push(line);
                                    if lines.len() > 16 {
                                        lines.remove(0);
                                    }
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::TabHint(hint) => {
                                if let Some(r) = &mut self.renderer {
                                    r.hud_mut().tab_hint = hint;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::TargetBlock(tb) => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_target_block(tb);
                                }
                            }
                            RenderSceneUpdate::BlockBreakParticles { pos, state_id } => {
                                if let Some(r) = &mut self.renderer {
                                    r.spawn_block_break_particles(pos, state_id);
                                }
                            }
                            RenderSceneUpdate::LoveHeartParticles(pos) => {
                                if let Some(r) = &mut self.renderer {
                                    r.spawn_love_hearts(pos);
                                }
                            }
                            RenderSceneUpdate::BoneMealParticles(pos) => {
                                if let Some(r) = &mut self.renderer {
                                    r.spawn_bonemeal_sparkles(pos);
                                }
                            }
                            RenderSceneUpdate::PotionSplashParticles { pos, rgba } => {
                                if let Some(r) = &mut self.renderer {
                                    r.spawn_potion_splash(pos, rgba);
                                }
                            }
                            RenderSceneUpdate::WeatherRain(raining) => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_weather_rain(raining);
                                }
                            }
                            RenderSceneUpdate::Experience {
                                progress,
                                level,
                                total_xp,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    r.update_experience(progress, level, total_xp);
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::MobEffectUpdate {
                                effect_id,
                                amplifier,
                                duration_ticks,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    r.apply_mob_effect(effect_id, amplifier, duration_ticks);
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::MobEffectRemove(effect_id) => {
                                if let Some(r) = &mut self.renderer {
                                    r.remove_mob_effect(effect_id);
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::FluidEnv {
                                head_in_water,
                                head_in_lava,
                            } => {
                                if let Some(r) = &mut self.renderer
                                    && (r.hud_model.head_in_water != head_in_water
                                        || r.hud_model.head_in_lava != head_in_lava)
                                {
                                    r.hud_mut().head_in_water = head_in_water;
                                    r.hud_mut().head_in_lava = head_in_lava;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::LocalFluidVitals {
                                on_fire,
                                air_supply,
                            } => {
                                if let Some(r) = &mut self.renderer
                                    && (r.hud_model.on_fire != on_fire
                                        || r.hud_model.air_supply != air_supply)
                                {
                                    r.hud_mut().on_fire = on_fire;
                                    r.hud_mut().air_supply = air_supply;
                                    hud_dirty = true;
                                }
                            }
                            RenderSceneUpdate::PlayerSkin {
                                entity_id,
                                model,
                                skin_rgba,
                                cape_rgba,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    r.set_player_skin(
                                        entity_id,
                                        model,
                                        &skin_rgba,
                                        cape_rgba.as_deref(),
                                    );
                                }
                            }
                            RenderSceneUpdate::MenuServerPing { index, ping } => {
                                if let Some(srv) = self.menu.servers.get_mut(index) {
                                    srv.ping = ping;
                                    if self.menu.screen == AppScreen::Multiplayer
                                        && let Some(r) = &mut self.renderer
                                    {
                                        r.rebuild_menu_ui(&self.menu);
                                    }
                                }
                            }
                            RenderSceneUpdate::MenuWorldsUpdated(worlds) => {
                                self.menu.worlds = worlds;
                                if self.menu.worlds.is_empty() {
                                    self.menu.selected_world = None;
                                } else if self
                                    .menu
                                    .selected_world
                                    .is_none_or(|i| i >= self.menu.worlds.len())
                                {
                                    self.menu.selected_world = Some(0);
                                }
                                if self.menu.screen == AppScreen::Singleplayer
                                    && let Some(r) = &mut self.renderer
                                {
                                    r.rebuild_menu_ui(&self.menu);
                                }
                            }
                            RenderSceneUpdate::MenuConnectionStatus(msg) => {
                                self.menu.status_message = msg;
                                self.menu.error_message.clear();
                                if self.menu.screen == AppScreen::Connecting
                                    && let Some(r) = &mut self.renderer
                                {
                                    r.rebuild_menu_ui(&self.menu);
                                }
                            }
                            RenderSceneUpdate::MenuConnectionError(err) => {
                                self.menu.error_message = err;
                                if self.menu.screen != AppScreen::InGame
                                    && let Some(r) = &mut self.renderer
                                {
                                    r.rebuild_menu_ui(&self.menu);
                                }
                            }
                            RenderSceneUpdate::EnterWorld(payload) => {
                                self.camera = payload.camera.clone();
                                if let Some(win) = &self.window {
                                    let s = win.inner_size();
                                    self.camera.aspect =
                                        s.width.max(1) as f32 / s.height.max(1) as f32;
                                }
                                self.survival_physics = payload.initial_survival;
                                self.paused = false;
                                self.inventory_open = false;
                                self.chat_open = false;
                                self.menu.screen = AppScreen::InGame;
                                self.menu.error_message.clear();
                                self.menu.status_message.clear();
                                self.camera.fov_y_rad = self.menu.options.fov_deg.to_radians();
                                if let Some(r) = &mut self.renderer {
                                    r.set_vsync(self.menu.options.vsync);
                                    r.hud_mut().f3.render_distance =
                                        self.menu.options.render_distance;
                                    r.hud_mut().f3.fov_deg = self.menu.options.fov_deg;
                                    r.hud_mut().f3.vsync = self.menu.options.vsync;
                                    r.hud_mut().f3.max_fps = self.menu.options.max_fps;
                                    r.hud_mut().f3.gui_scale = self.menu.options.gui_scale;
                                    r.enter_world_session(&payload);
                                }
                                lock_cursor = true;
                                hud_dirty = true;
                            }
                            RenderSceneUpdate::DisconnectedToMenu(reason) => {
                                self.paused = false;
                                self.inventory_open = false;
                                self.chat_open = false;
                                self.menu.screen = AppScreen::Title;
                                self.menu.error_message = reason;
                                unlock_cursor = true;
                                if let Some(r) = &mut self.renderer {
                                    r.rebuild_menu_ui(&self.menu);
                                }
                            }
                            RenderSceneUpdate::F3WorldInfo {
                                sky_light,
                                block_light,
                                biome_name,
                                targeted_block,
                                targeted_block_name,
                                targeted_block_props,
                            } => {
                                if let Some(r) = &mut self.renderer {
                                    let f3 = &mut r.hud_mut().f3;
                                    f3.sky_light = sky_light;
                                    f3.block_light = block_light;
                                    f3.biome_name = biome_name;
                                    f3.targeted_block = targeted_block;
                                    f3.targeted_block_name = targeted_block_name;
                                    f3.targeted_block_props = targeted_block_props;
                                    if self.f3_open {
                                        hud_dirty = true;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(r) = &mut self.renderer
                    && r.hud_model.on_fire
                {
                    r.hud_mut().anim_phase += dt;
                    hud_dirty = true;
                }
                if unlock_cursor {
                    self.set_cursor_locked(false);
                } else if lock_cursor {
                    self.set_cursor_locked(true);
                }

                if self.swing_timer > 0.0 {
                    self.swing_timer = (self.swing_timer - dt * 4.5).max(0.0);
                    if let Some(r) = &mut self.renderer {
                        r.hud_mut().hand_swing = 1.0 - self.swing_timer;
                    }
                    hud_dirty = true;
                } else if let Some(r) = &mut self.renderer
                    && r.hud_mut().hand_swing > 0.0
                {
                    r.hud_mut().hand_swing = 0.0;
                    hud_dirty = true;
                }

                if self.menu.screen != AppScreen::InGame {
                    if unlock_cursor {
                        self.set_cursor_locked(false);
                    }
                    self.menu.anim_time += dt;
                    if let Some(r) = &mut self.renderer {
                        r.rebuild_menu_ui(&self.menu);
                        match r.render_menu_only() {
                            Ok(()) => {}
                            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                                if let Some(w) = &self.window {
                                    r.resize(w.inner_size());
                                }
                            }
                            Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                            Err(err) => tracing::warn!(?err, "wgpu menu surface error"),
                        }
                    }
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }

                let container_open = self
                    .renderer
                    .as_ref()
                    .is_some_and(|r| r.hud_model.container.open);
                if !self.paused && !self.inventory_open && !container_open && !self.chat_open {
                    let turn_speed = 2.0;
                    if self.pressed_keys.contains(&KeyCode::ArrowLeft) {
                        self.camera.yaw_rad -= turn_speed * dt;
                    }
                    if self.pressed_keys.contains(&KeyCode::ArrowRight) {
                        self.camera.yaw_rad += turn_speed * dt;
                    }
                    if self.pressed_keys.contains(&KeyCode::ArrowUp) {
                        self.camera.pitch_rad = (self.camera.pitch_rad + turn_speed * dt).min(1.54);
                    }
                    if self.pressed_keys.contains(&KeyCode::ArrowDown) {
                        self.camera.pitch_rad =
                            (self.camera.pitch_rad - turn_speed * dt).max(-1.54);
                    }

                    let sneak = self.survival_physics && self.is_action_pressed(KeyAction::Sneak);
                    let sprint = !sneak && self.is_action_pressed(KeyAction::Sprint);
                    let fwd_xz = self.camera.forward_xz();
                    let right_xz = self.camera.right_xz();
                    let mut move_xz = Vec3::ZERO;
                    let key_w = self.is_action_pressed(KeyAction::Forward);
                    let key_s = self.is_action_pressed(KeyAction::Back);
                    let key_a = self.is_action_pressed(KeyAction::Left);
                    let key_d = self.is_action_pressed(KeyAction::Right);
                    let key_jump = self.is_action_pressed(KeyAction::Jump);
                    if key_w {
                        move_xz += fwd_xz;
                    }
                    if key_s {
                        move_xz -= fwd_xz;
                    }
                    if key_d {
                        move_xz += right_xz;
                    }
                    if key_a {
                        move_xz -= right_xz;
                    }
                    if move_xz.length_squared() > 0.001 {
                        move_xz = move_xz.normalize();
                    }

                    if !self.survival_physics {
                        let fly_speed = if sprint { 28.0 } else { 12.0 };
                        let fwd_3d = self.camera.forward();
                        if key_w {
                            self.camera.position += fwd_3d * fly_speed * dt;
                        }
                        if key_s {
                            self.camera.position -= fwd_3d * fly_speed * dt;
                        }
                        if key_d {
                            self.camera.position += right_xz * fly_speed * dt;
                        }
                        if key_a {
                            self.camera.position -= right_xz * fly_speed * dt;
                        }
                        if key_jump {
                            self.camera.position.y += fly_speed * dt;
                        }
                        if self.pressed_keys.contains(&KeyCode::ShiftLeft) {
                            self.camera.position.y -= fly_speed * dt;
                        }
                    }

                    if self.lmb_held && self.swing_timer <= 0.05 {
                        self.swing_timer = 1.0;
                    }

                    if let Some(bridge) = &self.bridge {
                        let (spd_mult, sel_slot) = self.renderer.as_ref().map_or((1.0, 0), |r| {
                            (r.speed_multiplier(), r.hud_model.selected_slot)
                        });
                        let walk_spd = (if sprint { 5.612 } else { 4.317 }) * f64::from(spd_mult);
                        let fwd = self.camera.forward();
                        let mut input_flags = 0u8;
                        if key_w {
                            input_flags |= 0x01;
                        }
                        if key_s {
                            input_flags |= 0x02;
                        }
                        if key_a {
                            input_flags |= 0x04;
                        }
                        if key_d {
                            input_flags |= 0x08;
                        }
                        if key_jump {
                            input_flags |= 0x10;
                        }
                        if sneak {
                            input_flags |= 0x20;
                        }
                        if sprint && key_w {
                            input_flags |= 0x40;
                        }
                        let _ = bridge.action_tx.send(ClientWindowAction::TickCamera {
                            eye_pos: [
                                f64::from(self.camera.position.x),
                                f64::from(self.camera.position.y),
                                f64::from(self.camera.position.z),
                            ],
                            look_dir: [f64::from(fwd.x), f64::from(fwd.y), f64::from(fwd.z)],
                            wish_xz: [
                                f64::from(move_xz.x) * walk_spd,
                                f64::from(move_xz.z) * walk_spd,
                            ],
                            jump: key_jump,
                            sneak,
                            input_flags,
                            holding_attack: self.lmb_held,
                            selected_slot: sel_slot,
                            survival_physics: self.survival_physics,
                            yaw_deg: self.camera.yaw_rad.to_degrees(),
                            pitch_deg: self.camera.pitch_rad.to_degrees(),
                            dt: f64::from(dt),
                        });
                    }
                } else if self.lmb_held {
                    self.lmb_held = false;
                }

                self.fps_frames += 1;
                self.fps_timer += dt;
                if self.fps_timer >= 0.4 {
                    let fps = (self.fps_frames as f32 / self.fps_timer).round() as u32;
                    let ms = (self.fps_timer * 1000.0) / (self.fps_frames.max(1) as f32);
                    if let (Some(w), Some(r)) = (&self.window, &mut self.renderer) {
                        r.hud_mut().fps = fps;
                        r.hud_mut().frame_ms = ms;
                        r.hud_mut().camera_pos = self.camera.position.to_array();
                        hud_dirty = true;
                        let (vis, tot, ecnt, mdi) = r.draw_stats();
                        let mode = if mdi { "MDI" } else { "MegaBatch" };
                        w.set_title(&format!(
                            "{} | {} FPS ({:.2} ms) | {}: {}/{} secs | Entities: {}",
                            self.base_title, fps, ms, mode, vis, tot, ecnt
                        ));
                    }
                    self.fps_frames = 0;
                    self.fps_timer = 0.0;
                }

                if let Some(r) = &mut self.renderer
                    && r.step_effects(dt)
                {
                    hud_dirty = true;
                }

                if hud_dirty && let Some(r) = &mut self.renderer {
                    let (vis, tot, _, _) = r.draw_stats();
                    r.hud_mut().camera_pos = self.camera.position.to_array();
                    r.hud_mut().f3.yaw_deg = 90.0 - self.camera.yaw_rad.to_degrees();
                    r.hud_mut().f3.pitch_deg = -self.camera.pitch_rad.to_degrees();
                    r.hud_mut().f3.rendered_sections = vis;
                    r.hud_mut().f3.total_sections = tot;
                    r.rebuild_hud();
                }

                if let Some(r) = &mut self.renderer {
                    r.step_particles(dt, self.camera.position);
                    let mut render_cam = self.camera.clone();
                    if self.third_person {
                        let is_sneaking = r.hud_model.sneaking;
                        let eye_off = if is_sneaking { 1.27 } else { 1.62 };
                        let feet = self.camera.position - Vec3::new(0.0, eye_off, 0.0);
                        r.set_local_player_model(Some(RemoteEntityVisual {
                            entity_id: -1,
                            entity_type: generated_entities::id::PLAYER,
                            feet_pos: feet,
                            yaw_deg: 90.0 - self.camera.yaw_rad.to_degrees(),
                            sneaking: is_sneaking,
                            ..Default::default()
                        }));
                        render_cam.position = self.camera.position - self.camera.forward() * 3.8
                            + Vec3::new(0.0, 0.35, 0.0);
                    }
                    match r.render(&render_cam) {
                        Ok(()) => {}
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            if let Some(w) = &self.window {
                                r.resize(w.inner_size());
                            }
                        }
                        Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                        Err(err) => tracing::warn!(?err, "wgpu surface error"),
                    }
                }

                if !self.menu.options.vsync && self.menu.options.max_fps < 260 {
                    let target = std::time::Duration::from_secs_f64(
                        1.0 / f64::from(self.menu.options.max_fps),
                    );
                    let spent = self.last_frame.elapsed();
                    if spent < target {
                        std::thread::sleep(target - spent);
                    }
                }

                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }
}

/// Opens the native `winit` + `wgpu` 3D voxel window with FPS mouse-look, Survival HUD, and Pause Menu.
pub fn run_voxel_window(launch: WindowLaunchConfig) -> Result<()> {
    let event_loop = EventLoop::new().context("create winit event loop")?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = VoxelApp {
        cfg: Some(launch),
        base_title: String::new(),
        bridge: None,
        camera: VoxelCamera::default(),
        window: None,
        renderer: None,
        menu: MenuState::default(),
        f3_open: false,
        pressed_keys: HashSet::new(),
        lmb_held: false,
        drag_button: None,
        recipe_book_search_focused: false,
        last_slot_click: None,
        paused: false,
        inventory_open: false,
        chat_open: false,
        cursor_locked: false,
        survival_physics: true,
        third_person: false,
        swing_timer: 0.0,
        backpack_cycle_idx: 0,
        last_frame: Instant::now(),
        fps_timer: 0.0,
        fps_frames: 0,
    };
    event_loop.run_app(&mut app).context("run winit event loop")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ground_world::ChunkSection;
    use ground_world::mesh::mesh_section;

    #[test]
    fn frustum_culls_chunks_behind_camera_and_keeps_visible_chunks() {
        let cam = VoxelCamera {
            position: Vec3::ZERO,
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            ..Default::default()
        };
        let frustum = Frustum::from_view_proj(cam.view_proj_matrix());

        assert!(frustum.intersects_aabb(Vec3::new(32.0, -8.0, -8.0), Vec3::new(48.0, 8.0, 8.0)));
        assert!(!frustum.intersects_aabb(Vec3::new(-48.0, -8.0, -8.0), Vec3::new(-32.0, 8.0, 8.0)));
    }

    #[test]
    fn mega_buffer_and_mob_outline_meshes_build_cleanly() {
        let mut s0 = ChunkSection::new_air();
        s0.set(1, 1, 1, generated_blocks::default_state::STONE);
        let packed = pack_mega_mesh_batch(&[WorldSectionMesh {
            origin: Vec3::new(32.0, 0.0, 0.0),
            mesh: mesh_section(&s0),
        }]);
        assert_eq!(packed.slots.len(), 1);

        let (verts, idx) = build_entities_and_outline_mesh(
            &[
                RemoteEntityVisual {
                    entity_id: 1,
                    entity_type: generated_entities::id::PIG,
                    feet_pos: Vec3::ZERO,
                    yaw_deg: 0.0,
                    sneaking: false,
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 2,
                    entity_type: generated_entities::id::ZOMBIE,
                    feet_pos: Vec3::new(2.0, 0.0, 0.0),
                    yaw_deg: 90.0,
                    sneaking: false,
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 3,
                    entity_type: generated_entities::id::CREEPER,
                    feet_pos: Vec3::new(4.0, 0.0, 0.0),
                    yaw_deg: 180.0,
                    sneaking: false,
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 4,
                    entity_type: generated_entities::id::SPIDER,
                    feet_pos: Vec3::new(6.0, 0.0, 0.0),
                    yaw_deg: 270.0,
                    sneaking: false,
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 5,
                    entity_type: generated_entities::id::OAK_BOAT,
                    feet_pos: Vec3::new(8.0, 0.0, 0.0),
                    paddle_left: true,
                    paddle_right: false,
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 6,
                    entity_type: generated_entities::id::MINECART,
                    feet_pos: Vec3::new(10.0, 0.0, 0.0),
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 7,
                    entity_type: generated_entities::id::HORSE,
                    feet_pos: Vec3::new(12.0, 0.0, 0.0),
                    horse_tamed: true,
                    has_saddle: true,
                    horse_armor_item: generated_items::id::DIAMOND_HORSE_ARMOR,
                    rope_target: Some(Vec3::new(14.0, 1.2, 0.0)),
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 8,
                    entity_type: generated_entities::id::FISHING_BOBBER,
                    feet_pos: Vec3::new(14.0, 0.0, 2.0),
                    fishing_biting: true,
                    rope_target: Some(Vec3::new(12.0, 1.4, 0.0)),
                    ..Default::default()
                },
            ],
            Some([4, -59, 4]),
        );
        assert!(verts.len() > 400);
        assert!(idx.len() > 600);

        let (_, crack0) = build_scene_entities_particles_and_outline_mesh_with_cracks(
            &[],
            Some(RemoteEntityVisual {
                entity_id: 99,
                entity_type: generated_entities::id::PLAYER,
                feet_pos: Vec3::ZERO,
                yaw_deg: 0.0,
                sneaking: true,
                ..Default::default()
            }),
            &[],
            None,
            &[BlockCrackVisual {
                pos: [4, -59, 4],
                stage: 0,
            }],
        );
        let (_, crack9) = build_scene_entities_particles_and_outline_mesh_with_cracks(
            &[],
            None,
            &[],
            None,
            &[BlockCrackVisual {
                pos: [4, -59, 4],
                stage: 9,
            }],
        );
        assert!(crack9.len() > crack0.len() * 2);

        // Phase 18: Baby mob scaling (< adult height), sheared sheep & 3D XP orbs
        let (adult_v, _) = build_entities_and_outline_mesh(
            &[RemoteEntityVisual {
                entity_id: 10,
                entity_type: generated_entities::id::SHEEP,
                feet_pos: Vec3::ZERO,
                ..Default::default()
            }],
            None,
        );
        let (baby_v, _) = build_entities_and_outline_mesh(
            &[RemoteEntityVisual {
                entity_id: 11,
                entity_type: generated_entities::id::SHEEP,
                feet_pos: Vec3::ZERO,
                is_baby: true,
                sheared: true,
                ..Default::default()
            }],
            None,
        );
        let adult_max_y = adult_v.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
        let baby_max_y = baby_v.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
        assert!(
            baby_max_y < adult_max_y * 0.85,
            "baby sheep must be smaller than adult"
        );

        let (orb_v, orb_i) = build_entities_and_outline_mesh(
            &[RemoteEntityVisual {
                entity_id: 12,
                entity_type: generated_entities::id::EXPERIENCE_ORB,
                feet_pos: Vec3::new(1.0, 64.0, 1.0),
                xp_value: 10,
                ..Default::default()
            }],
            None,
        );
        assert_eq!(orb_v.len(), 48); // inner core cube + outer halo cube
        assert_eq!(orb_i.len(), 72);

        // Phase 19: AreaEffectCloud, SplashPotion, and Tinted Tipped Arrow
        let (pot_v, _) = build_entities_and_outline_mesh(
            &[
                RemoteEntityVisual {
                    entity_id: 20,
                    entity_type: generated_entities::id::AREA_EFFECT_CLOUD,
                    feet_pos: Vec3::new(2.0, 64.0, 2.0),
                    cloud_radius: 3.0,
                    effect_color: Some([135, 163, 99, 255]),
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 21,
                    entity_type: generated_entities::id::SPLASH_POTION,
                    feet_pos: Vec3::new(3.0, 65.0, 3.0),
                    effect_color: Some([248, 36, 35, 255]),
                    ..Default::default()
                },
                RemoteEntityVisual {
                    entity_id: 22,
                    entity_type: generated_entities::id::ARROW,
                    feet_pos: Vec3::new(4.0, 65.0, 4.0),
                    effect_color: Some([51, 235, 255, 255]),
                    ..Default::default()
                },
            ],
            None,
        );
        assert!(pot_v.len() > 100);
    }
}
