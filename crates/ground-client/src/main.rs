pub mod local_server;
pub mod session;

use crate::local_server::{
    LocalServerProcess, create_singleplayer_world, delete_singleplayer_world,
    find_local_server_binary, scan_singleplayer_worlds,
};
use crate::session::{RedactedToken, SessionConfig};
use anyhow::{Context, Result, bail};
use clap::Parser;
use glam::Vec3;
use ground_audio::{AudioCategory, McSoundRequest, SfxEvent, SoundTriggerQueue};
use ground_data::generated_items::id as item_id;
use ground_data::{ClientToolCategory, ClientToolTier, entity_hitbox, item_tool_spec};
use ground_protocol::client::{ClientConnection, login_online, ping_server};
use ground_protocol::config_play::{
    DecodedItemStack, PlayServerEvent, PlayerInputFlags, RemotePlayerInfo, SoundHolder,
    WireRecipeDisplay, bootstrap_play_session, complete_configuration, encode_abort_destroy_block,
    encode_attack_entity, encode_chat_command, encode_chat_message, encode_container_button_click,
    encode_container_click, encode_container_close, encode_interact_entity,
    encode_move_player_pos_rot, encode_move_vehicle, encode_paddle_boat, encode_perform_respawn,
    encode_place_recipe, encode_player_command, encode_player_input,
    encode_recipe_book_change_settings, encode_rename_item, encode_request_command_suggestions,
    encode_set_carried_item, encode_start_destroy_block, encode_stop_destroy_block,
    encode_swing_arm, encode_use_item_air, encode_use_item_on, encode_use_item_on_cursor,
    player_command_action, read_next_play_event,
};
use ground_protocol::generated_packets;
use ground_protocol::packets::ProfileProperty;
use ground_render::{
    ClientWindowAction, EnterWorldPayload, Frustum, LiveRenderBridge, RemoteEntityVisual,
    RenderSceneUpdate, SceneItemStack, VoxelCamera, WindowLaunchConfig, WorldSectionMesh,
    build_frustum_culled_indirect_cmds, pack_mega_mesh_batch, run_voxel_window,
};
use ground_ui::{
    AppScreen, ClientOptions, ServerListEntry, ServerPingState, parse_server_list,
    serialize_server_list,
};
use ground_world::assets::LocalMojangAssets;
use ground_world::block_models::BlockModelRegistry;
use ground_world::mesh::mesh_chunk_column_with_models;
use ground_world::mining::{ClientMiningTracker, MiningNetworkEvent, MiningTier, MiningTool};
use ground_world::physics::{
    ClientWorldMap, PlayerBody, raycast_blocks, raycast_blocks_with_fluids,
};
use ground_world::skins::{
    SkinModel, decode_cape_rgba_64x32, decode_profile_textures, decode_skin_rgba_64x64,
    fetch_validated_texture_png, procedural_default_skin_64x64,
};
use ground_world::{
    ChunkPos, OVERWORLD_MIN_Y, OVERWORLD_SECTIONS, decode_and_mesh_chunks_parallel_with_models,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use tracing::info;
use uuid::Uuid;

fn to_scene_item(st: DecodedItemStack) -> SceneItemStack {
    let glint = st.has_glint();
    SceneItemStack {
        item_id: st.item_id,
        count: st.count,
        damage: st.damage,
        enchantments: st.enchantments,
        glint,
        custom_name: st.custom_name,
        potion_id: st.potion_id,
    }
}

fn argb_u32_to_rgba(argb: u32) -> [u8; 4] {
    [
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
        255,
    ]
}

fn apply_entity_metadata_to_visual(
    vis: &mut RemoteEntityVisual,
    meta: &ground_protocol::config_play::EntityMetadataUpdate,
) {
    if let Some(b) = meta.is_baby {
        vis.is_baby = b;
    }
    if ground_data::is_equine_entity_type(vis.entity_type) {
        if let Some(t) = meta.horse_tamed {
            vis.horse_tamed = t;
        }
        if let Some(v) = meta.horse_variant {
            vis.horse_variant = v;
        }
        if let Some(hc) = meta.horse_has_chest {
            vis.has_chest = hc;
        }
    } else if let Some(sh) = meta.sheared {
        vis.sheared = sh;
    }
    if ground_data::is_boat_entity_type(vis.entity_type) {
        if let Some(pl) = meta.paddle_left {
            vis.paddle_left = pl;
        }
        if let Some(pr) = meta.paddle_right {
            vis.paddle_right = pr;
        }
    }
    if vis.entity_type == ground_data::generated_entities::id::FISHING_BOBBER
        && let Some(biting) = meta.fishing_biting
    {
        vis.fishing_biting = biting;
    }
    if let Some(xv) = meta.xp_value {
        vis.xp_value = xv;
    }
    vis.invisible = meta.invisible;
    vis.glowing = meta.glowing;
    if let Some(radius) = meta.cloud_radius {
        vis.cloud_radius = radius;
    }
    if let Some(col) = meta.cloud_color {
        vis.effect_color = Some(argb_u32_to_rgba(col as u32));
    } else if let Some(ac) = meta.arrow_effect_color {
        vis.effect_color = Some(argb_u32_to_rgba(ac as u32));
    } else if let Some((_, Some(pid))) = meta.item_potion {
        vis.effect_color = Some(ground_data::potion_color_and_name(pid).0);
    }
}

fn apply_entity_equipment_to_visual(
    vis: &mut RemoteEntityVisual,
    slots: &[(u8, DecodedItemStack)],
) {
    for &(slot_id, ref item) in slots {
        match slot_id {
            7 => vis.has_saddle = item.count > 0 && item.item_id == item_id::SADDLE,
            6 => {
                vis.horse_armor_item = if item.count > 0 { item.item_id } else { 0 };
            }
            _ => {}
        }
    }
}

fn refresh_entity_ropes(
    entities: &mut HashMap<i32, RemoteEntityVisual>,
    leash_holders: &HashMap<i32, i32>,
    local_entity_id: i32,
    local_feet: [f64; 3],
) {
    let local_hand = Vec3::new(
        local_feet[0] as f32,
        local_feet[1] as f32 + 1.05,
        local_feet[2] as f32,
    );
    let positions: HashMap<i32, Vec3> = entities
        .iter()
        .map(|(&id, e)| (id, e.feet_pos + Vec3::new(0.0, 1.0, 0.0)))
        .collect();
    for (eid, vis) in entities.iter_mut() {
        if let Some(&holder_eid) = leash_holders.get(eid) {
            vis.rope_target = if holder_eid == local_entity_id {
                Some(local_hand)
            } else {
                positions.get(&holder_eid).copied()
            };
        } else if vis.entity_type == ground_data::generated_entities::id::FISHING_BOBBER {
            vis.rope_target = Some(local_hand);
        } else {
            vis.rope_target = None;
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "solara-ground",
    about = "High-performance Rust Minecraft: Java Edition 26.3 client (Windows & Linux)"
)]
struct Cli {
    /// Ping a Minecraft 26.3 server (e.g. `127.0.0.1:25565`) and exit
    #[arg(long)]
    ping: Option<String>,

    /// Connect to a Minecraft 26.3 server (e.g. `127.0.0.1:25565`) and stream/render the world
    #[arg(long)]
    connect: Option<String>,

    /// Run protocol + chunk decoding + greedy meshing + Mega-Buffer indirect culling without a window
    #[arg(long)]
    headless_smoke: bool,

    /// Run gameplay smoke (AABB physics, DDA raycast, block break/place, /save Anvil command)
    #[arg(long)]
    gameplay_smoke: bool,

    /// Run full Phase 4–6 multiplayer, mobs, PvP/survival health, Tab auto-complete, and Mega-Buffer E2E test
    #[cfg(feature = "dev-offline")]
    #[arg(long)]
    multiplayer_smoke: bool,

    /// Authenticated player username (provided by solara-launcher in online mode)
    #[arg(long)]
    username: Option<String>,

    /// Authenticated player UUID (provided by solara-launcher in online mode)
    #[arg(long)]
    uuid: Option<Uuid>,

    /// Authenticated Minecraft access token (provided by solara-launcher; never logged)
    #[arg(long)]
    access_token: Option<String>,

    /// Path to local Mojang assets directory downloaded from Mojang's official CDN
    #[arg(long, default_value = "./assets")]
    assets_dir: PathBuf,

    /// Directory storing `options.txt`, `servers.dat`, and Singleplayer `worlds/`
    #[arg(long, default_value = ".")]
    game_dir: PathBuf,

    /// Optional path to a locally installed `solara-sky` server binary for Singleplayer mode
    #[arg(long)]
    server_bin: Option<PathBuf>,

    /// Explicitly open the Title Screen menu
    #[arg(long)]
    menu: bool,
}

fn load_options(game_dir: &std::path::Path) -> ClientOptions {
    let path = game_dir.join("options.txt");
    match std::fs::read_to_string(&path) {
        Ok(raw) => ClientOptions::parse_options_txt(&raw),
        Err(_) => ClientOptions::default(),
    }
}

fn save_options(game_dir: &std::path::Path, opts: &ClientOptions) {
    let _ = std::fs::create_dir_all(game_dir);
    let _ = std::fs::write(game_dir.join("options.txt"), opts.to_options_txt());
}

fn apply_audio_options(sfx: &mut SoundTriggerQueue, opts: &ClientOptions) {
    let v = sfx.volumes_mut();
    v.set(AudioCategory::Master, opts.audio.master);
    v.set(AudioCategory::Music, opts.audio.music);
    v.set(AudioCategory::Records, opts.audio.records);
    v.set(AudioCategory::Weather, opts.audio.weather);
    v.set(AudioCategory::Blocks, opts.audio.blocks);
    v.set(AudioCategory::Hostile, opts.audio.hostile);
    v.set(AudioCategory::Neutral, opts.audio.neutral);
    v.set(AudioCategory::Players, opts.audio.players);
    v.set(AudioCategory::Ambient, opts.audio.ambient);
    v.set(AudioCategory::Voice, opts.audio.voice);
    v.set(AudioCategory::Ui, opts.audio.ui);
}

fn load_servers(game_dir: &std::path::Path) -> Vec<ServerListEntry> {
    let path = game_dir.join("servers.dat");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        let parsed = parse_server_list(&raw);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    vec![ServerListEntry::new("Local Solara-Sky", "127.0.0.1:25565")]
}

fn save_servers(game_dir: &std::path::Path, servers: &[ServerListEntry]) {
    let _ = std::fs::create_dir_all(game_dir);
    let _ = std::fs::write(game_dir.join("servers.dat"), serialize_server_list(servers));
}

fn spawn_async_server_pings(
    scene_tx: mpsc::Sender<RenderSceneUpdate>,
    targets: Vec<(usize, String)>,
) {
    for (index, addr) in targets {
        let tx = scene_tx.clone();
        tokio::spawn(async move {
            let ping = match parse_host_port(&addr) {
                Ok((host, port)) => {
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(3),
                        ping_server(host, port),
                    )
                    .await
                    {
                        Ok(Ok((status, rtt))) => ServerPingState::Online {
                            motd: status.description.as_plain_text(),
                            players_online: status.players.online as i32,
                            players_max: status.players.max as i32,
                            latency_ms: rtt.as_millis() as u64,
                            protocol: status.version.protocol,
                        },
                        Ok(Err(e)) => ServerPingState::Offline(e.to_string()),
                        Err(_) => ServerPingState::Offline("TIMEOUT".into()),
                    }
                }
                Err(e) => ServerPingState::Offline(e.to_string()),
            };
            let _ = tx.send(RenderSceneUpdate::MenuServerPing { index, ping });
        });
    }
}

fn build_f3_world_info(world_map: &ClientWorldMap, target: Option<[i32; 3]>) -> RenderSceneUpdate {
    let (targeted_block_name, targeted_block_props) = if let Some([x, y, z]) = target {
        let st = world_map.get_block(x, y, z);
        let name = ground_world::generated_blocks::block_by_state_id(st)
            .map(|b| format!("minecraft:{}", b.name))
            .unwrap_or_default();
        let mut props_buf = [("", ""); 16];
        let n = ground_world::generated_blocks::state_properties_buf(st, &mut props_buf);
        let props = props_buf[..n]
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        (name, props)
    } else {
        (String::new(), Vec::new())
    };
    RenderSceneUpdate::F3WorldInfo {
        sky_light: 15,
        block_light: 0,
        biome_name: "minecraft:plains".into(),
        targeted_block: target,
        targeted_block_name,
        targeted_block_props,
    }
}

fn parse_host_port(addr: &str) -> Result<(&str, u16)> {
    if let Some((host, port_str)) = addr.rsplit_once(':') {
        let port: u16 = port_str
            .parse()
            .with_context(|| format!("invalid port in '{addr}'"))?;
        Ok((host, port))
    } else {
        Ok((addr, 25565))
    }
}

fn flatten_chunk_meshes(
    chunk_meshes: &HashMap<ChunkPos, Vec<WorldSectionMesh>>,
) -> Vec<WorldSectionMesh> {
    let mut flat = Vec::new();
    for list in chunk_meshes.values() {
        flat.extend(list.iter().cloned());
    }
    flat
}

/// Ray-AABB intersection against visible entities within `max_reach` blocks (for melee combat!).
fn raycast_entity_target(
    entities: &HashMap<i32, RemoteEntityVisual>,
    origin: [f64; 3],
    dir: [f64; 3],
    max_reach: f64,
) -> Option<i32> {
    let mut best: Option<(f64, i32)> = None;
    for (&eid, ent) in entities {
        let (w, h) = entity_hitbox(ent.entity_type);
        let half = f64::from(w) * 0.5;
        let min_b = [
            f64::from(ent.feet_pos.x) - half,
            f64::from(ent.feet_pos.y),
            f64::from(ent.feet_pos.z) - half,
        ];
        let max_b = [
            f64::from(ent.feet_pos.x) + half,
            f64::from(ent.feet_pos.y + h),
            f64::from(ent.feet_pos.z) + half,
        ];

        let mut tmin = 0.0f64;
        let mut tmax = max_reach;
        let mut hit = true;
        for axis in 0..3 {
            if dir[axis].abs() < 1e-9 {
                if origin[axis] < min_b[axis] || origin[axis] > max_b[axis] {
                    hit = false;
                    break;
                }
            } else {
                let inv = 1.0 / dir[axis];
                let mut t1 = (min_b[axis] - origin[axis]) * inv;
                let mut t2 = (max_b[axis] - origin[axis]) * inv;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax {
                    hit = false;
                    break;
                }
            }
        }
        if hit && best.is_none_or(|(best_t, _)| tmin < best_t) {
            best = Some((tmin, eid));
        }
    }
    best.map(|(_, id)| id)
}

const fn map_mining_tool(cat: ClientToolCategory) -> MiningTool {
    match cat {
        ClientToolCategory::None => MiningTool::None,
        ClientToolCategory::Pickaxe => MiningTool::Pickaxe,
        ClientToolCategory::Axe => MiningTool::Axe,
        ClientToolCategory::Shovel => MiningTool::Shovel,
        ClientToolCategory::Hoe => MiningTool::Hoe,
        ClientToolCategory::Sword => MiningTool::Sword,
        ClientToolCategory::Shears => MiningTool::Shears,
    }
}

const fn map_mining_tier(tier: ClientToolTier) -> MiningTier {
    match tier {
        ClientToolTier::None => MiningTier::None,
        ClientToolTier::WoodOrGold => MiningTier::WoodOrGold,
        ClientToolTier::Stone => MiningTier::Stone,
        ClientToolTier::Iron => MiningTier::Iron,
        ClientToolTier::Diamond => MiningTier::Diamond,
        ClientToolTier::Netherite => MiningTier::Netherite,
    }
}

struct LiveBridgeInit {
    world_map: ClientWorldMap,
    chunk_meshes: HashMap<ChunkPos, Vec<WorldSectionMesh>>,
    model_registry: BlockModelRegistry,
    initial_entities: Vec<RemoteEntityVisual>,
    initial_players: Vec<RemotePlayerInfo>,
    initial_inventory: [(u32, u8); 40],
    initial_entity_links: Vec<(i32, i32)>,
    initial_passengers: Vec<(i32, Vec<i32>)>,
    local_entity_id: i32,
    local_uuid: uuid::Uuid,
    spawn_feet: [f64; 3],
    assets_dir: PathBuf,
    game_dir: PathBuf,
    initial_options: ClientOptions,
}

struct WireSoundDispatch {
    sound: SoundHolder,
    source: ground_protocol::config_play::SoundSource,
    listener: [f32; 3],
    listener_yaw_deg: f32,
    src_pos: [f32; 3],
    volume: f32,
    pitch: f32,
    seed: i64,
}

fn dispatch_wire_sound(
    sfx: &mut SoundTriggerQueue,
    local_assets: Option<&LocalMojangAssets>,
    d: WireSoundDispatch,
) {
    let reader_closure = local_assets.map(|a| move |k: &str| a.read_asset_bytes(k));
    let reader_opt = reader_closure
        .as_ref()
        .map(|cb| cb as ground_audio::AssetReader<'_>);
    let cat = AudioCategory::from_protocol_ordinal(d.source as i32);
    match d.sound {
        SoundHolder::RegistryId(id) => {
            sfx.trigger_sound_id(
                id,
                cat,
                d.listener,
                d.listener_yaw_deg,
                Some(d.src_pos),
                d.volume,
                d.pitch,
                d.seed as u64,
                reader_opt,
            );
        }
        SoundHolder::DirectLocation { location, .. } => {
            sfx.trigger_mc_sound(
                McSoundRequest {
                    sound_key: &location,
                    category: cat,
                    listener_pos: d.listener,
                    listener_yaw_deg: d.listener_yaw_deg,
                    source_pos: Some(d.src_pos),
                    volume: d.volume,
                    pitch: d.pitch,
                    seed: d.seed as u64,
                },
                reader_opt,
            );
        }
    }
}

fn spawn_player_skin_load(
    scene_tx: mpsc::Sender<RenderSceneUpdate>,
    http: reqwest::Client,
    entity_id: i32,
    uuid: uuid::Uuid,
    props: Vec<ProfileProperty>,
) {
    let default_model = SkinModel::default_for_uuid(uuid);
    let fallback_rgba = procedural_default_skin_64x64(uuid, default_model);
    let _ = scene_tx.send(RenderSceneUpdate::PlayerSkin {
        entity_id,
        model: default_model,
        skin_rgba: fallback_rgba,
        cape_rgba: None,
    });

    let Some(resolved) = decode_profile_textures(&props, uuid) else {
        return;
    };
    if resolved.skin_url.is_none() && resolved.cape_url.is_none() {
        return;
    }

    tokio::spawn(async move {
        let model = resolved.skin_model;
        let skin_rgba = if let Some(url) = &resolved.skin_url {
            match fetch_validated_texture_png(&http, url)
                .await
                .and_then(|bytes| decode_skin_rgba_64x64(&bytes))
            {
                Ok(rgba) => rgba,
                Err(_) => procedural_default_skin_64x64(uuid, model),
            }
        } else {
            procedural_default_skin_64x64(uuid, model)
        };
        let cape_rgba = if let Some(url) = &resolved.cape_url {
            fetch_validated_texture_png(&http, url)
                .await
                .and_then(|bytes| decode_cape_rgba_64x32(&bytes))
                .ok()
        } else {
            None
        };
        let _ = scene_tx.send(RenderSceneUpdate::PlayerSkin {
            entity_id,
            model,
            skin_rgba,
            cape_rgba,
        });
    });
}

fn spawn_live_network_bridge(mut conn: ClientConnection, init: LiveBridgeInit) -> LiveRenderBridge {
    use generated_packets::play::serverbound as c2s;

    let LiveBridgeInit {
        mut world_map,
        mut chunk_meshes,
        model_registry,
        initial_entities,
        initial_players,
        initial_inventory,
        initial_entity_links,
        initial_passengers,
        local_entity_id,
        local_uuid,
        spawn_feet,
        assets_dir,
        game_dir,
        initial_options,
    } = init;

    let (scene_tx, scene_rx) = mpsc::channel::<RenderSceneUpdate>();
    let (action_tx, action_rx) = mpsc::channel::<ClientWindowAction>();

    let mut player_profiles: HashMap<uuid::Uuid, Vec<ProfileProperty>> = HashMap::new();
    for info in initial_players {
        if !info.properties.is_empty() {
            player_profiles.insert(info.uuid, info.properties);
        }
    }
    let mut player_uuids_by_eid: HashMap<i32, uuid::Uuid> = HashMap::new();
    let mut entities: HashMap<i32, RemoteEntityVisual> = initial_entities
        .into_iter()
        .map(|e| (e.entity_id, e))
        .collect();
    let mut leash_holders: HashMap<i32, i32> = HashMap::new();
    for (eid, hid) in initial_entity_links {
        if hid > 0 {
            leash_holders.insert(eid, hid);
        }
    }
    let mut riding_entity_id: Option<i32> = None;
    for (vid, pass) in initial_passengers {
        if pass.contains(&local_entity_id) {
            riding_entity_id = Some(vid);
        }
    }
    refresh_entity_ropes(&mut entities, &leash_holders, local_entity_id, spawn_feet);
    let mut inv_items = [0u32; 36];
    for (idx, &(iid, cnt)) in initial_inventory.iter().take(36).enumerate() {
        inv_items[idx] = if cnt > 0 { iid } else { 0 };
    }

    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            return;
        };

        rt.block_on(async move {
            let mut body = PlayerBody::new(spawn_feet);
            let mut net_effects = ground_effects::ClientEffects::new();
            let mut mining_tracker = ClientMiningTracker::new();
            let local_assets = LocalMojangAssets::open(&assets_dir, None).ok();
            let mut sfx = SoundTriggerQueue::new(&assets_dir);
            apply_audio_options(&mut sfx, &initial_options);
            let mut last_f3_target: Option<[i32; 3]> = None;
            if let Some(assets) = &local_assets {
                sfx.preload_from_asset_reader(&|k| assets.read_asset_bytes(k));
            }
            let http = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            spawn_player_skin_load(
                scene_tx.clone(),
                http.clone(),
                local_entity_id,
                local_uuid,
                player_profiles.get(&local_uuid).cloned().unwrap_or_default(),
            );
            let mut next_seq = 1i32;
            let mut next_tab_tx = 100i32;
            let mut last_xp_level = 0i32;
            let mut last_input_flags = 0u8;
            let mut last_selected_slot = 0usize;
            let mut last_yaw_deg = 0.0f32;
            let mut mount_jump_charge = 0.0f32;
            let mut was_holding_jump = false;
            let mut last_paddles = (false, false);
            let mut net_accum = 0.0f64;
            let mut step_accum = 0.0f64;
            let mut drain_tick = tokio::time::interval(std::time::Duration::from_millis(16));
            drain_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = drain_tick.tick() => {
                        let mut disconnected = false;
                        loop {
                            match action_rx.try_recv() {
                                Ok(ClientWindowAction::TickCamera {
                                    eye_pos,
                                    look_dir,
                                    wish_xz,
                                    jump,
                                    sneak,
                                    input_flags,
                                    holding_attack,
                                    selected_slot,
                                    survival_physics,
                                    yaw_deg,
                                    pitch_deg,
                                    dt,
                                }) => {
                                    if input_flags != last_input_flags {
                                        last_input_flags = input_flags;
                                        let _ = conn.send_packet(
                                            c2s::PLAYER_INPUT,
                                            &encode_player_input(PlayerInputFlags { raw: input_flags }),
                                        ).await;
                                    }
                                    last_yaw_deg = yaw_deg;
                                    net_effects.step(dt as f32);

                                    if sneak && riding_entity_id.take().is_some() {
                                        mount_jump_charge = 0.0;
                                        was_holding_jump = false;
                                        last_paddles = (false, false);
                                        let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                            jump_charge: None,
                                            hint: None,
                                        });
                                    }

                                    if let Some(vid) = riding_entity_id
                                        && let Some(r_ent) = entities.get(&vid).copied()
                                    {
                                        if ground_data::is_boat_entity_type(r_ent.entity_type) {
                                            let p_left = (input_flags & 0x05) != 0;
                                            let p_right = (input_flags & 0x09) != 0;
                                            if (p_left, p_right) != last_paddles {
                                                last_paddles = (p_left, p_right);
                                                let _ = conn
                                                    .send_packet(
                                                        c2s::PADDLE_BOAT,
                                                        &encode_paddle_boat(p_left, p_right),
                                                    )
                                                    .await;
                                            }
                                            let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                                jump_charge: None,
                                                hint: Some("Boat — WASD steer, Shift dismount".into()),
                                            });
                                        } else if ground_data::is_equine_entity_type(r_ent.entity_type) {
                                            if jump {
                                                mount_jump_charge =
                                                    (mount_jump_charge + dt as f32 * 1.15).min(1.0);
                                                was_holding_jump = true;
                                            } else if was_holding_jump {
                                                let power =
                                                    (mount_jump_charge * 100.0).round() as i32;
                                                let _ = conn
                                                    .send_packet(
                                                        c2s::PLAYER_COMMAND,
                                                        &encode_player_command(
                                                            local_entity_id,
                                                            player_command_action::START_RIDING_JUMP,
                                                            power.clamp(0, 100),
                                                        ),
                                                    )
                                                    .await;
                                                mount_jump_charge = 0.0;
                                                was_holding_jump = false;
                                            }
                                            let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                                jump_charge: Some(mount_jump_charge),
                                                hint: Some(
                                                    "Mount — E chest, Space jump, Shift dismount"
                                                        .into(),
                                                ),
                                            });
                                        }
                                    }

                                    let effective_eye = if let Some(vid) = riding_entity_id
                                        && let Some(r_ent) = entities.get_mut(&vid)
                                    {
                                        let can_steer = ground_data::is_boat_entity_type(r_ent.entity_type)
                                            || (ground_data::is_equine_entity_type(r_ent.entity_type)
                                                && r_ent.has_saddle);
                                        if can_steer && (wish_xz[0].abs() > 0.02 || wish_xz[1].abs() > 0.02) {
                                            let spd = if ground_data::is_equine_entity_type(r_ent.entity_type) {
                                                8.5
                                            } else {
                                                6.2
                                            };
                                            r_ent.feet_pos.x += (wish_xz[0] * spd * dt) as f32;
                                            r_ent.feet_pos.z += (wish_xz[1] * spd * dt) as f32;
                                            r_ent.yaw_deg = yaw_deg;
                                            let _ = conn
                                                .send_packet(
                                                    c2s::MOVE_VEHICLE,
                                                    &encode_move_vehicle(
                                                        [
                                                            f64::from(r_ent.feet_pos.x),
                                                            f64::from(r_ent.feet_pos.y),
                                                            f64::from(r_ent.feet_pos.z),
                                                        ],
                                                        yaw_deg,
                                                        pitch_deg,
                                                        true,
                                                    ),
                                                )
                                                .await;
                                        }
                                        body.feet_pos = [
                                            f64::from(r_ent.feet_pos.x),
                                            f64::from(r_ent.feet_pos.y) + 0.35,
                                            f64::from(r_ent.feet_pos.z),
                                        ];
                                        let eye = [
                                            body.feet_pos[0],
                                            body.feet_pos[1] + 1.45,
                                            body.feet_pos[2],
                                        ];
                                        let _ = scene_tx.send(RenderSceneUpdate::TeleportCamera {
                                            position: Vec3::new(
                                                eye[0] as f32,
                                                eye[1] as f32,
                                                eye[2] as f32,
                                            ),
                                            yaw_rad: yaw_deg.to_radians(),
                                            pitch_rad: pitch_deg.to_radians(),
                                        });
                                        eye
                                    } else if survival_physics {
                                        body.step_with_effects(
                                            &world_map,
                                            wish_xz,
                                            jump,
                                            sneak,
                                            f64::from(net_effects.speed_multiplier()),
                                            f64::from(net_effects.jump_velocity_bonus()),
                                            net_effects.has_slow_falling(),
                                            dt,
                                        );
                                        let _ = scene_tx.send(RenderSceneUpdate::SneakState(body.sneaking));
                                        let _ = scene_tx.send(RenderSceneUpdate::FluidEnv {
                                            head_in_water: body.head_in_water,
                                            head_in_lava: body.head_in_lava,
                                        });
                                        if body.on_ground
                                            && !body.sneaking
                                            && (wish_xz[0].abs() > 0.1 || wish_xz[1].abs() > 0.1)
                                        {
                                            step_accum += dt;
                                            if step_accum >= 0.38 {
                                                step_accum = 0.0;
                                                sfx.trigger_spatial(
                                                    SfxEvent::Footstep,
                                                    [body.feet_pos[0] as f32, body.feet_pos[1] as f32, body.feet_pos[2] as f32],
                                                    [body.feet_pos[0] as f32, body.feet_pos[1] as f32, body.feet_pos[2] as f32],
                                                );
                                            }
                                        }
                                        let eye = body.eye_pos();
                                        let _ = scene_tx.send(RenderSceneUpdate::TeleportCamera {
                                            position: Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
                                            yaw_rad: yaw_deg.to_radians(),
                                            pitch_rad: pitch_deg.to_radians(),
                                        });
                                        eye
                                    } else {
                                        body.sneaking = false;
                                        let _ = scene_tx.send(RenderSceneUpdate::SneakState(false));
                                        let (ex, ey, ez) = (
                                            eye_pos[0].floor() as i32,
                                            eye_pos[1].floor() as i32,
                                            eye_pos[2].floor() as i32,
                                        );
                                        let _ = scene_tx.send(RenderSceneUpdate::FluidEnv {
                                            head_in_water: world_map.is_water_block(ex, ey, ez),
                                            head_in_lava: world_map.is_lava_block(ex, ey, ez),
                                        });
                                        body.feet_pos = [eye_pos[0], eye_pos[1] - 1.62, eye_pos[2]];
                                        body.velocity = [0.0, 0.0, 0.0];
                                        eye_pos
                                    };

                                    last_selected_slot = selected_slot.min(8);
                                    let ray_hit = raycast_blocks(&world_map, effective_eye, look_dir, 6.0);
                                    let target = ray_hit.map(|h| [h.block_pos.0, h.block_pos.1, h.block_pos.2]);
                                    let _ = scene_tx.send(RenderSceneUpdate::TargetBlock(target));
                                    if target != last_f3_target {
                                        last_f3_target = target;
                                        let _ = scene_tx.send(build_f3_world_info(&world_map, target));
                                    }

                                    let entity_blocking = raycast_entity_target(&entities, effective_eye, look_dir, 3.8).is_some();
                                    let ray_mining = ray_hit.map(|h| {
                                        let st = world_map.get_block(h.block_pos.0, h.block_pos.1, h.block_pos.2);
                                        (h.block_pos, h.face_direction as u8, st)
                                    });
                                    let held_item = inv_items[selected_slot.min(8)];
                                    let (cat, tier, spd) = item_tool_spec(held_item);
                                    let mining_effect_mult = net_effects.mining_speed_multiplier(
                                        if survival_physics {
                                            body.head_in_water
                                        } else {
                                            false
                                        },
                                    );
                                    let mining_events = mining_tracker.step_with_effect_mult(
                                        holding_attack && !entity_blocking,
                                        !survival_physics,
                                        ray_mining,
                                        map_mining_tool(cat),
                                        map_mining_tier(tier),
                                        spd,
                                        if survival_physics { body.on_ground } else { true },
                                        if survival_physics { body.in_water } else { false },
                                        mining_effect_mult,
                                        dt as f32,
                                    );
                                    for mev in mining_events {
                                        match mev {
                                            MiningNetworkEvent::Start { pos, face } => {
                                                let seq = next_seq;
                                                next_seq += 1;
                                                let _ = conn.send_packet(
                                                    c2s::PLAYER_ACTION,
                                                    &encode_start_destroy_block(pos, face, seq),
                                                ).await;
                                            }
                                            MiningNetworkEvent::Abort { pos, face } => {
                                                let seq = next_seq;
                                                next_seq += 1;
                                                let _ = conn.send_packet(
                                                    c2s::PLAYER_ACTION,
                                                    &encode_abort_destroy_block(pos, face, seq),
                                                ).await;
                                            }
                                            MiningNetworkEvent::InstantBreak { pos, face } => {
                                                sfx.trigger_spatial(
                                                    SfxEvent::BlockBreak,
                                                    [effective_eye[0] as f32, effective_eye[1] as f32, effective_eye[2] as f32],
                                                    [pos.0 as f32, pos.1 as f32, pos.2 as f32],
                                                );
                                                let s0 = next_seq;
                                                let s1 = next_seq + 1;
                                                next_seq += 2;
                                                let _ = conn.send_packet(
                                                    c2s::PLAYER_ACTION,
                                                    &encode_start_destroy_block(pos, face, s0),
                                                ).await;
                                                let _ = conn.send_packet(
                                                    c2s::PLAYER_ACTION,
                                                    &encode_stop_destroy_block(pos, face, s1),
                                                ).await;
                                            }
                                            MiningNetworkEvent::Finish { pos, face } => {
                                                sfx.trigger_spatial(
                                                    SfxEvent::BlockBreak,
                                                    [effective_eye[0] as f32, effective_eye[1] as f32, effective_eye[2] as f32],
                                                    [pos.0 as f32, pos.1 as f32, pos.2 as f32],
                                                );
                                                let seq = next_seq;
                                                next_seq += 1;
                                                let _ = conn.send_packet(
                                                    c2s::PLAYER_ACTION,
                                                    &encode_stop_destroy_block(pos, face, seq),
                                                ).await;
                                            }
                                        }
                                    }
                                    let _ = scene_tx.send(RenderSceneUpdate::LocalCrackOverlay(
                                        mining_tracker.active_crack(),
                                    ));

                                    net_accum += dt;
                                    if net_accum >= 0.05 {
                                        net_accum = 0.0;
                                        let _ = conn.send_packet(
                                            c2s::MOVE_PLAYER_POS_ROT,
                                            &encode_move_player_pos_rot(
                                                body.feet_pos,
                                                yaw_deg,
                                                pitch_deg,
                                                if survival_physics { body.on_ground } else { false },
                                            ),
                                        ).await;
                                    }
                                }
                                Ok(ClientWindowAction::SelectHotbarSlot(slot)) => {
                                    last_selected_slot = usize::from(slot).min(8);
                                    sfx.trigger_spatial(SfxEvent::UiClick, [0.0; 3], [0.0; 3]);
                                    let _ = conn.send_packet(
                                        c2s::SET_CARRIED_ITEM,
                                        &encode_set_carried_item(slot),
                                    ).await;
                                }
                                Ok(ClientWindowAction::PrimaryAttackOrBreak { eye_pos, look_dir }) => {
                                    let _ = conn.send_packet(c2s::PUNCH, &encode_swing_arm()).await;
                                    if let Some(target_entity) = raycast_entity_target(&entities, eye_pos, look_dir, 3.8) {
                                        sfx.trigger_spatial(SfxEvent::Hurt, [eye_pos[0] as f32, eye_pos[1] as f32, eye_pos[2] as f32], [eye_pos[0] as f32, eye_pos[1] as f32, eye_pos[2] as f32]);
                                        let _ = conn.send_packet(
                                            c2s::ATTACK,
                                            &encode_attack_entity(target_entity),
                                        ).await;
                                    }
                                }
                                Ok(ClientWindowAction::PlaceLook {
                                    eye_pos,
                                    look_dir,
                                    yaw_deg,
                                    pitch_deg,
                                }) => {
                                    // First check if aiming at an interactable mob or vehicle within 4.5 blocks
                                    let mob_target = entities
                                        .values()
                                        .filter(|e| {
                                            matches!(
                                                e.entity_type,
                                                ground_data::generated_entities::id::PIG
                                                    | ground_data::generated_entities::id::COW
                                                    | ground_data::generated_entities::id::SHEEP
                                                    | ground_data::generated_entities::id::CHICKEN
                                            ) || ground_data::is_equine_entity_type(e.entity_type)
                                                || ground_data::is_boat_entity_type(e.entity_type)
                                                || ground_data::is_minecart_entity_type(e.entity_type)
                                        })
                                        .filter_map(|e| {
                                            let dx = f64::from(e.feet_pos.x) - eye_pos[0];
                                            let dy = f64::from(e.feet_pos.y + 0.5) - eye_pos[1];
                                            let dz = f64::from(e.feet_pos.z) - eye_pos[2];
                                            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                                            if dist <= 4.5 && dist > 0.1 {
                                                let dot = (dx * look_dir[0] + dy * look_dir[1] + dz * look_dir[2]) / dist;
                                                (dot > 0.85).then_some((e.entity_id, dist))
                                            } else {
                                                None
                                            }
                                        })
                                        .min_by(|a, b| a.1.total_cmp(&b.1))
                                        .map(|(id, _)| id);
                                    if let Some(target_eid) = mob_target {
                                        let secondary = (last_input_flags & 0x20) != 0;
                                        let _ = conn
                                            .send_packet(
                                                c2s::INTERACT,
                                                &encode_interact_entity(target_eid, 0, secondary),
                                            )
                                            .await;
                                        continue;
                                    }
                                    let held_right_item = inv_items[last_selected_slot.min(8)];
                                    if held_right_item == item_id::FISHING_ROD {
                                        let seq = next_seq;
                                        next_seq += 1;
                                        let _ = conn
                                            .send_packet(
                                                c2s::USE_ITEM,
                                                &encode_use_item_air(seq, yaw_deg, pitch_deg),
                                            )
                                            .await;
                                        continue;
                                    }
                                    let holding_potion_item = matches!(
                                        held_right_item,
                                        item_id::POTION
                                            | item_id::SPLASH_POTION
                                            | item_id::LINGERING_POTION
                                    );
                                    let hit_fluid_sources = held_right_item == item_id::BUCKET;
                                    if let Some(hit) = raycast_blocks_with_fluids(&world_map, eye_pos, look_dir, 6.0, hit_fluid_sources) {
                                        let aimed_state = world_map.get_block(
                                            hit.block_pos.0,
                                            hit.block_pos.1,
                                            hit.block_pos.2,
                                        );
                                        let aimed_station = ground_world::generated_blocks::block_by_state_id(aimed_state)
                                            .is_some_and(|b| {
                                                matches!(
                                                    b.name,
                                                    "minecraft:brewing_stand"
                                                        | "minecraft:crafting_table"
                                                        | "minecraft:furnace"
                                                        | "minecraft:blast_furnace"
                                                        | "minecraft:smoker"
                                                        | "minecraft:chest"
                                                        | "minecraft:trapped_chest"
                                                        | "minecraft:ender_chest"
                                                        | "minecraft:enchanting_table"
                                                        | "minecraft:anvil"
                                                        | "minecraft:chipped_anvil"
                                                        | "minecraft:damaged_anvil"
                                                        | "minecraft:grindstone"
                                                        | "minecraft:oak_door"
                                                        | "minecraft:red_bed"
                                                )
                                            });
                                        if holding_potion_item && !aimed_station {
                                            sfx.trigger_spatial(SfxEvent::BowShoot, [0.0; 3], [0.0; 3]);
                                            let seq = next_seq;
                                            next_seq += 1;
                                            let _ = conn.send_packet(
                                                c2s::USE_ITEM,
                                                &encode_use_item_air(seq, yaw_deg, pitch_deg),
                                            ).await;
                                        } else {
                                            sfx.trigger_spatial(
                                                SfxEvent::BlockPlace,
                                                [eye_pos[0] as f32, eye_pos[1] as f32, eye_pos[2] as f32],
                                                [hit.adjacent_pos.0 as f32, hit.adjacent_pos.1 as f32, hit.adjacent_pos.2 as f32],
                                            );
                                            let seq = next_seq;
                                            next_seq += 1;
                                            let _ = conn.send_packet(
                                                c2s::USE_ITEM_ON,
                                                &encode_use_item_on_cursor(
                                                    hit.block_pos,
                                                    hit.face_direction,
                                                    hit.hit_cursor,
                                                    seq,
                                                ),
                                            ).await;
                                        }
                                    } else {
                                        sfx.trigger_spatial(SfxEvent::BowShoot, [0.0; 3], [0.0; 3]);
                                        let seq = next_seq;
                                        next_seq += 1;
                                        let _ = conn.send_packet(
                                            c2s::USE_ITEM,
                                            &encode_use_item_air(seq, yaw_deg, pitch_deg),
                                        ).await;
                                    }
                                }
                                Ok(ClientWindowAction::SendChatOrCommand(msg)) => {
                                    let trimmed = msg.trim();
                                    if let Some(cmd) = trimmed.strip_prefix('/') {
                                        let _ = conn.send_packet(c2s::CHAT_COMMAND, &encode_chat_command(cmd)).await;
                                    } else if !trimmed.is_empty() {
                                        let _ = conn.send_packet(c2s::CHAT, &encode_chat_message(trimmed)).await;
                                    }
                                }
                                Ok(ClientWindowAction::RequestTabComplete(input)) => {
                                    let tx = next_tab_tx;
                                    next_tab_tx += 1;
                                    let _ = conn.send_packet(
                                        c2s::COMMAND_SUGGESTION,
                                        &encode_request_command_suggestions(tx, &input),
                                    ).await;
                                }
                                Ok(ClientWindowAction::ContainerClick {
                                    container_id,
                                    state_id,
                                    slot_num,
                                    button_num,
                                    mode,
                                    carried,
                                }) => {
                                    let _ = conn.send_packet(
                                        c2s::CONTAINER_CLICK,
                                        &encode_container_click(
                                            container_id,
                                            state_id,
                                            slot_num,
                                            button_num,
                                            mode,
                                            carried,
                                        ),
                                    ).await;
                                }
                                Ok(ClientWindowAction::ContainerButtonClick {
                                    container_id,
                                    button_id,
                                }) => {
                                    let _ = conn
                                        .send_packet(
                                            c2s::CONTAINER_BUTTON_CLICK,
                                            &encode_container_button_click(container_id, button_id),
                                        )
                                        .await;
                                }
                                Ok(ClientWindowAction::RenameItem { name }) => {
                                    let _ = conn
                                        .send_packet(c2s::RENAME_ITEM, &encode_rename_item(&name))
                                        .await;
                                }
                                Ok(ClientWindowAction::ContainerClose(cid)) => {
                                    let _ = conn.send_packet(
                                        c2s::CONTAINER_CLOSE,
                                        &encode_container_close(cid),
                                    ).await;
                                }
                                Ok(ClientWindowAction::PlaceRecipe {
                                    container_id,
                                    recipe_id,
                                    use_max,
                                }) => {
                                    let _ = conn
                                        .send_packet(
                                            c2s::PLACE_RECIPE,
                                            &encode_place_recipe(container_id, recipe_id, use_max),
                                        )
                                        .await;
                                }
                                Ok(ClientWindowAction::RecipeBookChangeSettings {
                                    book_type,
                                    is_open,
                                    is_filtering,
                                }) => {
                                    let _ = conn
                                        .send_packet(
                                            c2s::RECIPE_BOOK_CHANGE_SETTINGS,
                                            &encode_recipe_book_change_settings(
                                                book_type,
                                                is_open,
                                                is_filtering,
                                            ),
                                        )
                                        .await;
                                }
                                Ok(ClientWindowAction::OpenMountInventory) => {
                                    let _ = conn
                                        .send_packet(
                                            c2s::PLAYER_COMMAND,
                                            &encode_player_command(
                                                local_entity_id,
                                                player_command_action::OPEN_INVENTORY,
                                                0,
                                            ),
                                        )
                                        .await;
                                }
                                Ok(ClientWindowAction::Respawn) => {
                                    let _ = conn.send_packet(c2s::CLIENT_COMMAND, &encode_perform_respawn()).await;
                                }
                                Ok(ClientWindowAction::SaveOptions(opts)) => {
                                    save_options(&game_dir, &opts);
                                    apply_audio_options(&mut sfx, &opts);
                                }
                                Ok(ClientWindowAction::SaveServerList(servers)) => {
                                    save_servers(&game_dir, &servers);
                                }
                                Ok(ClientWindowAction::PingServerList(targets)) => {
                                    spawn_async_server_pings(scene_tx.clone(), targets);
                                }
                                Ok(ClientWindowAction::DisconnectToMenu) => {
                                    disconnected = true;
                                    break;
                                }
                                Ok(
                                    ClientWindowAction::ConnectMultiplayer { .. }
                                    | ClientWindowAction::LaunchSingleplayer { .. }
                                    | ClientWindowAction::CreateAndLaunchWorld { .. }
                                    | ClientWindowAction::DeleteSingleplayerWorld { .. },
                                ) => {}
                                Err(mpsc::TryRecvError::Empty) => break,
                                Err(mpsc::TryRecvError::Disconnected) => {
                                    disconnected = true;
                                    break;
                                }
                            }
                        }
                        if disconnected {
                            break;
                        }
                    }
                    ev_res = read_next_play_event(&mut conn) => {
                        let Ok(ev) = ev_res else {
                            break;
                        };
                        match ev {
                            PlayServerEvent::LevelChunkWithLight(raw) => {
                                let batch = vec![raw];
                                let models_clone = model_registry.clone();
                                if let Ok(Ok(cols)) = tokio::task::spawn_blocking(move || {
                                    decode_and_mesh_chunks_parallel_with_models(
                                        &batch,
                                        OVERWORLD_SECTIONS,
                                        &models_clone,
                                    )
                                }).await {
                                    for col in cols {
                                        let mut ws = Vec::new();
                                        for (sec_idx, mesh) in col.meshes.into_iter().enumerate() {
                                            if !mesh.is_empty() {
                                                let world_y = OVERWORLD_MIN_Y + (sec_idx as i32) * 16;
                                                ws.push(WorldSectionMesh {
                                                    origin: Vec3::new(
                                                        (col.pos.x * 16) as f32,
                                                        world_y as f32,
                                                        (col.pos.z * 16) as f32,
                                                    ),
                                                    mesh,
                                                });
                                            }
                                        }
                                        chunk_meshes.insert(col.pos, ws);
                                        world_map.insert_chunk(col.pos, col.sections);
                                    }
                                    if scene_tx.send(RenderSceneUpdate::ReplaceSections {
                                        sections: flatten_chunk_meshes(&chunk_meshes),
                                        chunk_count: world_map.chunk_count(),
                                    }).is_err() {
                                        break;
                                    }
                                }
                            }
                            PlayServerEvent::BlockUpdate { pos, state_id } => {
                                if let Some((cpos, _)) = world_map.set_block(pos.0, pos.1, pos.2, state_id)
                                    && let Some((_, sections)) = world_map.chunks_iter().find(|&(p, _)| *p == cpos)
                                {
                                    let meshes =
                                        mesh_chunk_column_with_models(sections, &model_registry);
                                    let mut ws = Vec::new();
                                    for (sec_idx, mesh) in meshes.into_iter().enumerate() {
                                        if !mesh.is_empty() {
                                            let world_y = OVERWORLD_MIN_Y + (sec_idx as i32) * 16;
                                            ws.push(WorldSectionMesh {
                                                origin: Vec3::new(
                                                    (cpos.x * 16) as f32,
                                                    world_y as f32,
                                                    (cpos.z * 16) as f32,
                                                ),
                                                mesh,
                                            });
                                        }
                                    }
                                    chunk_meshes.insert(cpos, ws);
                                    let _ = scene_tx.send(RenderSceneUpdate::ReplaceSections {
                                        sections: flatten_chunk_meshes(&chunk_meshes),
                                        chunk_count: world_map.chunk_count(),
                                    });
                                }
                            }
                            PlayServerEvent::PlayerInfoUpdate(entries) => {
                                for info in entries {
                                    if !info.properties.is_empty() {
                                        player_profiles.insert(info.uuid, info.properties.clone());
                                        for (&eid, &uid) in &player_uuids_by_eid {
                                            if uid == info.uuid {
                                                spawn_player_skin_load(
                                                    scene_tx.clone(),
                                                    http.clone(),
                                                    eid,
                                                    uid,
                                                    info.properties.clone(),
                                                );
                                            }
                                        }
                                        if info.uuid == local_uuid {
                                            spawn_player_skin_load(
                                                scene_tx.clone(),
                                                http.clone(),
                                                local_entity_id,
                                                local_uuid,
                                                info.properties,
                                            );
                                        }
                                    }
                                }
                            }
                            PlayServerEvent::AddEntity(ent) => {
                                entities.insert(
                                    ent.entity_id,
                                    RemoteEntityVisual {
                                        entity_id: ent.entity_id,
                                        entity_type: ent.entity_type.max(0) as u32,
                                        feet_pos: Vec3::new(ent.position[0] as f32, ent.position[1] as f32, ent.position[2] as f32),
                                        yaw_deg: ent.yaw_deg,
                                        sneaking: false,
                                        ..Default::default()
                                    },
                                );
                                if ent.entity_type == ground_protocol::config_play::ENTITY_TYPE_PLAYER
                                {
                                    player_uuids_by_eid.insert(ent.entity_id, ent.uuid);
                                    let props = player_profiles
                                        .get(&ent.uuid)
                                        .cloned()
                                        .unwrap_or_default();
                                    spawn_player_skin_load(
                                        scene_tx.clone(),
                                        http.clone(),
                                        ent.entity_id,
                                        ent.uuid,
                                        props,
                                    );
                                }
                                refresh_entity_ropes(
                                    &mut entities,
                                    &leash_holders,
                                    local_entity_id,
                                    body.feet_pos,
                                );
                                let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                            }
                            PlayServerEvent::EntityPoseFlags {
                                entity_id,
                                on_fire,
                                sneaking,
                                invisible,
                                glowing,
                                air_supply,
                                is_baby,
                                sheared,
                                xp_value,
                                cloud_radius,
                                cloud_color,
                                arrow_effect_color,
                                item_potion,
                                paddle_left,
                                paddle_right,
                                fishing_biting,
                                horse_tamed,
                                horse_variant,
                                horse_has_chest,
                                ..
                            } => {
                                if entity_id == local_entity_id {
                                    let _ = scene_tx.send(RenderSceneUpdate::LocalFluidVitals {
                                        on_fire,
                                        air_supply: air_supply.unwrap_or(300),
                                    });
                                } else if let Some(e) = entities.get_mut(&entity_id) {
                                    e.sneaking = sneaking;
                                    e.invisible = invisible;
                                    e.glowing = glowing;
                                    if let Some(b) = is_baby {
                                        e.is_baby = b;
                                    }
                                    if ground_data::is_equine_entity_type(e.entity_type) {
                                        if let Some(t) = horse_tamed {
                                            e.horse_tamed = t;
                                        }
                                        if let Some(v) = horse_variant {
                                            e.horse_variant = v;
                                        }
                                        if let Some(hc) = horse_has_chest {
                                            e.has_chest = hc;
                                        }
                                    } else if let Some(sh) = sheared {
                                        e.sheared = sh;
                                    }
                                    if ground_data::is_boat_entity_type(e.entity_type) {
                                        if let Some(pl) = paddle_left {
                                            e.paddle_left = pl;
                                        }
                                        if let Some(pr) = paddle_right {
                                            e.paddle_right = pr;
                                        }
                                    }
                                    if e.entity_type
                                        == ground_data::generated_entities::id::FISHING_BOBBER
                                        && let Some(biting) = fishing_biting
                                    {
                                        e.fishing_biting = biting;
                                    }
                                    if let Some(xv) = xp_value {
                                        e.xp_value = xv;
                                    }
                                    if let Some(r) = cloud_radius {
                                        e.cloud_radius = r;
                                    }
                                    if let Some(c) = cloud_color {
                                        e.effect_color = Some(argb_u32_to_rgba(c));
                                    } else if let Some(ac) = arrow_effect_color {
                                        e.effect_color = Some(argb_u32_to_rgba(ac as u32));
                                    } else if let Some(pid) = item_potion {
                                        e.effect_color = Some(ground_data::potion_color_and_name(pid).0);
                                    }
                                    let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                                }
                            }
                            PlayServerEvent::EntityEvent { entity_id, status: 18 } => {
                                if let Some(e) = entities.get(&entity_id) {
                                    let _ = scene_tx.send(RenderSceneUpdate::LoveHeartParticles(e.feet_pos));
                                }
                            }
                            PlayServerEvent::BlockDestruction { breaker_id, pos, progress } => {
                                let _ = scene_tx.send(RenderSceneUpdate::RemoteCrackOverlay {
                                    breaker_id,
                                    crack: (progress <= 9).then_some(([pos.0, pos.1, pos.2], progress)),
                                });
                            }
                            PlayServerEvent::TeleportEntity(tp) => {
                                if let Some(e) = entities.get_mut(&tp.entity_id) {
                                    e.feet_pos = Vec3::new(tp.position[0] as f32, tp.position[1] as f32, tp.position[2] as f32);
                                    e.yaw_deg = tp.yaw_deg;
                                    if riding_entity_id == Some(tp.entity_id) {
                                        body.feet_pos = [tp.position[0], tp.position[1] + 0.35, tp.position[2]];
                                        let _ = scene_tx.send(RenderSceneUpdate::TeleportCamera {
                                            position: Vec3::new(
                                                body.feet_pos[0] as f32,
                                                body.feet_pos[1] as f32 + 1.45,
                                                body.feet_pos[2] as f32,
                                            ),
                                            yaw_rad: tp.yaw_deg.to_radians(),
                                            pitch_rad: 0.0,
                                        });
                                    }
                                    refresh_entity_ropes(
                                        &mut entities,
                                        &leash_holders,
                                        local_entity_id,
                                        body.feet_pos,
                                    );
                                    let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                                }
                            }
                            PlayServerEvent::RemoveEntities(ids) => {
                                let mut changed = false;
                                for id in ids {
                                    changed |= entities.remove(&id).is_some();
                                    leash_holders.remove(&id);
                                    if riding_entity_id == Some(id) {
                                        riding_entity_id = None;
                                        let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                            jump_charge: None,
                                            hint: None,
                                        });
                                    }
                                }
                                if changed {
                                    refresh_entity_ropes(
                                        &mut entities,
                                        &leash_holders,
                                        local_entity_id,
                                        body.feet_pos,
                                    );
                                    let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                                }
                            }
                            PlayServerEvent::SetHealth { health, food, .. } => {
                                let _ = scene_tx.send(RenderSceneUpdate::Vitals { health, food });
                            }
                            PlayServerEvent::SetTime { day_time, .. } => {
                                let _ = scene_tx.send(RenderSceneUpdate::DayTime(day_time));
                            }
                            PlayServerEvent::SetPlayerInventory { slot, item } => {
                                if slot < inv_items.len() {
                                    inv_items[slot] = if item.count > 0 { item.item_id } else { 0 };
                                }
                                let _ = scene_tx.send(RenderSceneUpdate::InventorySlot {
                                    slot,
                                    item: to_scene_item(item),
                                });
                            }
                            PlayServerEvent::OpenScreen { container_id, menu_type, title } => {
                                let _ = scene_tx.send(RenderSceneUpdate::OpenScreen {
                                    container_id,
                                    menu_type,
                                    title,
                                });
                            }
                            PlayServerEvent::MountScreenOpen { container_id, columns, entity_id } => {
                                let _ = scene_tx.send(RenderSceneUpdate::OpenMountScreen {
                                    container_id,
                                    columns,
                                    entity_id,
                                });
                            }
                            PlayServerEvent::MoveVehicle { pos, yaw_deg, .. } => {
                                if let Some(vid) = riding_entity_id
                                    && let Some(r_ent) = entities.get_mut(&vid)
                                {
                                    r_ent.feet_pos = Vec3::new(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                                    r_ent.yaw_deg = yaw_deg;
                                    body.feet_pos = [pos[0], pos[1] + 0.35, pos[2]];
                                    let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                                }
                            }
                            PlayServerEvent::SetEntityLink { entity_id, holder_entity_id } => {
                                if holder_entity_id > 0 {
                                    leash_holders.insert(entity_id, holder_entity_id);
                                } else {
                                    leash_holders.remove(&entity_id);
                                }
                                refresh_entity_ropes(
                                    &mut entities,
                                    &leash_holders,
                                    local_entity_id,
                                    body.feet_pos,
                                );
                                let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                            }
                            PlayServerEvent::SetEquipment { entity_id, slots } => {
                                if let Some(vis) = entities.get_mut(&entity_id) {
                                    apply_entity_equipment_to_visual(vis, &slots);
                                    let _ = scene_tx.send(RenderSceneUpdate::Entities(entities.values().copied().collect()));
                                }
                            }
                            PlayServerEvent::SetPassengers { vehicle_id, passengers } => {
                                if passengers.contains(&local_entity_id) {
                                    riding_entity_id = Some(vehicle_id);
                                    if let Some(v) = entities.get(&vehicle_id) {
                                        let is_equine = ground_data::is_equine_entity_type(v.entity_type);
                                        let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                            jump_charge: is_equine.then_some(0.0),
                                            hint: Some(if is_equine {
                                                "Mount — E chest, Space jump, Shift dismount".into()
                                            } else if ground_data::is_boat_entity_type(v.entity_type) {
                                                "Boat — WASD steer, Shift dismount".into()
                                            } else {
                                                "Minecart — Shift dismount".into()
                                            }),
                                        });
                                    }
                                } else if riding_entity_id == Some(vehicle_id) {
                                    riding_entity_id = None;
                                    let _ = scene_tx.send(RenderSceneUpdate::MountHud {
                                        jump_charge: None,
                                        hint: None,
                                    });
                                }
                            }
                            PlayServerEvent::ContainerSetContent { container_id, state_id, items, carried } => {
                                let _ = scene_tx.send(RenderSceneUpdate::ContainerContent {
                                    container_id,
                                    state_id,
                                    items: items.into_iter().map(to_scene_item).collect(),
                                    carried: to_scene_item(carried),
                                });
                            }
                            PlayServerEvent::ContainerSetSlot { container_id, state_id, slot, item } => {
                                let _ = scene_tx.send(RenderSceneUpdate::ContainerSlot {
                                    container_id,
                                    state_id,
                                    slot,
                                    item: to_scene_item(item),
                                });
                            }
                            PlayServerEvent::ContainerSetData { container_id, id, value } => {
                                let _ = scene_tx.send(RenderSceneUpdate::ContainerData {
                                    container_id,
                                    id,
                                    value,
                                });
                            }
                            PlayServerEvent::ContainerClose(cid) => {
                                let _ = scene_tx.send(RenderSceneUpdate::ContainerClosed(cid));
                            }
                            PlayServerEvent::RecipeBookSettings(s) => {
                                let _ = scene_tx.send(RenderSceneUpdate::RecipeBookSettings {
                                    crafting_open: s.crafting_open,
                                    crafting_filtering: s.crafting_filtering,
                                    furnace_open: s.furnace_open,
                                    furnace_filtering: s.furnace_filtering,
                                });
                            }
                            PlayServerEvent::RecipeBookAdd { entries, replace } => {
                                let mapped = entries
                                    .into_iter()
                                    .filter_map(|e| match e.display {
                                        WireRecipeDisplay::CraftingShapeless {
                                            ingredients,
                                            result,
                                        } => Some(ground_render::SceneRecipeBookEntry {
                                            id: e.id,
                                            category_id: e.category_id,
                                            result_item_id: result.item_ids().first().copied().unwrap_or(0),
                                            ingredients: ingredients.into_iter().map(|s| s.item_ids()).collect(),
                                            is_furnace: false,
                                            width: 2,
                                            height: 2,
                                        }),
                                        WireRecipeDisplay::CraftingShaped {
                                            width,
                                            height,
                                            ingredients,
                                            result,
                                        } => Some(ground_render::SceneRecipeBookEntry {
                                            id: e.id,
                                            category_id: e.category_id,
                                            result_item_id: result.item_ids().first().copied().unwrap_or(0),
                                            ingredients: ingredients.into_iter().map(|s| s.item_ids()).collect(),
                                            is_furnace: false,
                                            width,
                                            height,
                                        }),
                                        WireRecipeDisplay::Furnace {
                                            ingredient, result, ..
                                        } => Some(ground_render::SceneRecipeBookEntry {
                                            id: e.id,
                                            category_id: e.category_id,
                                            result_item_id: result.item_ids().first().copied().unwrap_or(0),
                                            ingredients: vec![ingredient.item_ids()],
                                            is_furnace: true,
                                            width: 1,
                                            height: 1,
                                        }),
                                        WireRecipeDisplay::Other => None,
                                    })
                                    .collect();
                                let _ = scene_tx.send(RenderSceneUpdate::RecipeBookAdd {
                                    entries: mapped,
                                    replace,
                                });
                            }
                            PlayServerEvent::RecipeBookRemove(ids) => {
                                let _ = scene_tx.send(RenderSceneUpdate::RecipeBookRemove(ids));
                            }
                            PlayServerEvent::PlaceGhostRecipe {
                                container_id,
                                display,
                            } => {
                                let mut ghost_slots = Vec::new();
                                match display {
                                    WireRecipeDisplay::CraftingShapeless { ingredients, .. } => {
                                        for (i, ing) in ingredients.into_iter().enumerate() {
                                            if let Some(id) = ing.item_ids().first().copied() {
                                                ghost_slots.push((i + 1, id));
                                            }
                                        }
                                    }
                                    WireRecipeDisplay::CraftingShaped {
                                        width,
                                        ingredients,
                                        ..
                                    } => {
                                        for (i, ing) in ingredients.into_iter().enumerate() {
                                            if let Some(id) = ing.item_ids().first().copied() {
                                                let col = i % (width.max(1) as usize);
                                                let row = i / (width.max(1) as usize);
                                                ghost_slots.push((1 + row * 3 + col, id));
                                            }
                                        }
                                    }
                                    WireRecipeDisplay::Furnace { ingredient, .. } => {
                                        if let Some(id) = ingredient.item_ids().first().copied() {
                                            ghost_slots.push((0, id));
                                        }
                                    }
                                    WireRecipeDisplay::Other => {}
                                }
                                let _ = scene_tx.send(RenderSceneUpdate::PlaceGhostRecipe {
                                    container_id,
                                    ghost_slots,
                                });
                            }
                            PlayServerEvent::TakeItemEntity { .. } => {
                                sfx.trigger_spatial(SfxEvent::ItemPickup, [0.0; 3], [0.0; 3]);
                            }
                            PlayServerEvent::LevelEvent { event_type: 2001, pos, data } => {
                                sfx.trigger_spatial(
                                    SfxEvent::BlockBreak,
                                    [body.feet_pos[0] as f32, body.feet_pos[1] as f32, body.feet_pos[2] as f32],
                                    [pos.0 as f32, pos.1 as f32, pos.2 as f32],
                                );
                                let _ = scene_tx.send(RenderSceneUpdate::BlockBreakParticles {
                                    pos: [pos.0, pos.1, pos.2],
                                    state_id: data.max(0) as u32,
                                });
                            }
                            PlayServerEvent::LevelEvent { event_type: 1505, pos, .. } => {
                                let _ = scene_tx.send(RenderSceneUpdate::BoneMealParticles([pos.0, pos.1, pos.2]));
                            }
                            PlayServerEvent::LevelEvent { event_type: 2002, pos, data } => {
                                let _ = scene_tx.send(RenderSceneUpdate::PotionSplashParticles {
                                    pos: Vec3::new(pos.0 as f32 + 0.5, pos.1 as f32 + 0.3, pos.2 as f32 + 0.5),
                                    rgba: argb_u32_to_rgba(data as u32),
                                });
                            }
                            PlayServerEvent::WeatherRain(raining) => {
                                let _ = scene_tx.send(RenderSceneUpdate::WeatherRain(raining));
                            }
                            PlayServerEvent::SetExperience { progress, level, total_xp } => {
                                if level > last_xp_level {
                                    sfx.trigger_spatial(SfxEvent::LevelUp, [0.0; 3], [0.0; 3]);
                                }
                                last_xp_level = level;
                                let _ = scene_tx.send(RenderSceneUpdate::Experience {
                                    progress,
                                    level,
                                    total_xp,
                                });
                            }
                            PlayServerEvent::UpdateMobEffect {
                                entity_id,
                                effect_id,
                                amplifier,
                                duration_ticks,
                            } if entity_id == local_entity_id => {
                                net_effects.apply_or_refresh(effect_id, amplifier, duration_ticks);
                                let _ = scene_tx.send(RenderSceneUpdate::MobEffectUpdate {
                                    effect_id,
                                    amplifier,
                                    duration_ticks,
                                });
                            }
                            PlayServerEvent::RemoveMobEffect {
                                entity_id,
                                effect_id,
                            } if entity_id == local_entity_id => {
                                net_effects.remove(effect_id);
                                let _ = scene_tx.send(RenderSceneUpdate::MobEffectRemove(effect_id));
                            }
                            PlayServerEvent::CommandSuggestions { matches, .. } => {
                                let first = matches.into_iter().next().unwrap_or_default();
                                let _ = scene_tx.send(RenderSceneUpdate::TabHint(first));
                            }
                            PlayServerEvent::Sound {
                                sound,
                                source,
                                pos,
                                volume,
                                pitch,
                                seed,
                            } => {
                                let listener = [
                                    body.feet_pos[0] as f32,
                                    body.feet_pos[1] as f32,
                                    body.feet_pos[2] as f32,
                                ];
                                let src = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
                                dispatch_wire_sound(
                                    &mut sfx,
                                    local_assets.as_ref(),
                                    WireSoundDispatch {
                                        sound,
                                        source,
                                        listener,
                                        listener_yaw_deg: last_yaw_deg,
                                        src_pos: src,
                                        volume,
                                        pitch,
                                        seed,
                                    },
                                );
                            }
                            PlayServerEvent::SoundEntity {
                                sound,
                                source,
                                entity_id,
                                volume,
                                pitch,
                                seed,
                            } => {
                                let listener = [
                                    body.feet_pos[0] as f32,
                                    body.feet_pos[1] as f32,
                                    body.feet_pos[2] as f32,
                                ];
                                let src = if entity_id == local_entity_id {
                                    listener
                                } else {
                                    entities
                                        .get(&entity_id)
                                        .map(|e| [e.feet_pos.x, e.feet_pos.y, e.feet_pos.z])
                                        .unwrap_or(listener)
                                };
                                dispatch_wire_sound(
                                    &mut sfx,
                                    local_assets.as_ref(),
                                    WireSoundDispatch {
                                        sound,
                                        source,
                                        listener,
                                        listener_yaw_deg: last_yaw_deg,
                                        src_pos: src,
                                        volume,
                                        pitch,
                                        seed,
                                    },
                                );
                            }
                            PlayServerEvent::SystemChat { text, .. } => {
                                let _ = scene_tx.send(RenderSceneUpdate::ChatLine(text));
                            }
                            PlayServerEvent::Teleport(tp) => {
                                body.feet_pos = tp.position;
                                body.velocity = [0.0, 0.0, 0.0];
                                let _ = scene_tx.send(RenderSceneUpdate::TeleportCamera {
                                    position: Vec3::new(tp.position[0] as f32, tp.position[1] as f32 + 1.62, tp.position[2] as f32),
                                    yaw_rad: tp.yaw_deg.to_radians(),
                                    pitch_rad: tp.pitch_deg.to_radians(),
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        });
    });

    LiveRenderBridge {
        scene_rx,
        action_tx,
    }
}

async fn run_gameplay_smoke_session(
    conn: &mut ClientConnection,
    world: &mut ClientWorldMap,
    spawn_pos: [f64; 3],
    game_mode: u8,
) -> Result<()> {
    use generated_packets::play::serverbound as c2s;

    let mut body = PlayerBody::new(spawn_pos);
    for _ in 0..30 {
        body.step(world, [0.0, 0.0], false, 0.05);
    }
    if !body.on_ground {
        bail!(
            "expected player physics to land on ground, feet={:?}",
            body.feet_pos
        );
    }
    conn.send_packet(
        c2s::MOVE_PLAYER_POS_ROT,
        &encode_move_player_pos_rot(body.feet_pos, 0.0, 90.0, body.on_ground),
    )
    .await?;

    let hit = raycast_blocks(world, body.eye_pos(), [0.0, -1.0, 0.0], 5.0)
        .context("DDA raycast downward missed floor")?;

    let target_break = (6, -59, 6);
    conn.send_packet(
        c2s::PLAYER_ACTION,
        &encode_start_destroy_block(target_break, 1, 1),
    )
    .await?;
    if game_mode == 0 {
        let st = world.get_block(target_break.0, target_break.1, target_break.2);
        let inc = ground_world::mining::mining_progress_per_tick(
            st,
            MiningTool::None,
            MiningTier::None,
            1.0,
            true,
            false,
        )
        .unwrap_or(0.05);
        let wait_ms = ((1.0 / inc).ceil() as u64) * 50 + 50;
        tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
    }
    conn.send_packet(
        c2s::PLAYER_ACTION,
        &encode_stop_destroy_block(target_break, 1, 2),
    )
    .await?;

    let mut saw_break = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate { pos, state_id } = read_next_play_event(conn).await?
            && pos == target_break
        {
            world.set_block(pos.0, pos.1, pos.2, state_id);
            assert_eq!(state_id, ground_world::generated_blocks::default_state::AIR);
            saw_break = true;
            break;
        }
    }
    if !saw_break {
        bail!("did not receive live BLOCK_UPDATE for broken block");
    }

    conn.send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(7))
        .await?;
    let place_base = (7, -59, 7);
    conn.send_packet(c2s::USE_ITEM_ON, &encode_use_item_on(place_base, 1, 2))
        .await?;

    let mut placed_state = None;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate { pos, state_id } = read_next_play_event(conn).await?
            && pos == (7, -58, 7)
        {
            world.set_block(pos.0, pos.1, pos.2, state_id);
            placed_state = Some(state_id);
            break;
        }
    }
    if placed_state != Some(ground_world::generated_blocks::default_state::GLASS) {
        bail!("expected placed GLASS state, got {placed_state:?}");
    }

    conn.send_packet(c2s::CHAT_COMMAND, &encode_chat_command("save"))
        .await?;
    let mut save_msg = String::new();
    for _ in 0..1024 {
        if let PlayServerEvent::SystemChat { text, .. } = read_next_play_event(conn).await?
            && text.contains("Anvil .mca")
        {
            save_msg = text;
            break;
        }
    }
    if save_msg.is_empty() {
        bail!("did not receive /save Anvil confirmation message");
    }

    println!(
        "Gameplay Smoke OK | LandedFeetY: {:.2} | RaycastHit: {:?} | Broke: {:?} | PlacedGlassAt: (7, -58, 7) | ServerSave: {}",
        body.feet_pos[1], hit.block_pos, target_break, save_msg
    );
    Ok(())
}

#[cfg(feature = "dev-offline")]
async fn run_multiplayer_smoke(host: &str, port: u16) -> Result<()> {
    use generated_packets::play::serverbound as c2s;
    use ground_protocol::config_play::ENTITY_TYPE_PLAYER;
    use ground_render::build_scene_entities_particles_and_outline_mesh;
    use ground_ui::{HudModel, build_full_ui_vertices};

    let (mut conn_a, fin_a) =
        ground_protocol::client::login_dev_offline(host, port, "SolaraAlpha").await?;
    complete_configuration(&mut conn_a, 4).await?;
    let boot_a = bootstrap_play_session(&mut conn_a).await?;

    // Verify all 8 starter Overworld mob species (Pig, Cow, Sheep, Chicken, Zombie, Skeleton, Spider, Creeper) arrived on join!
    let starter_mobs = boot_a
        .initial_entities
        .iter()
        .filter(|e| e.entity_type != ENTITY_TYPE_PLAYER)
        .count();
    if starter_mobs < 8 {
        bail!("expected >= 8 starter Overworld mobs on join, got {starter_mobs}");
    }

    let initial_raw = boot_a.raw_chunk_packets.clone();
    let decoded_initial = tokio::task::spawn_blocking(move || {
        decode_and_mesh_chunks_parallel_with_models(
            &initial_raw,
            OVERWORLD_SECTIONS,
            ground_world::block_models::default_block_model_registry(),
        )
    })
    .await
    .context("join multi-core initial chunk decode/mesh")??;

    let mut initial_sections = Vec::new();
    let mut initial_quads = 0usize;
    for col in &decoded_initial {
        for (sec_idx, m) in col.meshes.iter().enumerate() {
            if !m.is_empty() {
                initial_quads += m.quad_count();
                initial_sections.push(WorldSectionMesh {
                    origin: Vec3::new(
                        (col.pos.x * 16) as f32,
                        (OVERWORLD_MIN_Y + (sec_idx as i32) * 16) as f32,
                        (col.pos.z * 16) as f32,
                    ),
                    mesh: m.clone(),
                });
            }
        }
    }
    let mega = pack_mega_mesh_batch(&initial_sections);

    let (mut conn_b, _fin_b) =
        ground_protocol::client::login_dev_offline(host, port, "SolaraBravo").await?;
    complete_configuration(&mut conn_b, 4).await?;
    let boot_b = bootstrap_play_session(&mut conn_b).await?;

    let b_saw_a_tab = boot_b
        .initial_players
        .iter()
        .any(|p| p.uuid == fin_a.uuid && p.username.as_deref() == Some("SolaraAlpha"));
    let b_saw_a_entity = boot_b
        .initial_entities
        .iter()
        .any(|e| e.entity_id == boot_a.join_info.entity_id && e.entity_type == ENTITY_TYPE_PLAYER);
    if !b_saw_a_tab || !b_saw_a_entity {
        bail!("Client B did not receive Client A's tab/entity on join");
    }

    let mut a_saw_b_entity = None;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_id == boot_b.join_info.entity_id
        {
            a_saw_b_entity = Some(ent);
            break;
        }
    }
    if a_saw_b_entity.is_none() {
        bail!("Client A did not receive live spawn for Client B");
    }

    // Verify Tab command auto-completion (/sp -> spawnmob)
    conn_a
        .send_packet(
            c2s::COMMAND_SUGGESTION,
            &encode_request_command_suggestions(42, "/sp"),
        )
        .await?;
    let mut saw_spawnmob_tab = false;
    for _ in 0..1024 {
        if let PlayServerEvent::CommandSuggestions { tx_id, matches, .. } =
            read_next_play_event(&mut conn_a).await?
            && tx_id == 42
            && matches.iter().any(|m| m == "spawnmob")
        {
            saw_spawnmob_tab = true;
            break;
        }
    }
    if !saw_spawnmob_tab {
        bail!("did not receive Tab auto-completion for /sp -> spawnmob");
    }

    // Switch Client B to Survival mode, then Client A melee-attacks Client B (c2s::ATTACK)!
    conn_b
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("gamemode survival"))
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SystemChat { text, .. } = read_next_play_event(&mut conn_b).await?
            && text.contains("Survival")
        {
            break;
        }
    }

    conn_a
        .send_packet(
            c2s::ATTACK,
            &encode_attack_entity(boot_b.join_info.entity_id),
        )
        .await?;

    let mut b_health_after_hit = None;
    for _ in 0..1024 {
        if let PlayServerEvent::SetHealth { health, .. } = read_next_play_event(&mut conn_b).await?
            && health <= 16.0
        {
            b_health_after_hit = Some(health);
            break;
        }
    }
    if !matches!(b_health_after_hit, Some(h) if h <= 16.0) {
        bail!("expected Client B PvP health <= 16.0 after melee hit, got {b_health_after_hit:?}");
    }

    // Verify /kill + PERFORM_RESPAWN restores Client B to 20.0 HP!
    conn_b
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("kill"))
        .await?;
    conn_b
        .send_packet(c2s::CLIENT_COMMAND, &encode_perform_respawn())
        .await?;
    let mut respawned_full_hp = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetHealth { health, .. } = read_next_play_event(&mut conn_b).await?
            && (health - 20.0).abs() < 1e-4
        {
            respawned_full_hp = true;
            break;
        }
    }
    if !respawned_full_hp {
        bail!("expected Client B respawn to restore 20.0 HP");
    }

    // Phase 7 Playable Survival Checks:
    // 1. Lua plugin custom command (/rules)
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("rules"))
        .await?;
    let mut saw_lua_rules = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SystemChat { text, .. } = read_next_play_event(&mut conn_a).await?
            && text.contains("Solara-Sky Rules")
        {
            saw_lua_rules = true;
            break;
        }
    }
    if !saw_lua_rules {
        bail!("did not receive response from auto-loaded Lua plugin /rules command");
    }

    // 2. Survival Crafting (/craft crafting_table) + live SET_PLAYER_INVENTORY sync
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("craft crafting_table"),
        )
        .await?;
    let mut saw_crafted_inv_slot = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { item, .. } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == ground_data::generated_items::id::CRAFTING_TABLE
            && item.count >= 1
        {
            saw_crafted_inv_slot = true;
            break;
        }
    }
    if !saw_crafted_inv_slot {
        bail!("did not receive SET_PLAYER_INVENTORY for crafted crafting_table");
    }

    // 3. Overworld Day/Night MC 26.3 WorldClock sync (/time sunset -> 12500 ticks)
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("time sunset"))
        .await?;
    let mut saw_sunset_clock = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetTime { day_time, .. } = read_next_play_event(&mut conn_a).await?
            && (12_500..12_600).contains(&day_time)
        {
            saw_sunset_clock = true;
            break;
        }
    }
    if !saw_sunset_clock {
        bail!("did not receive MC 26.3 SET_TIME WorldClock update for /time sunset");
    }

    // 4. Phase 7 + Phase 11 Survival Mining:
    //    - Reject impossibly fast 0ms break on diamond_ore
    //    - Hold mining with Iron Pickaxe -> verify live BLOCK_DESTRUCTION (0..=9) crack stages on Client A
    //    - Verify diamond harvest + tool durability loss (minecraft:damage = 3 -> damage == 1)
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 8 -58 7 diamond_ore"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (8, -58, 7),
            state_id,
        } = read_next_play_event(&mut conn_b).await?
            && state_id != ground_world::generated_blocks::default_state::AIR
        {
            break;
        }
    }

    // Impossibly fast 0ms Survival break on diamond_ore must be rejected & restored by server!
    conn_b
        .send_packet(
            c2s::PLAYER_ACTION,
            &encode_start_destroy_block((8, -58, 7), 1, 48),
        )
        .await?;
    conn_b
        .send_packet(
            c2s::PLAYER_ACTION,
            &encode_stop_destroy_block((8, -58, 7), 1, 49),
        )
        .await?;
    let mut saw_fast_break_reject = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (8, -58, 7),
            state_id,
        } = read_next_play_event(&mut conn_b).await?
            && state_id != ground_world::generated_blocks::default_state::AIR
        {
            saw_fast_break_reject = true;
            break;
        }
    }
    if !saw_fast_break_reject {
        bail!("expected server to reject impossibly fast 0ms Survival break on diamond_ore");
    }

    // Equip Client B with iron_pickaxe in hotbar slot 0 and mine diamond_ore at real speed (15 ticks = 750ms)!
    conn_b
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_b
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_b
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give iron_pickaxe 1"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_b).await?
            && item.item_id == ground_data::generated_items::id::IRON_PICKAXE
            && item.count == 1
            && item.damage == 0
        {
            break;
        }
    }

    conn_b
        .send_packet(
            c2s::PLAYER_ACTION,
            &encode_start_destroy_block((8, -58, 7), 1, 50),
        )
        .await?;
    tokio::time::sleep(std::time::Duration::from_millis(820)).await;
    conn_b
        .send_packet(
            c2s::PLAYER_ACTION,
            &encode_stop_destroy_block((8, -58, 7), 1, 51),
        )
        .await?;

    let mut saw_remote_crack_stage = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockDestruction {
            breaker_id,
            pos: (8, -58, 7),
            progress,
        } = read_next_play_event(&mut conn_a).await?
            && breaker_id == boot_b.join_info.entity_id
            && progress <= 9
        {
            saw_remote_crack_stage = true;
            break;
        }
    }
    if !saw_remote_crack_stage {
        bail!(
            "expected Client A to receive s2c::BLOCK_DESTRUCTION crack stage (0..=9) from Client B"
        );
    }

    let mut saw_break_particles = false;
    let mut saw_item_pickup = false;
    let mut saw_pickaxe_wear = false;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_b).await? {
            PlayServerEvent::LevelEvent {
                event_type: 2001, ..
            } => {
                saw_break_particles = true;
            }
            PlayServerEvent::TakeItemEntity { amount, .. } if amount >= 1 => {
                saw_item_pickup = true;
            }
            PlayServerEvent::SetPlayerInventory { slot: 0, item }
                if item.item_id == ground_data::generated_items::id::IRON_PICKAXE
                    && item.count == 1
                    && item.damage >= 1 =>
            {
                saw_pickaxe_wear = true;
            }
            _ => {}
        }
        if saw_break_particles && saw_item_pickup && saw_pickaxe_wear {
            break;
        }
    }
    if !saw_break_particles {
        bail!("expected LEVEL_EVENT(2001) block-break particle broadcast");
    }
    if !saw_item_pickup {
        bail!("expected Client B to harvest and auto-pickup diamond from diamond_ore");
    }
    if !saw_pickaxe_wear {
        bail!("expected iron_pickaxe durability damage >= 1 via minecraft:damage component");
    }

    // Phase 11 Sneak Sync: Client B sends c2s::PLAYER_INPUT (SHIFT = 0x20) -> Client A receives Crouch Pose!
    conn_b
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags {
                raw: PlayerInputFlags::SHIFT,
            }),
        )
        .await?;
    let mut saw_crouch_pose = false;
    for _ in 0..1024 {
        if let PlayServerEvent::EntityPoseFlags {
            entity_id,
            sneaking: true,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && entity_id == boot_b.join_info.entity_id
        {
            saw_crouch_pose = true;
            break;
        }
    }
    if !saw_crouch_pose {
        bail!("expected Client A to receive SET_ENTITY_DATA crouch pose for sneaking Client B");
    }
    conn_b
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags { raw: 0 }),
        )
        .await?;

    // 5. Phase 8 Weather Rain broadcast (/weather rain -> GAME_EVENT WeatherRain(true))
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("weather rain"))
        .await?;
    let mut saw_weather_rain = false;
    for _ in 0..1024 {
        if let PlayServerEvent::WeatherRain(true) = read_next_play_event(&mut conn_a).await? {
            saw_weather_rain = true;
            break;
        }
    }
    if !saw_weather_rain {
        bail!("expected GAME_EVENT WeatherRain(true) from /weather rain");
    }

    // 6. Phase 9 Experience (/xp 25 -> SetExperience), Armor Equipping, 3D Bow/Arrow & Oak Door Toggle!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("xp 25"))
        .await?;
    let mut saw_xp_level = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetExperience {
            level, total_xp, ..
        } = read_next_play_event(&mut conn_a).await?
            && level >= 2
            && total_xp >= 25
        {
            saw_xp_level = true;
            break;
        }
    }
    if !saw_xp_level {
        bail!("expected SET_EXPERIENCE update with level >= 2 for /xp 25");
    }

    // Clear hotbar & equip iron_chestplate via right-click (USE_ITEM -> slot 38)!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give iron_chestplate 1"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(70, 0.0, 0.0))
        .await?;
    let mut saw_armor_slot = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 38, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == ground_data::generated_items::id::IRON_CHESTPLATE
            && item.count == 1
        {
            saw_armor_slot = true;
            break;
        }
    }
    if !saw_armor_slot {
        bail!("expected SET_PLAYER_INVENTORY slot 38 for equipped iron_chestplate");
    }

    // Shoot 3D Arrow from Bow -> verify live ADD_ENTITY with ARROW (6)!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give bow 1"))
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give arrow 4"))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(71, 0.0, 0.0))
        .await?;
    let mut saw_arrow_spawn = false;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::ARROW as i32
        {
            saw_arrow_spawn = true;
            break;
        }
    }
    if !saw_arrow_spawn {
        bail!("expected live ADD_ENTITY for shot 3D Arrow projectile");
    }

    // Place & toggle Oak Door (7254 closed -> 7252 open)!
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 9 -58 9 oak_door"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((9, -58, 9), 1, 72))
        .await?;
    let mut saw_door_open = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (9, -58, 9),
            state_id: 7252,
        } = read_next_play_event(&mut conn_a).await?
        {
            saw_door_open = true;
            break;
        }
    }
    if !saw_door_open {
        bail!("expected Oak Door state toggle 7254 -> 7252 on right-click");
    }

    // 7. Phase 10 Status Potion Effects (/effect speed 20), Bed Night-Skip, and Dynamic Torch Lighting!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("effect speed 20"))
        .await?;
    let mut saw_speed_effect = false;
    for _ in 0..1024 {
        if let PlayServerEvent::UpdateMobEffect {
            effect_id,
            duration_ticks,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && effect_id == ground_data::generated_effects::id::SPEED
            && duration_ticks == 400
        {
            saw_speed_effect = true;
            break;
        }
    }
    if !saw_speed_effect {
        bail!("expected UPDATE_MOB_EFFECT for /effect speed 20");
    }

    // Place Red Bed at night & right-click to sleep through night -> morning (1000 ticks)!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("time night"))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 10 -58 10 red_bed"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((10, -58, 10), 1, 80))
        .await?;
    let mut saw_morning_bed_skip = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetTime { day_time, .. } = read_next_play_event(&mut conn_a).await?
            && (1_000..1_100).contains(&day_time)
        {
            saw_morning_bed_skip = true;
            break;
        }
    }
    if !saw_morning_bed_skip {
        bail!("expected Red Bed right-click at night to skip to morning (1000 ticks)");
    }

    // 8. Phase 12 Container Windows: Open Crafting Table (`OPEN_SCREEN` + `CONTAINER_SET_CONTENT`),
    //    `CONTAINER_CLICK` 3x3 craft, and `CONTAINER_CLOSE`!
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 11 -58 11 crafting_table"),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give oak_planks 8"))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((11, -58, 11), 1, 85))
        .await?;
    let mut opened_cid = None;
    let mut opened_sid = 0;
    let mut planks_slot = None;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::OpenScreen {
                container_id,
                menu_type: 12,
                ..
            } => {
                opened_cid = Some(container_id);
            }
            PlayServerEvent::ContainerSetContent {
                container_id,
                state_id,
                items,
                ..
            } if Some(container_id) == opened_cid => {
                opened_sid = state_id;
                planks_slot = items.iter().position(|it| {
                    it.item_id == ground_data::generated_items::id::OAK_PLANKS && it.count >= 2
                });
                break;
            }
            _ => {}
        }
    }
    let cid =
        opened_cid.context("expected OPEN_SCREEN (menu 12 = Crafting) from Crafting Table")?;
    let pslot = planks_slot.context("expected oak_planks in CONTAINER_SET_CONTENT")?;

    // Pick up planks, place 1 in grid slot 1 and 1 in grid slot 4 -> craft 4x stick in output slot 0!
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(cid, opened_sid, pslot as i16, 0, 0, (0, 0)),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(cid, opened_sid + 1, 1, 1, 0, (0, 0)),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(cid, opened_sid + 2, 4, 1, 0, (0, 0)),
        )
        .await?;
    let mut saw_stick_output = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetContent {
            container_id,
            items,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && container_id == cid
            && items.first().is_some_and(|it| {
                it.item_id == ground_data::generated_items::id::STICK && it.count == 4
            })
        {
            saw_stick_output = true;
            break;
        }
    }
    if !saw_stick_output {
        bail!("expected 3x3 Crafting Table CONTAINER_CLICK to produce 4x stick in output slot 0");
    }
    // Phase 13: Exercise c2s::PLACE_RECIPE auto-fill on open Crafting Table!
    conn_a
        .send_packet(c2s::PLACE_RECIPE, &encode_place_recipe(cid, 2, false))
        .await?;
    let mut saw_place_recipe = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetContent {
            container_id,
            items,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && container_id == cid
            && items.first().is_some_and(|it| {
                it.item_id == ground_data::generated_items::id::STICK && it.count == 4
            })
        {
            saw_place_recipe = true;
            break;
        }
    }
    if !saw_place_recipe {
        bail!("expected PLACE_RECIPE auto-fill to produce 4x stick in output slot 0");
    }
    conn_a
        .send_packet(c2s::CONTAINER_CLOSE, &encode_container_close(cid))
        .await?;

    // 9. Phase 14 Block-State Placement & Non-Cube Model Meshing:
    //    - Place oak_slab -> merge second oak_slab on top face into `type=double`!
    //    - Place oak_stairs on upper half of side face (`cursor_y = 0.85`, yaw = -90 East) -> `facing=east, half=top`!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give oak_slab 2"))
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == ground_data::generated_items::id::OAK_SLAB
            && item.count == 2
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((12, -59, 10), 1, 90))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((12, -58, 10), 1, 91))
        .await?;
    let mut saw_double_slab = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (12, -58, 10),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::state_property(state_id, "type") == Some("double")
        {
            saw_double_slab = true;
            break;
        }
    }
    if !saw_double_slab {
        bail!("expected second oak_slab click to merge into type=double");
    }

    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([11.5, -58.0, 10.5], -90.0, 0.0, true),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give oak_stairs 1"))
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == ground_data::generated_items::id::OAK_STAIRS
            && item.count == 1
        {
            break;
        }
    }
    conn_a
        .send_packet(
            c2s::USE_ITEM_ON,
            &encode_use_item_on_cursor((12, -58, 10), 4, [0.0, 0.85, 0.5], 92),
        )
        .await?;
    let mut placed_top_stair = None;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (11, -58, 10),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::state_property(state_id, "half") == Some("top")
            && ground_world::generated_blocks::state_property(state_id, "facing") == Some("east")
        {
            placed_top_stair = Some(state_id);
            break;
        }
    }
    if placed_top_stair.is_none() {
        bail!("expected oak_stairs with cursor_y=0.85 & yaw=-90 to place facing=east, half=top");
    }

    // 10. Phase 15 Fluids, Buckets, Cellular Flow & Lava+Water Obsidian Reaction:
    //     - Place lava_bucket on solid grass (13, -60, 10) -> (13, -59, 10) and water_bucket adjacent (14, -60, 10) -> (14, -59, 10)
    //     - Verify live server cellular fluid tick turns lava source at (13, -59, 10) into obsidian!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give lava_bucket 1"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::LAVA_BUCKET
            && item.count == 1
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((13, -60, 10), 1, 93))
        .await?;
    let mut saw_lava_placed = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (13, -59, 10),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::block_by_state_id(state_id)
                .is_some_and(|b| b.name == "minecraft:lava")
        {
            saw_lava_placed = true;
            break;
        }
    }
    if !saw_lava_placed {
        bail!("expected lava_bucket click to place lava source at (13, -59, 10)");
    }

    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give water_bucket 1"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::WATER_BUCKET
            && item.count == 1
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((14, -60, 10), 1, 94))
        .await?;
    let obsidian_id = ground_world::generated_blocks::default_state_by_name("obsidian").unwrap();
    let mut saw_obsidian = false;
    for _ in 0..2048 {
        if let PlayServerEvent::BlockUpdate {
            pos: (13, -59, 10),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && state_id == obsidian_id
        {
            saw_obsidian = true;
            break;
        }
    }
    if !saw_obsidian {
        bail!("expected water next to lava source at (13, -59, 10) to generate obsidian");
    }

    // Scoop water source at (14, -59, 10) back up with empty bucket
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((14, -59, 10), 1, 95))
        .await?;
    let mut refilled_water_bucket = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::WATER_BUCKET
            && item.count == 1
        {
            refilled_water_bucket = true;
            break;
        }
    }
    if !refilled_water_bucket {
        bail!("expected empty bucket click on water source to refill water_bucket");
    }

    // Phase 16: Stride >1.8 blocks on spawn plaza to trigger live S2C SOUND footstep packet + verify skin/audio pipelines
    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([8.0, -58.0, 8.0], 0.0, 0.0, true),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([5.6, -58.0, 8.0], 0.0, 0.0, true),
        )
        .await?;
    let mut saw_step_sound = false;
    for _ in 0..1024 {
        if let PlayServerEvent::Sound {
            sound: SoundHolder::RegistryId(sid),
            source: ground_protocol::config_play::SoundSource::Players,
            volume,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && volume > 0.0
        {
            let mut sfx_smoke = SoundTriggerQueue::new("./assets");
            let frames = sfx_smoke.trigger_sound_id(
                sid,
                AudioCategory::Players,
                [5.6, -58.0, 8.0],
                0.0,
                Some([5.6, -58.0, 8.0]),
                volume,
                1.0,
                777,
                None,
            );
            if frames >= 256 {
                saw_step_sound = true;
                break;
            }
        }
    }
    if !saw_step_sound {
        bail!("expected live MC 26.3 S2C SOUND packet after 2.4-block stride on spawn plaza");
    }
    let skin_mesh_classic = ground_render::player_skin::build_textured_player_mesh(
        Vec3::new(8.0, -58.0, 8.0),
        0.0,
        false,
        SkinModel::Classic,
    );
    let skin_mesh_slim = ground_render::player_skin::build_textured_player_mesh(
        Vec3::new(8.0, -58.0, 8.0),
        0.0,
        true,
        SkinModel::Slim,
    );
    let cape_mesh =
        ground_render::player_skin::build_player_cape_mesh(Vec3::new(8.0, -58.0, 8.0), 0.0, false);
    if skin_mesh_classic.indices.is_empty()
        || skin_mesh_slim.indices.is_empty()
        || cape_mesh.indices.is_empty()
    {
        bail!("expected 64x64 classic/slim player skin and 64x32 cape meshes to be non-empty");
    }

    // 11. Phase 18 Live E2E: Enchanting Table, Anvil Rename, Grindstone XP Orb, Hoe Tilling, Crop Planting & Bone Meal!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("xp 1500"))
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give diamond_pickaxe 1"),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give lapis_lazuli 8"),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 9 -58 9 enchanting_table"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((9, -58, 9), 1, 96))
        .await?;

    let mut ench_cid = None;
    let mut ench_sid = 0;
    let mut pick_slot = None;
    let mut lapis_slot = None;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::OpenScreen {
                container_id,
                menu_type: 13,
                ..
            } => ench_cid = Some(container_id),
            PlayServerEvent::ContainerSetContent {
                container_id,
                state_id,
                items,
                ..
            } if Some(container_id) == ench_cid => {
                ench_sid = state_id;
                pick_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::DIAMOND_PICKAXE);
                lapis_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::LAPIS_LAZULI);
                break;
            }
            _ => {}
        }
    }
    let ecid = ench_cid.context("expected OPEN_SCREEN (menu 13 = Enchantment)")?;
    let p_s = pick_slot.context("expected diamond_pickaxe in Enchantment slots")?;
    let l_s = lapis_slot.context("expected lapis_lazuli in Enchantment slots")?;

    // Place pickaxe into slot 0 and lapis into slot 1, then click offer 0!
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(ecid, ench_sid, p_s as i16, 0, 1, (0, 0)),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(ecid, ench_sid + 1, l_s as i16, 0, 1, (0, 0)),
        )
        .await?;
    let mut saw_enchant_offer_cost = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetData {
            container_id,
            id: 0,
            value,
        } = read_next_play_event(&mut conn_a).await?
            && container_id == ecid
            && value >= 1
        {
            saw_enchant_offer_cost = true;
            break;
        }
    }
    if !saw_enchant_offer_cost {
        bail!("expected Enchanting Table CONTAINER_SET_DATA offer cost >= 1");
    }
    conn_a
        .send_packet(
            c2s::CONTAINER_BUTTON_CLICK,
            &encode_container_button_click(ecid, 0),
        )
        .await?;
    let mut saw_enchanted_pick = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetContent {
            container_id,
            items,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && container_id == ecid
            && items
                .first()
                .is_some_and(|it| it.item_id == item_id::DIAMOND_PICKAXE && it.has_glint())
        {
            saw_enchanted_pick = true;
            break;
        }
    }
    if !saw_enchanted_pick {
        bail!("expected CONTAINER_BUTTON_CLICK(0) to enchant diamond_pickaxe with glint");
    }
    conn_a
        .send_packet(c2s::CONTAINER_CLOSE, &encode_container_close(ecid))
        .await?;

    // Anvil Rename E2E (`OPEN_SCREEN` menu 8 + `RENAME_ITEM`)
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 10 -58 9 anvil"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((10, -58, 9), 1, 97))
        .await?;
    let mut anvil_cid = None;
    let mut anvil_sid = 0;
    let mut anvil_pick_slot = None;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::OpenScreen {
                container_id,
                menu_type: 8,
                ..
            } => anvil_cid = Some(container_id),
            PlayServerEvent::ContainerSetContent {
                container_id,
                state_id,
                items,
                ..
            } if Some(container_id) == anvil_cid => {
                anvil_sid = state_id;
                anvil_pick_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::DIAMOND_PICKAXE && it.has_glint());
                break;
            }
            _ => {}
        }
    }
    let acid = anvil_cid.context("expected OPEN_SCREEN (menu 8 = Anvil)")?;
    let ap_s = anvil_pick_slot.context("expected enchanted diamond_pickaxe in Anvil slots")?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(acid, anvil_sid, ap_s as i16, 0, 1, (0, 0)),
        )
        .await?;
    conn_a
        .send_packet(c2s::RENAME_ITEM, &encode_rename_item("Solara Pick"))
        .await?;
    let mut saw_renamed_output = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetSlot {
            container_id,
            slot: 2,
            item,
            ..
        } = read_next_play_event(&mut conn_a).await?
            && container_id == acid
            && item.custom_name.as_deref() == Some("Solara Pick")
        {
            saw_renamed_output = true;
            break;
        }
    }
    if !saw_renamed_output {
        bail!("expected Anvil RENAME_ITEM to produce 'Solara Pick' in output slot 2");
    }
    conn_a
        .send_packet(c2s::CONTAINER_CLOSE, &encode_container_close(acid))
        .await?;

    // Grindstone Disenchant E2E (`OPEN_SCREEN` menu 15 -> spawns EXPERIENCE_ORB entity type 50!)
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 11 -58 9 grindstone"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((11, -58, 9), 1, 98))
        .await?;
    let mut grind_cid = None;
    let mut grind_sid = 0;
    let mut grind_pick_slot = None;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::OpenScreen {
                container_id,
                menu_type: 15,
                ..
            } => grind_cid = Some(container_id),
            PlayServerEvent::ContainerSetContent {
                container_id,
                state_id,
                items,
                ..
            } if Some(container_id) == grind_cid => {
                grind_sid = state_id;
                grind_pick_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::DIAMOND_PICKAXE && it.has_glint());
                break;
            }
            _ => {}
        }
    }
    let gcid = grind_cid.context("expected OPEN_SCREEN (menu 15 = Grindstone)")?;
    let gp_s = grind_pick_slot.context("expected enchanted pick in Grindstone")?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(gcid, grind_sid, gp_s as i16, 0, 1, (0, 0)),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CONTAINER_CLICK,
            &encode_container_click(gcid, grind_sid + 1, 2, 0, 1, (0, 0)),
        )
        .await?;
    let mut saw_xp_orb = false;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::EXPERIENCE_ORB as i32
        {
            saw_xp_orb = true;
            break;
        }
    }
    if !saw_xp_orb {
        bail!("expected Grindstone disenchant to spawn live EXPERIENCE_ORB entity");
    }
    conn_a
        .send_packet(c2s::CONTAINER_CLOSE, &encode_container_close(gcid))
        .await?;

    // Farming E2E: Hoe Till dirt -> Farmland, plant wheat_seeds -> wheat[age=0], Bone Meal -> age >= 2 + LEVEL_EVENT(1505)!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 7 -59 12 dirt"),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 7 -58 12 air"),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give iron_hoe 1"))
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::IRON_HOE
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((7, -59, 12), 1, 99))
        .await?;
    let mut saw_farmland = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (7, -59, 12),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::block_by_state_id(state_id)
                .is_some_and(|b| b.name == "minecraft:farmland")
        {
            saw_farmland = true;
            break;
        }
    }
    if !saw_farmland {
        bail!("expected iron_hoe right-click on dirt to till minecraft:farmland");
    }
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give wheat_seeds 1"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::WHEAT_SEEDS
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((7, -59, 12), 1, 100))
        .await?;
    let mut saw_wheat_planted = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (7, -58, 12),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::block_by_state_id(state_id)
                .is_some_and(|b| b.name == "minecraft:wheat")
        {
            saw_wheat_planted = true;
            break;
        }
    }
    if !saw_wheat_planted {
        bail!("expected wheat_seeds click on farmland to plant minecraft:wheat");
    }
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give bone_meal 2"))
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::BONE_MEAL
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((7, -58, 12), 1, 101))
        .await?;
    let mut saw_bonemeal_growth = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate {
            pos: (7, -58, 12),
            state_id,
        } = read_next_play_event(&mut conn_a).await?
            && ground_world::generated_blocks::state_property(state_id, "age")
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|age| age >= 2)
        {
            saw_bonemeal_growth = true;
            break;
        }
    }
    if !saw_bonemeal_growth {
        bail!("expected bone_meal on wheat[age=0] to grow wheat to age >= 2");
    }

    // 12. Phase 19 Live E2E: Brewing Stand (Menu 11), Fuel+Reagent+Bottle Tick,
    //     Lingering Poison Cloud (AreaEffectCloud + EntityEffect + LevelEvent 2002), & Drink Potion!
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("difficulty peaceful"),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("kill"))
        .await?;
    conn_a
        .send_packet(c2s::CLIENT_COMMAND, &encode_perform_respawn())
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetHealth { health, .. } = read_next_play_event(&mut conn_a).await?
            && (health - 20.0).abs() < 1e-4
        {
            break;
        }
    }
    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([5.5, -58.0, 8.5], 0.0, 88.0, true),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give blaze_powder 4"),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give nether_wart 4"),
        )
        .await?;
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("give potion water"))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("setblock 5 -58 12 brewing_stand"),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((5, -58, 12), 1, 102))
        .await?;

    let mut brew_cid = None;
    let mut brew_sid = 0;
    let mut blaze_slot = None;
    let mut wart_slot = None;
    let mut water_potion_slot = None;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::OpenScreen {
                container_id,
                menu_type: 11,
                ..
            } => brew_cid = Some(container_id),
            PlayServerEvent::ContainerSetContent {
                container_id,
                state_id,
                items,
                ..
            } if Some(container_id) == brew_cid => {
                brew_sid = state_id;
                blaze_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::BLAZE_POWDER);
                wart_slot = items
                    .iter()
                    .position(|it| it.item_id == item_id::NETHER_WART);
                water_potion_slot = items.iter().position(|it| it.item_id == item_id::POTION);
                break;
            }
            _ => {}
        }
    }
    let bcid = brew_cid.context("expected OPEN_SCREEN (menu 11 = BrewingStand)")?;
    let b_s = blaze_slot.context("expected blaze_powder in BrewingStand player slots")?;
    let w_s = wart_slot.context("expected nether_wart in BrewingStand player slots")?;
    let p_s = water_potion_slot.context("expected potion water in BrewingStand player slots")?;

    // Pickup+place blaze_powder -> fuel(4), nether_wart -> reagent(3), potion(water) -> bottle(0)
    for (src_slot, dst_slot) in [(b_s, 4i16), (w_s, 3i16), (p_s, 0i16)] {
        conn_a
            .send_packet(
                c2s::CONTAINER_CLICK,
                &encode_container_click(bcid, brew_sid, src_slot as i16, 0, 0, (0, 0)),
            )
            .await?;
        brew_sid += 1;
        conn_a
            .send_packet(
                c2s::CONTAINER_CLICK,
                &encode_container_click(bcid, brew_sid, dst_slot, 0, 0, (0, 0)),
            )
            .await?;
        brew_sid += 1;
    }

    let mut saw_brew_progress = false;
    let mut saw_brew_fuel = false;
    for _ in 0..1024 {
        if let PlayServerEvent::ContainerSetData {
            container_id,
            id,
            value,
        } = read_next_play_event(&mut conn_a).await?
            && container_id == bcid
        {
            if id == 0 && value > 0 {
                saw_brew_progress = true;
            }
            if id == 1 && (1..=20).contains(&value) {
                saw_brew_fuel = true;
            }
            if saw_brew_progress && saw_brew_fuel {
                break;
            }
        }
    }
    if !saw_brew_progress || !saw_brew_fuel {
        bail!(
            "expected Brewing Stand CONTAINER_SET_DATA active brew_time>0 ({saw_brew_progress}) & fuel in 1..=20 ({saw_brew_fuel})"
        );
    }
    conn_a
        .send_packet(c2s::CONTAINER_CLOSE, &encode_container_close(bcid))
        .await?;

    // Give lingering_potion poison, throw at feet -> live AreaEffectCloud + LevelEvent(2002) + Poison effect!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give lingering_potion poison"),
        )
        .await?;
    let mut got_lingering = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::LINGERING_POTION
            && item.potion_id == Some(28)
        {
            got_lingering = true;
            break;
        }
    }
    if !got_lingering {
        bail!("expected /give lingering_potion poison to set slot 0 with potion_id=28");
    }
    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([5.5, -58.0, 8.5], 0.0, 88.0, true),
        )
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(103, 0.0, 88.0))
        .await?;
    let mut saw_area_cloud = false;
    let mut saw_splash_2002 = false;
    let mut saw_poison_effect = false;
    for _ in 0..2048 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::AddEntity(ent)
                if ent.entity_type
                    == ground_data::generated_entities::id::AREA_EFFECT_CLOUD as i32 =>
            {
                saw_area_cloud = true;
            }
            PlayServerEvent::LevelEvent {
                event_type: 2002, ..
            } => {
                saw_splash_2002 = true;
            }
            PlayServerEvent::UpdateMobEffect {
                entity_id,
                effect_id: 18,
                ..
            } if entity_id == boot_a.join_info.entity_id => {
                saw_poison_effect = true;
            }
            _ => {}
        }
        if saw_area_cloud && saw_splash_2002 && saw_poison_effect {
            break;
        }
    }
    if !saw_area_cloud || !saw_splash_2002 || !saw_poison_effect {
        bail!(
            "expected lingering poison throw to spawn AreaEffectCloud ({saw_area_cloud}), LevelEvent 2002 ({saw_splash_2002}), and Poison effect 18 ({saw_poison_effect})"
        );
    }

    // Drink Potion of Swiftness -> Speed (effect 0) + empty glass_bottle returned in hand!
    conn_a
        .send_packet(
            c2s::CHAT_COMMAND,
            &encode_chat_command("give potion swiftness"),
        )
        .await?;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 0, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::POTION
        {
            break;
        }
    }
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(104, 0.0, 0.0))
        .await?;
    let mut saw_speed_effect = false;
    let mut saw_empty_bottle = false;
    for _ in 0..1024 {
        match read_next_play_event(&mut conn_a).await? {
            PlayServerEvent::UpdateMobEffect {
                entity_id,
                effect_id: 0,
                ..
            } if entity_id == boot_a.join_info.entity_id => {
                saw_speed_effect = true;
            }
            PlayServerEvent::SetPlayerInventory { slot: 0, item }
                if item.item_id == item_id::GLASS_BOTTLE =>
            {
                saw_empty_bottle = true;
            }
            _ => {}
        }
        if saw_speed_effect && saw_empty_bottle {
            break;
        }
    }
    if !saw_speed_effect || !saw_empty_bottle {
        bail!(
            "expected drinking Potion of Swiftness to grant Speed ({saw_speed_effect}) and return glass_bottle ({saw_empty_bottle})"
        );
    }

    // Verify procedural BrewingStand model, splash particles, 3D AreaEffectCloud/Potion, and BrewingStand UI
    let mut brew_sec = ground_world::ChunkSection::new_air();
    let brewing_stand_state =
        ground_world::generated_blocks::default_state_by_name("brewing_stand")
            .context("missing generated brewing_stand block state")?;
    brew_sec.set(8, 2, 8, brewing_stand_state);
    let brew_mesh = ground_world::mesh::mesh_section(&brew_sec);
    if brew_mesh.indices.is_empty() {
        bail!("expected procedural 3D BrewingStand block mesh to produce triangles");
    }

    // Exercise 3D entities (including Chicken/Skeleton/Spider/Creeper/Arrow) + 3D particles/rain + F5 local player + UI
    let mut pw = ground_particles::ParticleWorld::new();
    pw.spawn_block_break([8, -59, 7], [128, 128, 132, 255]);
    pw.spawn_potion_splash(Vec3::new(5.5, -57.7, 12.5), [135, 163, 99, 255]);
    pw.set_raining(true);
    pw.step(0.05, Vec3::new(8.0, -56.0, 8.0));
    let (_everts, eidx) = build_scene_entities_particles_and_outline_mesh(
        &[
            RemoteEntityVisual {
                entity_id: boot_b.join_info.entity_id,
                entity_type: ENTITY_TYPE_PLAYER as u32,
                feet_pos: Vec3::new(8.0, -58.0, 8.0),
                yaw_deg: 90.0,
                sneaking: false,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9001,
                entity_type: ground_data::generated_entities::id::CREEPER,
                feet_pos: Vec3::new(10.0, -58.0, 8.0),
                yaw_deg: 0.0,
                sneaking: false,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9002,
                entity_type: ground_data::generated_entities::id::SKELETON,
                feet_pos: Vec3::new(12.0, -58.0, 8.0),
                yaw_deg: 45.0,
                sneaking: false,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9003,
                entity_type: ground_data::generated_entities::id::SPIDER,
                feet_pos: Vec3::new(14.0, -58.0, 8.0),
                yaw_deg: 180.0,
                sneaking: false,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9004,
                entity_type: ground_data::generated_entities::id::CHICKEN,
                feet_pos: Vec3::new(6.0, -58.0, 8.0),
                yaw_deg: 270.0,
                sneaking: false,
                is_baby: true,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9005,
                entity_type: ground_data::generated_entities::id::ARROW,
                feet_pos: Vec3::new(8.0, -56.5, 10.0),
                yaw_deg: 0.0,
                sneaking: false,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9006,
                entity_type: ground_data::generated_entities::id::EXPERIENCE_ORB,
                feet_pos: Vec3::new(7.0, -57.5, 9.0),
                xp_value: 5,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9007,
                entity_type: ground_data::generated_entities::id::SPLASH_POTION,
                feet_pos: Vec3::new(5.5, -56.8, 11.5),
                effect_color: Some([51, 235, 255, 255]),
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9008,
                entity_type: ground_data::generated_entities::id::AREA_EFFECT_CLOUD,
                feet_pos: Vec3::new(5.5, -58.0, 12.5),
                cloud_radius: 2.5,
                effect_color: Some([135, 163, 99, 255]),
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9009,
                entity_type: ground_data::generated_entities::id::OAK_BOAT,
                feet_pos: Vec3::new(14.0, -58.0, 12.0),
                paddle_left: true,
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9010,
                entity_type: ground_data::generated_entities::id::MINECART,
                feet_pos: Vec3::new(16.0, -58.0, 12.0),
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9011,
                entity_type: ground_data::generated_entities::id::HORSE,
                feet_pos: Vec3::new(18.0, -58.0, 12.0),
                horse_tamed: true,
                has_saddle: true,
                horse_armor_item: item_id::DIAMOND_HORSE_ARMOR,
                rope_target: Some(Vec3::new(19.5, -56.8, 12.0)),
                ..Default::default()
            },
            RemoteEntityVisual {
                entity_id: 9012,
                entity_type: ground_data::generated_entities::id::FISHING_BOBBER,
                feet_pos: Vec3::new(20.0, -58.0, 14.0),
                fishing_biting: true,
                rope_target: Some(Vec3::new(18.0, -56.5, 12.0)),
                ..Default::default()
            },
        ],
        Some(RemoteEntityVisual {
            entity_id: -1,
            entity_type: ENTITY_TYPE_PLAYER as u32,
            feet_pos: Vec3::new(8.0, -58.0, 6.0),
            yaw_deg: 0.0,
            sneaking: true,
            ..Default::default()
        }),
        pw.particles(),
        Some([8, -59, 8]),
    );
    let ui_verts = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        selected_slot: 0,
        health: 16.0,
        food: 20,
        air_supply: 150,
        head_in_water: true,
        on_fire: true,
        armor_points: 15,
        xp_level: 3,
        xp_progress: 0.65,
        day_time_ticks: 12_500,
        inventory_open: true,
        chat_open: true,
        chat_input: "/weather rain".into(),
        fps: 300,
        frame_ms: 3.3,
        camera_pos: [8.0, -56.0, 8.0],
        chunk_count: 81,
        entity_count: starter_mobs + 1,
        effect_badges: vec![
            ("SPEED 20S".into(), [92, 212, 250, 245]),
            ("NIGHT VIS 30S".into(), [112, 242, 148, 245]),
        ],
        chat_lines: vec![
            "Playable Phase 19 Brewing, All 40 Effects, Splash/Lingering Potions & Tipped Arrows verified!"
                .into(),
        ],
        ..Default::default()
    });
    let brew_base_ui_verts = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        ..Default::default()
    });
    let brew_ui_verts = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        container: ground_ui::ContainerWindowModel {
            open: true,
            menu: ground_ui::ContainerMenuKind::BrewingStand,
            title: "Brewing Stand".into(),
            slots: vec![ground_ui::UiSlotDisplay::default(); 41],
            brewing_data: [200, 19, 400, 20],
            ..Default::default()
        },
        ..Default::default()
    });
    if brew_ui_verts.len() <= brew_base_ui_verts.len() {
        bail!("expected BrewingStand overlay UI to add fuel/brew progress & slot geometry");
    }

    // 13. Phase 20 Boats, Minecarts & Rails, Horses/Donkeys/Mules, Mount Inventory/Jump Bar, Leads & Fishing!
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("clear"))
        .await?;
    conn_a
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([5.5, -58.0, 5.5], 0.0, 0.0, true),
        )
        .await?;
    conn_b
        .send_packet(
            c2s::MOVE_PLAYER_POS_ROT,
            &encode_move_player_pos_rot([6.5, -58.0, 5.5], 0.0, 0.0, true),
        )
        .await?;
    for give_cmd in [
        "give rail 16",
        "give detector_rail 4",
        "give minecart 1",
        "give oak_boat 1",
        "give fishing_rod 1",
        "give golden_carrot 8",
        "give saddle 1",
        "give diamond_horse_armor 1",
        "give lead 2",
    ] {
        conn_a
            .send_packet(c2s::CHAT_COMMAND, &encode_chat_command(give_cmd))
            .await?;
    }
    let mut lead_in_slot_8 = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPlayerInventory { slot: 8, item } =
            read_next_play_event(&mut conn_a).await?
            && item.item_id == item_id::LEAD
        {
            lead_in_slot_8 = true;
            break;
        }
    }
    if !lead_in_slot_8 {
        bail!("expected /clear + 9 /give commands to populate hotbar slots 0..=8 through LEAD");
    }

    // Verify procedural 3D meshes for all 4 rail variants
    for rname in ["rail", "powered_rail", "detector_rail", "activator_rail"] {
        let mut rsec = ground_world::ChunkSection::new_air();
        let rstate = ground_world::generated_blocks::default_state_by_name(rname)
            .context("missing generated rail state")?;
        rsec.set(8, 2, 8, rstate);
        if ground_world::mesh::mesh_section(&rsec).indices.is_empty() {
            bail!("expected procedural 3D {rname} mesh to produce triangles");
        }
    }

    // Place rail + detector_rail + minecart -> board -> drive onto detector -> dismount
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(0))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((4, -59, 5), 1, 120))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(1))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((4, -59, 6), 1, 121))
        .await?;
    let mut saw_detector_placed = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate { pos, state_id } =
            read_next_play_event(&mut conn_a).await?
            && pos == (4, -58, 6)
            && ground_world::generated_blocks::block_by_state_id(state_id)
                .is_some_and(|b| b.name == "minecraft:detector_rail")
        {
            saw_detector_placed = true;
            break;
        }
    }
    if !saw_detector_placed {
        bail!("expected detector_rail BlockUpdate at (4, -58, 6)");
    }

    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(2))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((4, -58, 5), 1, 122))
        .await?;
    let mut minecart_eid = None;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::MINECART as i32
        {
            minecart_eid = Some(ent.entity_id);
            break;
        }
    }
    let cart_id = minecart_eid.context("expected ADD_ENTITY MINECART")?;
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(cart_id, 0, false))
        .await?;
    let mut mounted_cart = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetPassengers {
            vehicle_id,
            passengers,
        } = read_next_play_event(&mut conn_a).await?
            && vehicle_id == cart_id
            && passengers.contains(&boot_a.join_info.entity_id)
        {
            mounted_cart = true;
            break;
        }
    }
    if !mounted_cart {
        bail!("expected SET_PASSENGERS mounting Client A into Minecart");
    }
    conn_a
        .send_packet(
            c2s::MOVE_VEHICLE,
            &encode_move_vehicle([4.5, -57.9375, 6.5], 0.0, 0.0, true),
        )
        .await?;
    let mut detector_powered = false;
    for _ in 0..1024 {
        if let PlayServerEvent::BlockUpdate { pos, state_id } =
            read_next_play_event(&mut conn_a).await?
            && pos == (4, -58, 6)
            && ground_world::generated_blocks::state_property(state_id, "powered") == Some("true")
        {
            detector_powered = true;
            break;
        }
    }
    if !detector_powered {
        bail!("expected Minecart over detector_rail to set powered=true");
    }
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags {
                raw: PlayerInputFlags::SHIFT,
            }),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags { raw: 0 }),
        )
        .await?;

    // Place Oak Boat -> mount -> PaddleBoat -> broadcast metadata
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(3))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM_ON, &encode_use_item_on((6, -59, 5), 1, 123))
        .await?;
    let mut boat_eid = None;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::OAK_BOAT as i32
        {
            boat_eid = Some(ent.entity_id);
            break;
        }
    }
    let boat_id = boat_eid.context("expected ADD_ENTITY OAK_BOAT")?;
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(boat_id, 0, false))
        .await?;
    conn_a
        .send_packet(c2s::PADDLE_BOAT, &encode_paddle_boat(true, false))
        .await?;
    let mut saw_paddle_meta = false;
    for _ in 0..1024 {
        if let PlayServerEvent::EntityPoseFlags {
            entity_id,
            paddle_left: Some(true),
            ..
        } = read_next_play_event(&mut conn_b).await?
            && entity_id == boat_id
        {
            saw_paddle_meta = true;
            break;
        }
    }
    if !saw_paddle_meta {
        bail!("expected Client B to receive Boat paddle_left=true metadata");
    }
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags {
                raw: PlayerInputFlags::SHIFT,
            }),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags { raw: 0 }),
        )
        .await?;

    // Cast Fishing Rod -> ADD_ENTITY(FISHING_BOBBER) -> Reel -> REMOVE_ENTITIES
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(4))
        .await?;
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(124, 0.0, 10.0))
        .await?;
    let mut hook_eid = None;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::FISHING_BOBBER as i32
        {
            hook_eid = Some(ent.entity_id);
            break;
        }
    }
    let hook_id = hook_eid.context("expected ADD_ENTITY FISHING_BOBBER")?;
    conn_a
        .send_packet(c2s::USE_ITEM, &encode_use_item_air(125, 0.0, 10.0))
        .await?;
    let mut hook_removed = false;
    for _ in 0..1024 {
        if let PlayServerEvent::RemoveEntities(ids) = read_next_play_event(&mut conn_a).await?
            && ids.contains(&hook_id)
        {
            hook_removed = true;
            break;
        }
    }
    if !hook_removed {
        bail!("expected reeling fishing rod to remove FISHING_BOBBER entity #{hook_id}");
    }

    // Spawn Horse -> mount & tame -> saddle + diamond armor -> MOUNT_SCREEN_OPEN -> Lead Horse (SET_ENTITY_LINK)
    conn_a
        .send_packet(c2s::CHAT_COMMAND, &encode_chat_command("spawnmob horse"))
        .await?;
    let mut spawned_horse = None;
    for _ in 0..1024 {
        if let PlayServerEvent::AddEntity(ent) = read_next_play_event(&mut conn_a).await?
            && ent.entity_type == ground_data::generated_entities::id::HORSE as i32
        {
            spawned_horse = Some(ent.entity_id);
            break;
        }
    }
    let horse_id = spawned_horse.context("expected /spawnmob horse ADD_ENTITY(HORSE)")?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(5))
        .await?;
    for _ in 0..6 {
        conn_a
            .send_packet(c2s::INTERACT, &encode_interact_entity(horse_id, 0, false))
            .await?;
    }
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags {
                raw: PlayerInputFlags::SHIFT,
            }),
        )
        .await?;
    conn_a
        .send_packet(
            c2s::PLAYER_INPUT,
            &encode_player_input(PlayerInputFlags { raw: 0 }),
        )
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(6))
        .await?;
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(horse_id, 0, false))
        .await?;
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(7))
        .await?;
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(horse_id, 0, false))
        .await?;
    let mut saw_horse_equip = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetEquipment { entity_id, slots } =
            read_next_play_event(&mut conn_a).await?
            && entity_id == horse_id
            && slots
                .iter()
                .any(|(s, st)| *s == 6 && st.item_id == item_id::DIAMOND_HORSE_ARMOR)
        {
            saw_horse_equip = true;
            break;
        }
    }
    if !saw_horse_equip {
        bail!("expected SET_EQUIPMENT diamond_horse_armor on tamed Horse #{horse_id}");
    }
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(horse_id, 0, true))
        .await?;
    let mut saw_mount_screen = false;
    for _ in 0..1024 {
        if let PlayServerEvent::MountScreenOpen { entity_id, .. } =
            read_next_play_event(&mut conn_a).await?
            && entity_id == horse_id
        {
            saw_mount_screen = true;
            break;
        }
    }
    if !saw_mount_screen {
        bail!("expected MOUNT_SCREEN_OPEN on Shift+Interact Horse #{horse_id}");
    }
    conn_a
        .send_packet(c2s::SET_CARRIED_ITEM, &encode_set_carried_item(8))
        .await?;
    conn_a
        .send_packet(c2s::INTERACT, &encode_interact_entity(horse_id, 0, false))
        .await?;
    let mut saw_leash_link = false;
    for _ in 0..1024 {
        if let PlayServerEvent::SetEntityLink {
            entity_id,
            holder_entity_id,
        } = read_next_play_event(&mut conn_a).await?
            && entity_id == horse_id
            && holder_entity_id == boot_a.join_info.entity_id
        {
            saw_leash_link = true;
            break;
        }
    }
    if !saw_leash_link {
        bail!("expected SET_ENTITY_LINK leashing Horse #{horse_id} to Client A");
    }

    let mount_ui_verts = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        mount_jump_charge: Some(0.75),
        mount_hint: Some("Mount — E chest, Space jump, Shift dismount".into()),
        container: ground_ui::ContainerWindowModel {
            open: true,
            menu: ground_ui::ContainerMenuKind::Mount { columns: 5 },
            title: "DONKEY / MULE CHEST".into(),
            slots: vec![ground_ui::UiSlotDisplay::default(); 53],
            ..Default::default()
        },
        ..Default::default()
    });
    if mount_ui_verts.len() <= brew_base_ui_verts.len() {
        bail!("expected Mount Chest UI + Jump Bar to emit overlay geometry");
    }

    println!(
        "Phase 20 Playable Survival Smoke OK | Chunks: {} (GreedyQuads: {}, MegaVboKB: {}) | StarterMobs: {} | Boats+Minecarts+Rails+Horse+Donkey+MountUI+Leads+Fishing: true | Brewing+40Effects+AreaCloud+TippedArrow: true | Enchanting+Anvil+Grindstone+XpOrb+Farming: true | Sounds+OggCatalog+Skins64x64+Capes: true | Fluids+Buckets+Obsidian: true | BlockStatePlacement+DoubleSlab+TopStairs: true | ContainerWindows+RecipeBook: true | MiningCracks+Durability+SneakPose: true | Effects+BedSleep+Armor+XP+3DArrow+Door: true | BreakParticles+ItemPickup: true | WeatherRain: true | PvP+Respawn: true | EntityParticleTris: {} | PlayableUiVerts: {}",
        boot_a.raw_chunk_packets.len(),
        initial_quads,
        (mega.vertices.len() * std::mem::size_of::<ground_world::mesh::PackedVoxelVertex>()) / 1024,
        starter_mobs,
        eidx.len() / 3,
        ui_verts.len()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    if let Some(target) = &cli.ping {
        let (host, port) = parse_host_port(target)?;
        info!(%host, port, "pinging Minecraft server");
        let (status, rtt) = ping_server(host, port).await?;
        println!(
            "Server: {} (protocol {}) | Players: {}/{} | RTT: {:.2} ms | MOTD: {}",
            status.version.name,
            status.version.protocol,
            status.players.online,
            status.players.max,
            rtt.as_secs_f64() * 1000.0,
            status.description.as_plain_text()
        );
        return Ok(());
    }

    let assets = LocalMojangAssets::open(&cli.assets_dir, None)?;
    let atlas = assets.build_block_atlas();
    let model_registry = BlockModelRegistry::build(&assets, &atlas);
    info!(
        mc_version = ground_protocol::MINECRAFT_VERSION,
        protocol = ground_protocol::PROTOCOL_VERSION,
        worker_threads = ground_world::worker_threads(),
        assets_dir = %assets.root().display(),
        atlas_tiles = atlas.tile_count,
        animated_tiles = atlas.animated_sprite_count(),
        mojang_png_tiles = atlas.loaded_mojang_pngs,
        json_blockstates = model_registry.loaded_json_blockstates,
        json_models = model_registry.loaded_json_models,
        total_blocks = ground_world::generated_blocks::TOTAL_BLOCKS,
        total_items = ground_data::generated_items::TOTAL_ITEMS,
        total_entities = ground_data::generated_entities::TOTAL_ENTITY_TYPES,
        "Solara-Ground initialized"
    );

    if let Some(target) = &cli.connect {
        let (host, port) = parse_host_port(target)?;

        #[cfg(feature = "dev-offline")]
        if cli.multiplayer_smoke {
            return run_multiplayer_smoke(host, port).await;
        }

        let (mut conn, finished) = match (&cli.username, cli.uuid, &cli.access_token) {
            (Some(username), Some(uuid), Some(token)) => {
                let session = SessionConfig {
                    username: username.clone(),
                    uuid,
                    access_token: RedactedToken::new(token.clone()),
                    assets_dir: cli.assets_dir.clone(),
                };
                info!(?session, %host, port, "connecting in online mode");
                login_online(
                    host,
                    port,
                    &session.username,
                    session.uuid,
                    session.access_token.expose_secret(),
                )
                .await?
            }
            #[cfg(feature = "dev-offline")]
            _ => {
                let dev_name = cli.username.as_deref().unwrap_or("SolaraDev");
                info!(username = %dev_name, %host, port, "connecting with dev-offline test feature");
                ground_protocol::client::login_dev_offline(host, port, dev_name).await?
            }
            #[cfg(not(feature = "dev-offline"))]
            _ => {
                bail!(
                    "Online-mode credentials (--username, --uuid, --access-token) are required to connect \
                     (supplied automatically by Solara Launcher)."
                );
            }
        };

        info!(
            username = %finished.username,
            uuid = %finished.uuid,
            "Login state succeeded, entering Configuration state"
        );
        let cfg_summary = complete_configuration(&mut conn, 6).await?;
        info!(
            registries = cfg_summary.registries_received,
            entries = cfg_summary.registry_entries_received,
            tag_groups = cfg_summary.tag_groups_received,
            "Configuration state complete, bootstrapping Play world"
        );

        let bootstrap = bootstrap_play_session(&mut conn).await?;

        let raw_packets = bootstrap.raw_chunk_packets;
        let models_for_boot = model_registry.clone();
        let decoded_columns = tokio::task::spawn_blocking(move || {
            decode_and_mesh_chunks_parallel_with_models(
                &raw_packets,
                OVERWORLD_SECTIONS,
                &models_for_boot,
            )
        })
        .await
        .context("join multi-core chunk decode & greedy mesh")??;

        let mut world_map = ClientWorldMap::new();
        let mut chunk_meshes: HashMap<ChunkPos, Vec<WorldSectionMesh>> = HashMap::new();
        let mut world_sections = Vec::new();
        let mut total_quads = 0usize;
        for col in decoded_columns {
            let mut col_ws = Vec::new();
            for (sec_idx, mesh) in col.meshes.into_iter().enumerate() {
                if !mesh.is_empty() {
                    total_quads += mesh.quad_count();
                    let world_y = OVERWORLD_MIN_Y + (sec_idx as i32) * 16;
                    let wsm = WorldSectionMesh {
                        origin: Vec3::new(
                            (col.pos.x * 16) as f32,
                            world_y as f32,
                            (col.pos.z * 16) as f32,
                        ),
                        mesh,
                    };
                    col_ws.push(wsm.clone());
                    world_sections.push(wsm);
                }
            }
            chunk_meshes.insert(col.pos, col_ws);
            world_map.insert_chunk(col.pos, col.sections);
        }

        let initial_entities: Vec<RemoteEntityVisual> = bootstrap
            .initial_entities
            .iter()
            .map(|e| {
                let mut vis = RemoteEntityVisual {
                    entity_id: e.entity_id,
                    entity_type: e.entity_type.max(0) as u32,
                    feet_pos: Vec3::new(
                        e.position[0] as f32,
                        e.position[1] as f32,
                        e.position[2] as f32,
                    ),
                    yaw_deg: e.yaw_deg,
                    sneaking: false,
                    ..Default::default()
                };
                for (meid, meta) in &bootstrap.initial_entity_metadata {
                    if *meid == e.entity_id {
                        apply_entity_metadata_to_visual(&mut vis, meta);
                    }
                }
                for (eeid, slots) in &bootstrap.initial_entity_equipment {
                    if *eeid == e.entity_id {
                        apply_entity_equipment_to_visual(&mut vis, slots);
                    }
                }
                vis
            })
            .collect();

        if cli.gameplay_smoke {
            return run_gameplay_smoke_session(
                &mut conn,
                &mut world_map,
                bootstrap.spawn.position,
                bootstrap.join_info.game_mode,
            )
            .await;
        }

        let cam = VoxelCamera {
            position: Vec3::new(
                bootstrap.spawn.position[0] as f32,
                bootstrap.spawn.position[1] as f32 + 1.62,
                bootstrap.spawn.position[2] as f32,
            ),
            yaw_rad: bootstrap.spawn.yaw_deg.to_radians(),
            pitch_rad: -0.20,
            ..Default::default()
        };

        let chunk_count = world_map.chunk_count();
        if cli.headless_smoke {
            let frustum = Frustum::from_view_proj(cam.view_proj_matrix());
            let mega = pack_mega_mesh_batch(&world_sections);
            let mut indirect_cmds = Vec::new();
            build_frustum_culled_indirect_cmds(&mega.slots, &frustum, &mut indirect_cmds);
            println!(
                "Play Smoke OK | Player: {} | Chunks: {} | MegaSlots: {} | IndirectDraws: {} | GreedyQuads: {} | Entities: {}",
                finished.username,
                chunk_count,
                mega.slots.len(),
                indirect_cmds.len(),
                total_quads,
                initial_entities.len()
            );
            return Ok(());
        }

        let initial_options = load_options(&cli.game_dir);
        let initial_servers = load_servers(&cli.game_dir);
        let worlds_dir = cli.game_dir.join("worlds");
        let initial_worlds = scan_singleplayer_worlds(&worlds_dir);
        let singleplayer_server_found =
            find_local_server_binary(cli.server_bin.as_deref()).is_some();

        let bridge = spawn_live_network_bridge(
            conn,
            LiveBridgeInit {
                world_map,
                chunk_meshes,
                model_registry,
                initial_entities: initial_entities.clone(),
                initial_players: bootstrap.initial_players.clone(),
                initial_inventory: bootstrap.initial_inventory,
                initial_entity_links: bootstrap.initial_entity_links.clone(),
                initial_passengers: bootstrap.initial_passengers.clone(),
                local_entity_id: bootstrap.join_info.entity_id,
                local_uuid: finished.uuid,
                spawn_feet: bootstrap.spawn.position,
                assets_dir: cli.assets_dir.clone(),
                game_dir: cli.game_dir.clone(),
                initial_options: initial_options.clone(),
            },
        );
        return run_voxel_window(WindowLaunchConfig {
            title: format!(
                "Solara-Ground {} — {}",
                ground_protocol::MINECRAFT_VERSION,
                target
            ),
            atlas,
            camera: cam,
            sections: world_sections,
            entities: initial_entities,
            initial_health: bootstrap.initial_health,
            initial_day_time: bootstrap.initial_day_time,
            initial_inventory: bootstrap.initial_inventory,
            initial_inventory_damage: bootstrap.initial_inventory_damage,
            initial_xp: bootstrap.initial_xp,
            initial_survival: bootstrap.join_info.game_mode == 0,
            initial_chunks: chunk_count,
            bridge: Some(bridge),
            initial_screen: AppScreen::InGame,
            initial_options,
            initial_servers,
            initial_worlds,
            singleplayer_server_found,
            server_label: target.clone(),
        });
    }

    // Default / `--menu` launch: open the full Title Screen (Singleplayer, Multiplayer, Options)
    let initial_options = load_options(&cli.game_dir);
    let initial_servers = load_servers(&cli.game_dir);
    let worlds_dir = cli.game_dir.join("worlds");
    let initial_worlds = scan_singleplayer_worlds(&worlds_dir);
    let server_bin = find_local_server_binary(cli.server_bin.as_deref());
    let singleplayer_server_found = server_bin.is_some();

    let bridge = spawn_menu_supervisor(MenuSupervisorConfig {
        assets_dir: cli.assets_dir.clone(),
        game_dir: cli.game_dir.clone(),
        model_registry,
        server_bin,
        username: cli.username.clone(),
        uuid: cli.uuid,
        access_token: cli.access_token.clone().map(RedactedToken::new),
        initial_options: initial_options.clone(),
    });

    run_voxel_window(WindowLaunchConfig {
        title: format!(
            "Solara-Ground {} — Title Screen",
            ground_protocol::MINECRAFT_VERSION
        ),
        atlas,
        camera: VoxelCamera::default(),
        sections: Vec::new(),
        entities: Vec::new(),
        initial_health: (20.0, 20),
        initial_day_time: 1000,
        initial_inventory: [(0, 0); 40],
        initial_inventory_damage: [0; 40],
        initial_xp: (0.0, 0, 0),
        initial_survival: true,
        initial_chunks: 0,
        bridge: Some(bridge),
        initial_screen: AppScreen::Title,
        initial_options,
        initial_servers,
        initial_worlds,
        singleplayer_server_found,
        server_label: "MENU".into(),
    })
}

struct MenuSupervisorConfig {
    assets_dir: PathBuf,
    game_dir: PathBuf,
    model_registry: BlockModelRegistry,
    server_bin: Option<PathBuf>,
    username: Option<String>,
    uuid: Option<Uuid>,
    access_token: Option<RedactedToken>,
    initial_options: ClientOptions,
}

async fn login_with_cfg(
    host: &str,
    port: u16,
    cfg: &MenuSupervisorConfig,
) -> Result<(ClientConnection, ground_protocol::packets::LoginFinishedS2c)> {
    match (&cfg.username, cfg.uuid, &cfg.access_token) {
        (Some(username), Some(uuid), Some(token)) => {
            login_online(host, port, username, uuid, token.expose_secret())
                .await
                .map_err(anyhow::Error::from)
        }
        #[cfg(feature = "dev-offline")]
        _ => {
            let dev_name = cfg.username.as_deref().unwrap_or("SolaraDev");
            ground_protocol::client::login_dev_offline(host, port, dev_name)
                .await
                .map_err(anyhow::Error::from)
        }
        #[cfg(not(feature = "dev-offline"))]
        _ => bail!(
            "Online-mode credentials (--username, --uuid, --access-token) are required to join servers"
        ),
    }
}

fn spawn_menu_supervisor(cfg: MenuSupervisorConfig) -> LiveRenderBridge {
    let (scene_tx, scene_rx) = mpsc::channel::<RenderSceneUpdate>();
    let (action_tx, action_rx) = mpsc::channel::<ClientWindowAction>();

    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            return;
        };

        rt.block_on(async move {
            let mut active_options = cfg.initial_options.clone();
            let mut active_bridge: Option<LiveRenderBridge> = None;
            let mut active_local_server: Option<LocalServerProcess> = None;
            let worlds_dir = cfg.game_dir.join("worlds");
            let mut tick = tokio::time::interval(std::time::Duration::from_millis(16));

            loop {
                tick.tick().await;

                // Forward scene updates from an active live game session to the window
                if let Some(live) = &active_bridge {
                    let mut dropped = false;
                    loop {
                        match live.scene_rx.try_recv() {
                            Ok(upd) => {
                                if scene_tx.send(upd).is_err() {
                                    return;
                                }
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(mpsc::TryRecvError::Disconnected) => {
                                dropped = true;
                                break;
                            }
                        }
                    }
                    if dropped {
                        active_bridge = None;
                        if let Some(mut srv) = active_local_server.take() {
                            srv.shutdown();
                        }
                        let _ = scene_tx.send(RenderSceneUpdate::DisconnectedToMenu(
                            "DISCONNECTED FROM SERVER".into(),
                        ));
                    }
                }

                // Drain actions from the window
                loop {
                    match action_rx.try_recv() {
                        Ok(ClientWindowAction::SaveOptions(opts)) => {
                            active_options = (*opts).clone();
                            save_options(&cfg.game_dir, &opts);
                            if let Some(live) = &active_bridge {
                                let _ = live.action_tx.send(ClientWindowAction::SaveOptions(opts));
                            }
                        }
                        Ok(ClientWindowAction::SaveServerList(servers)) => {
                            save_servers(&cfg.game_dir, &servers);
                        }
                        Ok(ClientWindowAction::PingServerList(targets)) => {
                            spawn_async_server_pings(scene_tx.clone(), targets);
                        }
                        Ok(ClientWindowAction::DeleteSingleplayerWorld { folder_name }) => {
                            let _ = delete_singleplayer_world(&worlds_dir, &folder_name);
                            let worlds = scan_singleplayer_worlds(&worlds_dir);
                            let _ = scene_tx.send(RenderSceneUpdate::MenuWorldsUpdated(worlds));
                        }
                        Ok(ClientWindowAction::DisconnectToMenu) => {
                            if let Some(live) = active_bridge.take() {
                                let _ = live.action_tx.send(ClientWindowAction::DisconnectToMenu);
                                drop(live);
                            }
                            if let Some(mut srv) = active_local_server.take() {
                                srv.shutdown();
                            }
                        }
                        Ok(ClientWindowAction::CreateAndLaunchWorld {
                            name,
                            seed,
                            gamemode,
                            difficulty,
                        }) => {
                            match create_singleplayer_world(
                                &worlds_dir,
                                &name,
                                &seed,
                                &gamemode,
                                &difficulty,
                            ) {
                                Ok(world) => {
                                    let worlds = scan_singleplayer_worlds(&worlds_dir);
                                    let _ =
                                        scene_tx.send(RenderSceneUpdate::MenuWorldsUpdated(worlds));
                                    launch_singleplayer_session(
                                        &cfg,
                                        &worlds_dir,
                                        &world,
                                        &active_options,
                                        &scene_tx,
                                        &mut active_local_server,
                                        &mut active_bridge,
                                    )
                                    .await;
                                }
                                Err(e) => {
                                    let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(
                                        format!("CREATE WORLD FAILED: {e}"),
                                    ));
                                }
                            }
                        }
                        Ok(ClientWindowAction::LaunchSingleplayer { world }) => {
                            launch_singleplayer_session(
                                &cfg,
                                &worlds_dir,
                                &world,
                                &active_options,
                                &scene_tx,
                                &mut active_local_server,
                                &mut active_bridge,
                            )
                            .await;
                        }
                        Ok(ClientWindowAction::ConnectMultiplayer { address }) => {
                            if let Some(mut srv) = active_local_server.take() {
                                srv.shutdown();
                            }
                            active_bridge = None;
                            connect_and_enter_world(
                                &cfg,
                                &address,
                                &address,
                                &active_options,
                                &scene_tx,
                                &mut active_bridge,
                            )
                            .await;
                        }
                        Ok(other) => {
                            if let Some(live) = &active_bridge {
                                let _ = live.action_tx.send(other);
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            if let Some(mut srv) = active_local_server.take() {
                                srv.shutdown();
                            }
                            return;
                        }
                    }
                }
            }
        });
    });

    LiveRenderBridge {
        scene_rx,
        action_tx,
    }
}

async fn launch_singleplayer_session(
    cfg: &MenuSupervisorConfig,
    worlds_dir: &std::path::Path,
    world: &ground_ui::SingleplayerWorldEntry,
    active_options: &ClientOptions,
    scene_tx: &mpsc::Sender<RenderSceneUpdate>,
    active_local_server: &mut Option<LocalServerProcess>,
    active_bridge: &mut Option<LiveRenderBridge>,
) {
    if let Some(mut prev) = active_local_server.take() {
        prev.shutdown();
    }
    *active_bridge = None;

    let Some(server_bin) = &cfg.server_bin else {
        let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(
            "NO LOCAL SOLARA-SKY BINARY FOUND (PASS --SERVER-BIN)".into(),
        ));
        return;
    };

    let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionStatus(format!(
        "STARTING LOCAL SERVER FOR '{}'...",
        world.display_name
    )));
    let world_path = worlds_dir.join(&world.folder_name);
    match LocalServerProcess::spawn(server_bin, &world_path, world) {
        Ok(proc_handle) => {
            let addr = format!("127.0.0.1:{}", proc_handle.port);
            *active_local_server = Some(proc_handle);
            let label = format!("SINGLEPLAYER ({})", world.display_name);
            connect_and_enter_world(cfg, &addr, &label, active_options, scene_tx, active_bridge)
                .await;
            if active_bridge.is_none()
                && let Some(mut srv) = active_local_server.take()
            {
                srv.shutdown();
            }
        }
        Err(e) => {
            let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
                "LOCAL SERVER FAILED: {e}"
            )));
        }
    }
}

async fn connect_and_enter_world(
    cfg: &MenuSupervisorConfig,
    address: &str,
    server_label: &str,
    active_options: &ClientOptions,
    scene_tx: &mpsc::Sender<RenderSceneUpdate>,
    active_bridge: &mut Option<LiveRenderBridge>,
) {
    let Ok((host, port)) = parse_host_port(address) else {
        let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
            "INVALID ADDRESS: {address}"
        )));
        return;
    };
    let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionStatus(format!(
        "LOGGING IN TO {host}:{port}..."
    )));
    let (mut conn, finished) = match login_with_cfg(host, port, cfg).await {
        Ok(pair) => pair,
        Err(e) => {
            let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
                "LOGIN FAILED: {e}"
            )));
            return;
        }
    };
    let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionStatus(
        "SYNCHRONIZING REGISTRIES & CHUNKS...".into(),
    ));
    let rd = active_options.render_distance.clamp(2, 16);
    if let Err(e) = complete_configuration(&mut conn, rd).await {
        let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
            "CONFIG FAILED: {e}"
        )));
        return;
    }
    let bootstrap = match bootstrap_play_session(&mut conn).await {
        Ok(b) => b,
        Err(e) => {
            let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
                "WORLD BOOTSTRAP FAILED: {e}"
            )));
            return;
        }
    };

    let raw_packets = bootstrap.raw_chunk_packets;
    let models_for_boot = cfg.model_registry.clone();
    let decoded_columns = match tokio::task::spawn_blocking(move || {
        decode_and_mesh_chunks_parallel_with_models(
            &raw_packets,
            OVERWORLD_SECTIONS,
            &models_for_boot,
        )
    })
    .await
    {
        Ok(Ok(cols)) => cols,
        Ok(Err(e)) => {
            let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
                "CHUNK DECODE FAILED: {e}"
            )));
            return;
        }
        Err(e) => {
            let _ = scene_tx.send(RenderSceneUpdate::MenuConnectionError(format!(
                "WORKER JOIN FAILED: {e}"
            )));
            return;
        }
    };

    let mut world_map = ClientWorldMap::new();
    let mut chunk_meshes: HashMap<ChunkPos, Vec<WorldSectionMesh>> = HashMap::new();
    let mut world_sections = Vec::new();
    for col in decoded_columns {
        let mut col_ws = Vec::new();
        for (sec_idx, mesh) in col.meshes.into_iter().enumerate() {
            if !mesh.is_empty() {
                let world_y = OVERWORLD_MIN_Y + (sec_idx as i32) * 16;
                let wsm = WorldSectionMesh {
                    origin: Vec3::new(
                        (col.pos.x * 16) as f32,
                        world_y as f32,
                        (col.pos.z * 16) as f32,
                    ),
                    mesh,
                };
                col_ws.push(wsm.clone());
                world_sections.push(wsm);
            }
        }
        chunk_meshes.insert(col.pos, col_ws);
        world_map.insert_chunk(col.pos, col.sections);
    }

    let initial_entities: Vec<RemoteEntityVisual> = bootstrap
        .initial_entities
        .iter()
        .map(|e| {
            let mut vis = RemoteEntityVisual {
                entity_id: e.entity_id,
                entity_type: e.entity_type.max(0) as u32,
                feet_pos: Vec3::new(
                    e.position[0] as f32,
                    e.position[1] as f32,
                    e.position[2] as f32,
                ),
                yaw_deg: e.yaw_deg,
                sneaking: false,
                ..Default::default()
            };
            for (meid, meta) in &bootstrap.initial_entity_metadata {
                if *meid == e.entity_id {
                    apply_entity_metadata_to_visual(&mut vis, meta);
                }
            }
            vis
        })
        .collect();

    let chunk_count = world_map.chunk_count();
    let cam = VoxelCamera {
        position: Vec3::new(
            bootstrap.spawn.position[0] as f32,
            bootstrap.spawn.position[1] as f32 + 1.62,
            bootstrap.spawn.position[2] as f32,
        ),
        yaw_rad: bootstrap.spawn.yaw_deg.to_radians(),
        pitch_rad: -0.20,
        fov_y_rad: active_options.fov_deg.to_radians(),
        ..Default::default()
    };

    let live = spawn_live_network_bridge(
        conn,
        LiveBridgeInit {
            world_map,
            chunk_meshes,
            model_registry: cfg.model_registry.clone(),
            initial_entities: initial_entities.clone(),
            initial_players: bootstrap.initial_players.clone(),
            initial_inventory: bootstrap.initial_inventory,
            initial_entity_links: bootstrap.initial_entity_links.clone(),
            initial_passengers: bootstrap.initial_passengers.clone(),
            local_entity_id: bootstrap.join_info.entity_id,
            local_uuid: finished.uuid,
            spawn_feet: bootstrap.spawn.position,
            assets_dir: cfg.assets_dir.clone(),
            game_dir: cfg.game_dir.clone(),
            initial_options: active_options.clone(),
        },
    );
    *active_bridge = Some(live);
    let _ = scene_tx.send(RenderSceneUpdate::EnterWorld(Box::new(EnterWorldPayload {
        camera: cam,
        sections: world_sections,
        entities: initial_entities,
        initial_health: bootstrap.initial_health,
        initial_day_time: bootstrap.initial_day_time,
        initial_inventory: bootstrap.initial_inventory,
        initial_inventory_damage: bootstrap.initial_inventory_damage,
        initial_xp: bootstrap.initial_xp,
        initial_survival: bootstrap.join_info.game_mode == 0,
        initial_chunks: chunk_count,
        server_label: server_label.to_string(),
    })));
}
