//! Client-side Configuration and Play state handlers for Minecraft 26.3 (protocol 777).

use crate::MINECRAFT_VERSION;
use crate::buf::{PacketReader, PacketWriter};
use crate::client::ClientConnection;
use crate::error::{ProtocolError, ProtocolResult};
use crate::generated_packets;
use crate::nbt::read_network_nbt;
use crate::packets::ProfileProperty;
use uuid::Uuid;

/// Official `minecraft:player` protocol ID in `minecraft:entity_type` for MC 26.3 (`777`).
pub const ENTITY_TYPE_PLAYER: i32 = 159;

#[derive(Debug, Clone, Default)]
pub struct ConfigurationSummary {
    pub registries_received: usize,
    pub registry_entries_received: usize,
    pub tag_groups_received: usize,
}

fn encode_client_information(view_distance: u8) -> Vec<u8> {
    let mut w = PacketWriter::new();
    w.write_string("en_us"); // locale
    w.write_i8(view_distance as i8);
    w.write_varint(0); // chatVisibility = FULL
    w.write_bool(true); // chatColors
    w.write_u8(0x7F); // modelCustomisation = all skin layers
    w.write_varint(1); // mainHand = RIGHT
    w.write_bool(false); // textFilteringEnabled
    w.write_bool(true); // allowsListing
    w.write_varint(0); // particleStatus = ALL
    w.into_inner()
}

fn encode_brand_payload(brand: &str) -> Vec<u8> {
    let mut w = PacketWriter::new();
    w.write_string("minecraft:brand");
    w.write_string(brand);
    w.into_inner()
}

/// Runs the client-side `Configuration` phase until `FinishConfiguration` completes.
pub async fn complete_configuration(
    conn: &mut ClientConnection,
    view_distance: u8,
) -> ProtocolResult<ConfigurationSummary> {
    use generated_packets::configuration::{clientbound as s2c, serverbound as c2s};

    conn.send_packet(c2s::CUSTOM_PAYLOAD, &encode_brand_payload("solara-ground"))
        .await?;
    conn.send_packet(
        c2s::CLIENT_INFORMATION,
        &encode_client_information(view_distance),
    )
    .await?;

    let mut summary = ConfigurationSummary::default();

    loop {
        let (pkt_id, payload) = conn.read_packet().await?;
        match pkt_id {
            s2c::DISCONNECT => {
                let mut r = PacketReader::new(&payload);
                let tag = read_network_nbt(&mut r)?;
                return Err(ProtocolError::ServerDisconnect(format!("{tag:?}")));
            }
            s2c::KEEP_ALIVE => {
                conn.send_packet(c2s::KEEP_ALIVE, &payload).await?;
            }
            s2c::PING => {
                conn.send_packet(c2s::PONG, &payload).await?;
            }
            s2c::SELECT_KNOWN_PACKS => {
                // Advertise vanilla minecraft:core 26.3
                let mut w = PacketWriter::new();
                w.write_varint(1);
                w.write_string("minecraft");
                w.write_string("core");
                w.write_string(MINECRAFT_VERSION);
                conn.send_packet(c2s::SELECT_KNOWN_PACKS, w.as_slice())
                    .await?;
            }
            s2c::REGISTRY_DATA => {
                let mut r = PacketReader::new(&payload);
                let _reg_id = r.read_string(32767)?;
                let count = r.read_usize_bounded(65536)?;
                for _ in 0..count {
                    let _entry_id = r.read_string(32767)?;
                    if r.read_bool()? {
                        let _nbt = read_network_nbt(&mut r)?;
                    }
                }
                summary.registries_received += 1;
                summary.registry_entries_received += count;
            }
            s2c::UPDATE_TAGS => {
                let mut r = PacketReader::new(&payload);
                summary.tag_groups_received = r.read_usize_bounded(1024)?;
            }
            s2c::FINISH_CONFIGURATION => {
                conn.send_packet(c2s::FINISH_CONFIGURATION, &[]).await?;
                return Ok(summary);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayJoinInfo {
    pub entity_id: i32,
    pub dimension_name: String,
    pub view_distance: i32,
    pub game_mode: u8,
    pub sea_level: i32,
    pub online_mode: bool,
}

impl PlayJoinInfo {
    pub fn decode(r: &mut PacketReader<'_>) -> ProtocolResult<Self> {
        let entity_id = r.read_i32()?;
        let _hardcore = r.read_bool()?;
        let dim_count = r.read_usize_bounded(256)?;
        for _ in 0..dim_count {
            let _ = r.read_string(32767)?;
        }
        let _max_players = r.read_varint()?;
        let view_distance = r.read_varint()?;
        let _sim_distance = r.read_varint()?;
        let _reduced_debug = r.read_bool()?;
        let _show_death = r.read_bool()?;
        let _limited_crafting = r.read_bool()?;

        // CommonPlayerSpawnInfo
        let _dim_type_id = r.read_varint()?;
        let dimension_name = r.read_string(32767)?;
        let _seed = r.read_i64()?;
        let game_mode = r.read_u8()?;
        let _prev_game_mode = r.read_i8()?;
        let _is_debug = r.read_bool()?;
        let _is_flat = r.read_bool()?;
        if r.read_bool()? {
            let _death_dim = r.read_string(32767)?;
            let _death_pos = r.read_block_pos()?;
        }
        let _portal_cooldown = r.read_varint()?;
        let sea_level = r.read_varint()?;
        let online_mode = r.read_bool()?;
        let _enforces_secure = r.read_bool()?;

        Ok(Self {
            entity_id,
            dimension_name,
            view_distance,
            game_mode,
            sea_level,
            online_mode,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PlayerSpawnTransform {
    pub teleport_id: i32,
    pub position: [f64; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

impl PlayerSpawnTransform {
    pub fn decode(r: &mut PacketReader<'_>) -> ProtocolResult<Self> {
        let teleport_id = r.read_varint()?;
        let x = r.read_f64()?;
        let y = r.read_f64()?;
        let z = r.read_f64()?;
        let _dx = r.read_f64()?;
        let _dy = r.read_f64()?;
        let _dz = r.read_f64()?;
        let yaw_deg = r.read_f32()?;
        let pitch_deg = r.read_f32()?;
        let _relatives = r.read_i32()?;
        Ok(Self {
            teleport_id,
            position: [x, y, z],
            yaw_deg,
            pitch_deg,
        })
    }

    pub fn encode_accept(&self) -> Vec<u8> {
        let mut w = PacketWriter::with_capacity(36);
        w.write_varint(self.teleport_id);
        w.write_f64(self.position[0]);
        w.write_f64(self.position[1]);
        w.write_f64(self.position[2]);
        w.write_f32(self.yaw_deg);
        w.write_f32(self.pitch_deg);
        w.into_inner()
    }
}

#[derive(Debug, Clone)]
pub struct RemotePlayerInfo {
    pub uuid: Uuid,
    pub username: Option<String>,
    pub properties: Vec<ProfileProperty>,
    pub game_mode: Option<u8>,
    pub latency_ms: Option<i32>,
}

/// Vanilla `SoundSource` category ordinals in MC `26.3` (`777`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundSource {
    Master = 0,
    Music = 1,
    Records = 2,
    Weather = 3,
    Blocks = 4,
    Hostile = 5,
    Neutral = 6,
    Players = 7,
    Ambient = 8,
    Voice = 9,
    Ui = 10,
}

impl SoundSource {
    pub fn from_varint(v: i32) -> Self {
        match v {
            0 => Self::Master,
            1 => Self::Music,
            2 => Self::Records,
            3 => Self::Weather,
            4 => Self::Blocks,
            5 => Self::Hostile,
            6 => Self::Neutral,
            7 => Self::Players,
            8 => Self::Ambient,
            9 => Self::Voice,
            10 => Self::Ui,
            _ => Self::Master,
        }
    }
}

/// Decoded `Holder<SoundEvent>` wire value in MC `26.3` (`777`).
#[derive(Debug, Clone, PartialEq)]
pub enum SoundHolder {
    RegistryId(u32),
    DirectLocation {
        location: String,
        fixed_range: Option<f32>,
    },
}

pub fn decode_sound_holder(r: &mut PacketReader<'_>) -> ProtocolResult<SoundHolder> {
    let tag = r.read_varint()?;
    if tag > 0 {
        return Ok(SoundHolder::RegistryId((tag - 1) as u32));
    }
    if tag < 0 {
        return Err(ProtocolError::NegativeLength(tag));
    }
    let location = r.read_string(32767)?;
    let fixed_range = if r.read_bool()? {
        Some(r.read_f32()?)
    } else {
        None
    };
    Ok(SoundHolder::DirectLocation {
        location,
        fixed_range,
    })
}

pub fn decode_sound_packet(
    r: &mut PacketReader<'_>,
) -> ProtocolResult<(SoundHolder, SoundSource, [f64; 3], f32, f32, i64)> {
    let sound = decode_sound_holder(r)?;
    let source = SoundSource::from_varint(r.read_varint()?);
    let pos = [
        f64::from(r.read_i32()?) / 8.0,
        f64::from(r.read_i32()?) / 8.0,
        f64::from(r.read_i32()?) / 8.0,
    ];
    let volume = r.read_f32()?;
    let pitch = r.read_f32()?;
    let seed = r.read_i64()?;
    Ok((sound, source, pos, volume, pitch, seed))
}

pub fn decode_sound_entity_packet(
    r: &mut PacketReader<'_>,
) -> ProtocolResult<(SoundHolder, SoundSource, i32, f32, f32, i64)> {
    let sound = decode_sound_holder(r)?;
    let source = SoundSource::from_varint(r.read_varint()?);
    let entity_id = r.read_varint()?;
    let volume = r.read_f32()?;
    let pitch = r.read_f32()?;
    let seed = r.read_i64()?;
    Ok((sound, source, entity_id, volume, pitch, seed))
}

#[derive(Debug, Clone, Copy)]
pub struct RemoteEntitySpawn {
    pub entity_id: i32,
    pub uuid: Uuid,
    pub entity_type: i32,
    pub position: [f64; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RemoteEntityTeleport {
    pub entity_id: i32,
    pub position: [f64; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub on_ground: bool,
}

fn skip_lp_vec3(r: &mut PacketReader<'_>) -> ProtocolResult<()> {
    let b0 = r.read_u8()?;
    if b0 == 0 {
        return Ok(());
    }
    let _b1 = r.read_u8()?;
    let _b2 = r.read_i32()?;
    if (b0 & 0x04) != 0 {
        let _scale = r.read_varlong()?;
    }
    Ok(())
}

#[inline]
fn angle_byte_to_deg(b: i8) -> f32 {
    (f32::from(b as u8) * 360.0) / 256.0
}

pub fn decode_player_info_update(
    r: &mut PacketReader<'_>,
) -> ProtocolResult<Vec<RemotePlayerInfo>> {
    let actions = r.read_u8()?;
    let count = r.read_usize_bounded(4096)?;
    let mut out = Vec::with_capacity(count);

    for _ in 0..count {
        let uuid = r.read_uuid()?;
        let mut username = None;
        let mut properties = Vec::new();
        let mut game_mode = None;
        let mut latency_ms = None;

        // Bit 0: ADD_PLAYER
        if (actions & 0x01) != 0 {
            username = Some(r.read_string(16)?);
            let prop_count = r.read_usize_bounded(64)?;
            for _ in 0..prop_count {
                let name = r.read_string(64)?;
                let value = r.read_string(32767)?;
                let signature = if r.read_bool()? {
                    Some(r.read_string(1024)?)
                } else {
                    None
                };
                properties.push(ProfileProperty {
                    name,
                    value,
                    signature,
                });
            }
        }
        // Bit 1: INITIALIZE_CHAT
        if (actions & 0x02) != 0 && r.read_bool()? {
            let _chat_session_id = r.read_uuid()?;
            let _expires_at = r.read_i64()?;
            let _pub_key = r.read_byte_array(512)?;
            let _key_sig = r.read_byte_array(4096)?;
        }
        // Bit 2: UPDATE_GAME_MODE
        if (actions & 0x04) != 0 {
            game_mode = Some(r.read_varint()? as u8);
        }
        // Bit 3: UPDATE_LISTED
        if (actions & 0x08) != 0 {
            let _listed = r.read_bool()?;
        }
        // Bit 4: UPDATE_LATENCY
        if (actions & 0x10) != 0 {
            latency_ms = Some(r.read_varint()?);
        }
        // Bit 5: UPDATE_DISPLAY_NAME
        if (actions & 0x20) != 0 && r.read_bool()? {
            let _display_nbt = read_network_nbt(r)?;
        }
        // Bit 6: UPDATE_LIST_ORDER
        if (actions & 0x40) != 0 {
            let _order = r.read_varint()?;
        }
        // Bit 7: UPDATE_HAT
        if (actions & 0x80) != 0 {
            let _hat = r.read_bool()?;
        }

        out.push(RemotePlayerInfo {
            uuid,
            username,
            properties,
            game_mode,
            latency_ms,
        });
    }
    Ok(out)
}

pub fn decode_player_info_remove(r: &mut PacketReader<'_>) -> ProtocolResult<Vec<Uuid>> {
    let count = r.read_usize_bounded(4096)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(r.read_uuid()?);
    }
    Ok(out)
}

pub fn decode_add_entity(r: &mut PacketReader<'_>) -> ProtocolResult<RemoteEntitySpawn> {
    let entity_id = r.read_varint()?;
    let uuid = r.read_uuid()?;
    let entity_type = r.read_varint()?;
    let x = r.read_f64()?;
    let y = r.read_f64()?;
    let z = r.read_f64()?;
    let (pitch_deg, yaw_deg) = if r.remaining() >= 3 {
        skip_lp_vec3(r)?;
        let pitch = angle_byte_to_deg(r.read_i8()?);
        let yaw = angle_byte_to_deg(r.read_i8()?);
        (pitch, yaw)
    } else {
        (0.0, 0.0)
    };
    Ok(RemoteEntitySpawn {
        entity_id,
        uuid,
        entity_type,
        position: [x, y, z],
        yaw_deg,
        pitch_deg,
    })
}

pub fn decode_teleport_entity(r: &mut PacketReader<'_>) -> ProtocolResult<RemoteEntityTeleport> {
    let entity_id = r.read_varint()?;
    let x = r.read_f64()?;
    let y = r.read_f64()?;
    let z = r.read_f64()?;
    let _dx = r.read_f64()?;
    let _dy = r.read_f64()?;
    let _dz = r.read_f64()?;
    let yaw_deg = r.read_f32()?;
    let pitch_deg = r.read_f32()?;
    let _relatives = r.read_i32()?;
    let on_ground = r.read_bool()?;
    Ok(RemoteEntityTeleport {
        entity_id,
        position: [x, y, z],
        yaw_deg,
        pitch_deg,
        on_ground,
    })
}

pub fn decode_remove_entities(r: &mut PacketReader<'_>) -> ProtocolResult<Vec<i32>> {
    let count = r.read_usize_bounded(4096)?;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(r.read_varint()?);
    }
    Ok(ids)
}

/// Encodes `ServerboundMovePlayerPacket.PosRot` (`x, y, z, yaw, pitch, flags`).
pub fn encode_move_player_pos_rot(
    pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    on_ground: bool,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(33);
    w.write_f64(pos[0]);
    w.write_f64(pos[1]);
    w.write_f64(pos[2]);
    w.write_f32(yaw_deg);
    w.write_f32(pitch_deg);
    w.write_u8(u8::from(on_ground));
    w.into_inner()
}

/// Encodes `ServerboundSetCarriedItemPacket` (`slot` in `0..=8`).
pub fn encode_set_carried_item(slot: u16) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(2);
    w.write_u16(slot);
    w.into_inner()
}

/// Official MC `26.3` `Registries.DATA_COMPONENT_TYPE` protocol IDs.
pub const DATA_COMPONENT_MAX_DAMAGE_ID: i32 = 2;
pub const DATA_COMPONENT_DAMAGE_ID: i32 = 3;
pub const DATA_COMPONENT_CUSTOM_NAME_ID: i32 = 6;
pub const DATA_COMPONENT_ENCHANTMENTS_ID: i32 = 13;
pub const DATA_COMPONENT_REPAIR_COST_ID: i32 = 19;
pub const DATA_COMPONENT_GLINT_OVERRIDE_ID: i32 = 21;
pub const DATA_COMPONENT_STORED_ENCHANTMENTS_ID: i32 = 45;
pub const DATA_COMPONENT_POTION_CONTENTS_ID: i32 = 53;

/// Rich decoded MC `26.3` `ItemStack` carrying damage, enchantments, repair cost, potion contents, glint & custom name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecodedItemStack {
    pub item_id: u32,
    pub count: u8,
    pub damage: u16,
    pub repair_cost: u8,
    pub potion_id: Option<u8>,
    pub custom_potion_color: Option<i32>,
    pub enchantments: Vec<(u8, u8)>,
    pub glint_override: Option<bool>,
    pub custom_name: Option<String>,
}

impl DecodedItemStack {
    #[inline]
    pub fn has_glint(&self) -> bool {
        if let Some(ov) = self.glint_override {
            return ov;
        }
        !self.enchantments.is_empty() || self.potion_id.is_some_and(|pid| pid >= 4)
    }
}

/// Decoded partial `SET_ENTITY_DATA` (`0x65`) update covering player pose/air/fire/effects,
/// AgeableMob baby flag, Sheep sheared bit, ExperienceOrb XP value, AreaEffectCloud, and Arrow colors.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EntityMetadataUpdate {
    pub has_shared_flags: bool,
    pub on_fire: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub invisible: bool,
    pub glowing: bool,
    pub air_supply: Option<i32>,
    pub is_baby: Option<bool>,
    pub sheared: Option<bool>,
    pub xp_value: Option<i32>,
    pub cloud_radius: Option<f32>,
    pub cloud_waiting: Option<bool>,
    pub cloud_color: Option<i32>,
    pub arrow_effect_color: Option<i32>,
    pub item_potion: Option<(u32, Option<u8>)>,
    pub paddle_left: Option<bool>,
    pub paddle_right: Option<bool>,
    pub fishing_biting: Option<bool>,
    pub hooked_entity_id: Option<i32>,
    pub horse_tamed: Option<bool>,
    pub horse_variant: Option<i32>,
    pub horse_has_chest: Option<bool>,
}

/// Bitfield flags for MC `26.3` `ServerboundPlayerInputPacket` (`c2s::PLAYER_INPUT = 0x2B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerInputFlags {
    pub raw: u8,
}

impl PlayerInputFlags {
    pub const FORWARD: u8 = 0x01;
    pub const BACKWARD: u8 = 0x02;
    pub const LEFT: u8 = 0x04;
    pub const RIGHT: u8 = 0x08;
    pub const JUMP: u8 = 0x10;
    pub const SHIFT: u8 = 0x20;
    pub const SPRINT: u8 = 0x40;

    #[inline]
    pub const fn from_movement(
        forward: bool,
        backward: bool,
        left: bool,
        right: bool,
        jump: bool,
        sneak: bool,
        sprint: bool,
    ) -> Self {
        let mut raw = 0u8;
        if forward {
            raw |= Self::FORWARD;
        }
        if backward {
            raw |= Self::BACKWARD;
        }
        if left {
            raw |= Self::LEFT;
        }
        if right {
            raw |= Self::RIGHT;
        }
        if jump {
            raw |= Self::JUMP;
        }
        if sneak {
            raw |= Self::SHIFT;
        }
        if sprint && !sneak {
            raw |= Self::SPRINT;
        }
        Self { raw }
    }

    #[inline]
    pub const fn sneaking(self) -> bool {
        (self.raw & Self::SHIFT) != 0
    }

    #[inline]
    pub const fn sprinting(self) -> bool {
        (self.raw & Self::SPRINT) != 0
    }
}

/// Encodes MC `26.3` `ServerboundContainerButtonClickPacket` (`c2s::CONTAINER_BUTTON_CLICK = 0x11`).
pub fn encode_container_button_click(container_id: i32, button_id: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(10);
    w.write_varint(container_id);
    w.write_varint(button_id);
    w.into_inner()
}

/// MC `26.3` `ServerboundPlayerCommandPacket.Action` ordinal constants (`c2s::PLAYER_COMMAND = 0x2A`).
pub mod player_command_action {
    pub const STOP_SLEEPING: i32 = 2;
    pub const START_RIDING_JUMP: i32 = 3;
    pub const STOP_RIDING_JUMP: i32 = 4;
    pub const OPEN_INVENTORY: i32 = 5;
}

/// Encodes MC `26.3` `ServerboundMoveVehiclePacket` (`c2s::MOVE_VEHICLE = 0x22`).
pub fn encode_move_vehicle(pos: [f64; 3], y_rot: f32, x_rot: f32, on_ground: bool) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(36);
    w.write_f64(pos[0]);
    w.write_f64(pos[1]);
    w.write_f64(pos[2]);
    w.write_f32(y_rot);
    w.write_f32(x_rot);
    w.write_bool(on_ground);
    w.into_inner()
}

/// Encodes MC `26.3` `ServerboundPaddleBoatPacket` (`c2s::PADDLE_BOAT = 0x23`).
pub fn encode_paddle_boat(left: bool, right: bool) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(2);
    w.write_bool(left);
    w.write_bool(right);
    w.into_inner()
}

/// Encodes MC `26.3` `ServerboundPlayerCommandPacket` (`c2s::PLAYER_COMMAND = 0x2A`).
pub fn encode_player_command(entity_id: i32, action: i32, data: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(15);
    w.write_varint(entity_id);
    w.write_varint(action);
    w.write_varint(data);
    w.into_inner()
}

/// Encodes MC `26.3` `ServerboundRenameItemPacket` (`c2s::RENAME_ITEM = 0x31`).
pub fn encode_rename_item(name: &str) -> Vec<u8> {
    let clipped: String = name.chars().take(50).collect();
    let mut w = PacketWriter::with_capacity(4 + clipped.len());
    w.write_string(&clipped);
    w.into_inner()
}

/// Encodes MC `26.3` `ServerboundInteractPacket` (`c2s::INTERACT = 0x1A`):
/// `(entityId: VarInt, hand: VarInt, location: LpVec3::ZERO(0x00), usingSecondaryAction: bool)`.
pub fn encode_interact_entity(entity_id: i32, hand: i32, using_secondary_action: bool) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(10);
    w.write_varint(entity_id);
    w.write_varint(hand);
    w.write_u8(0); // Vec3.LP_STREAM_CODEC ZERO
    w.write_bool(using_secondary_action);
    w.into_inner()
}

/// Encodes `ServerboundContainerClosePacket` (`c2s::CONTAINER_CLOSE = 0x13`).
pub fn encode_container_close(container_id: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(5);
    w.write_varint(container_id);
    w.into_inner()
}

fn write_hashed_stack(w: &mut PacketWriter, item_id: u32, count: u8) {
    if item_id == 0 || count == 0 {
        w.write_bool(false);
    } else {
        w.write_bool(true);
        w.write_varint(item_id as i32);
        w.write_varint(i32::from(count));
        w.write_varint(0); // addedComponents len
        w.write_varint(0); // removedComponents len
    }
}

/// Encodes MC `26.3` `ServerboundContainerClickPacket` (`c2s::CONTAINER_CLICK = 0x12`).
pub fn encode_container_click(
    container_id: i32,
    state_id: i32,
    slot_num: i16,
    button_num: i8,
    mode: i32,
    carried: (u32, u8),
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(28);
    w.write_varint(container_id);
    w.write_varint(state_id);
    w.write_i16(slot_num);
    w.write_i8(button_num);
    w.write_varint(mode);
    w.write_varint(0); // changedSlots map len = 0
    write_hashed_stack(&mut w, carried.0, carried.1);
    w.into_inner()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecipeBookSettings {
    pub crafting_open: bool,
    pub crafting_filtering: bool,
    pub furnace_open: bool,
    pub furnace_filtering: bool,
    pub blast_furnace_open: bool,
    pub blast_furnace_filtering: bool,
    pub smoker_open: bool,
    pub smoker_filtering: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireSlotDisplay {
    Empty,
    AnyFuel,
    Item(u32),
    ItemStack(u32, u8),
    Tag(String),
    Composite(Vec<WireSlotDisplay>),
}

impl WireSlotDisplay {
    /// Extracts representative item IDs for UI display and crafting-ingredient matching.
    pub fn item_ids(&self) -> Vec<u32> {
        match self {
            WireSlotDisplay::Empty | WireSlotDisplay::AnyFuel | WireSlotDisplay::Tag(_) => {
                Vec::new()
            }
            WireSlotDisplay::Item(id) | WireSlotDisplay::ItemStack(id, _) => vec![*id],
            WireSlotDisplay::Composite(list) => list.iter().flat_map(|s| s.item_ids()).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum WireRecipeDisplay {
    CraftingShapeless {
        ingredients: Vec<WireSlotDisplay>,
        result: WireSlotDisplay,
    },
    CraftingShaped {
        width: u8,
        height: u8,
        ingredients: Vec<WireSlotDisplay>,
        result: WireSlotDisplay,
    },
    Furnace {
        ingredient: WireSlotDisplay,
        result: WireSlotDisplay,
        duration: i32,
        experience: f32,
    },
    Other,
}

#[derive(Debug, Clone)]
pub struct WireRecipeBookEntry {
    pub id: u32,
    pub display: WireRecipeDisplay,
    pub group: Option<u32>,
    pub category_id: u32,
    pub flags: u8,
}

/// Encodes `ServerboundPlaceRecipePacket` (`c2s::PLACE_RECIPE = 0x27`).
pub fn encode_place_recipe(container_id: i32, recipe_id: u32, use_max_items: bool) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(12);
    w.write_varint(container_id);
    w.write_varint(recipe_id as i32);
    w.write_bool(use_max_items);
    w.into_inner()
}

/// Encodes `ServerboundRecipeBookChangeSettingsPacket` (`c2s::RECIPE_BOOK_CHANGE_SETTINGS = 0x2F`).
pub fn encode_recipe_book_change_settings(
    book_type: u8,
    is_open: bool,
    is_filtering: bool,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(6);
    w.write_varint(book_type as i32);
    w.write_bool(is_open);
    w.write_bool(is_filtering);
    w.into_inner()
}

/// Encodes `ServerboundRecipeBookSeenRecipePacket` (`c2s::RECIPE_BOOK_SEEN_RECIPE = 0x30`).
pub fn encode_recipe_book_seen_recipe(recipe_id: u32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(6);
    w.write_varint(recipe_id as i32);
    w.into_inner()
}

fn read_slot_display(r: &mut PacketReader<'_>) -> ProtocolResult<WireSlotDisplay> {
    let kind = r.read_varint()?;
    match kind {
        0 => Ok(WireSlotDisplay::Empty),
        1 => Ok(WireSlotDisplay::AnyFuel),
        2 => {
            let _ = read_slot_display(r)?;
            Ok(WireSlotDisplay::Empty)
        }
        3 => {
            let src = read_slot_display(r)?;
            let _comp = r.read_varint()?;
            Ok(src)
        }
        4 => Ok(WireSlotDisplay::Item(r.read_varint()?.max(0) as u32)),
        5 => {
            let (id, cnt, _dmg) = read_optional_item_stack(r)?;
            Ok(WireSlotDisplay::ItemStack(id, cnt))
        }
        6 => Ok(WireSlotDisplay::Tag(r.read_string(256)?)),
        7 => {
            let _ = read_slot_display(r)?;
            let _ = read_slot_display(r)?;
            Ok(WireSlotDisplay::Empty)
        }
        8 => {
            let _ = read_slot_display(r)?;
            let _ = read_slot_display(r)?;
            let _ = read_slot_display(r)?;
            Ok(WireSlotDisplay::Empty)
        }
        9 => {
            let input = read_slot_display(r)?;
            let _rem = read_slot_display(r)?;
            Ok(input)
        }
        10 => {
            let len = r.read_varint()?.clamp(0, 256) as usize;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_slot_display(r)?);
            }
            Ok(WireSlotDisplay::Composite(items))
        }
        _ => Ok(WireSlotDisplay::Empty),
    }
}

fn read_recipe_display(r: &mut PacketReader<'_>) -> ProtocolResult<WireRecipeDisplay> {
    let kind = r.read_varint()?;
    match kind {
        0 => {
            let len = r.read_varint()?.clamp(0, 64) as usize;
            let mut ingredients = Vec::with_capacity(len);
            for _ in 0..len {
                ingredients.push(read_slot_display(r)?);
            }
            let result = read_slot_display(r)?;
            let _station = read_slot_display(r)?;
            Ok(WireRecipeDisplay::CraftingShapeless {
                ingredients,
                result,
            })
        }
        1 => {
            let width = r.read_varint()?.clamp(0, 3) as u8;
            let height = r.read_varint()?.clamp(0, 3) as u8;
            let len = r.read_varint()?.clamp(0, 16) as usize;
            let mut ingredients = Vec::with_capacity(len);
            for _ in 0..len {
                ingredients.push(read_slot_display(r)?);
            }
            let result = read_slot_display(r)?;
            let _station = read_slot_display(r)?;
            Ok(WireRecipeDisplay::CraftingShaped {
                width,
                height,
                ingredients,
                result,
            })
        }
        2 => {
            let ingredient = read_slot_display(r)?;
            let _fuel = read_slot_display(r)?;
            let result = read_slot_display(r)?;
            let _station = read_slot_display(r)?;
            let duration = r.read_varint()?;
            let experience = r.read_f32()?;
            Ok(WireRecipeDisplay::Furnace {
                ingredient,
                result,
                duration,
                experience,
            })
        }
        3 => {
            let _ing = read_slot_display(r)?;
            let _res = read_slot_display(r)?;
            let _station = read_slot_display(r)?;
            Ok(WireRecipeDisplay::Other)
        }
        4 => {
            let _t = read_slot_display(r)?;
            let _b = read_slot_display(r)?;
            let _a = read_slot_display(r)?;
            let _res = read_slot_display(r)?;
            let _st = read_slot_display(r)?;
            Ok(WireRecipeDisplay::Other)
        }
        _ => Ok(WireRecipeDisplay::Other),
    }
}

fn skip_holder_set(r: &mut PacketReader<'_>) -> ProtocolResult<()> {
    let raw = r.read_varint()?;
    if raw == 0 {
        let _tag = r.read_string(256)?;
    } else if raw > 1 {
        let count = (raw - 1) as usize;
        for _ in 0..count {
            let _id = r.read_varint()?;
        }
    }
    Ok(())
}

/// Encodes `ServerboundPlayerInputPacket` (`c2s::PLAYER_INPUT = 0x2B`, single `u8` bitfield).
pub fn encode_player_input(flags: PlayerInputFlags) -> Vec<u8> {
    vec![flags.raw]
}

/// Encodes `ServerboundPlayerActionPacket` (`START_DESTROY_BLOCK = 0`).
pub fn encode_start_destroy_block(
    block_pos: (i32, i32, i32),
    face_direction: u8,
    sequence: i32,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(16);
    w.write_varint(0); // START_DESTROY_BLOCK
    w.write_block_pos(block_pos.0, block_pos.1, block_pos.2);
    w.write_u8(face_direction);
    w.write_varint(sequence);
    w.into_inner()
}

/// Encodes `ServerboundPlayerActionPacket` (`ABORT_DESTROY_BLOCK = 1`, cancels active mining).
pub fn encode_abort_destroy_block(
    block_pos: (i32, i32, i32),
    face_direction: u8,
    sequence: i32,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(16);
    w.write_varint(1); // ABORT_DESTROY_BLOCK
    w.write_block_pos(block_pos.0, block_pos.1, block_pos.2);
    w.write_u8(face_direction);
    w.write_varint(sequence);
    w.into_inner()
}

/// Encodes `ServerboundPlayerActionPacket` (`STOP_DESTROY_BLOCK = 2`, finishes Survival block break).
pub fn encode_stop_destroy_block(
    block_pos: (i32, i32, i32),
    face_direction: u8,
    sequence: i32,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(16);
    w.write_varint(2); // STOP_DESTROY_BLOCK
    w.write_block_pos(block_pos.0, block_pos.1, block_pos.2);
    w.write_u8(face_direction);
    w.write_varint(sequence);
    w.into_inner()
}

/// Encodes `ServerboundUseItemOnPacket` (main hand block placement against `block_pos` / `face_direction`).
pub fn encode_use_item_on(
    block_pos: (i32, i32, i32),
    face_direction: i32,
    sequence: i32,
) -> Vec<u8> {
    encode_use_item_on_cursor(block_pos, face_direction, [0.5, 0.5, 0.5], sequence)
}

/// Encodes `ServerboundUseItemOnPacket` with sub-block `cursor` coordinates (`0.0..=1.0` inside `block_pos`).
pub fn encode_use_item_on_cursor(
    block_pos: (i32, i32, i32),
    face_direction: i32,
    cursor: [f32; 3],
    sequence: i32,
) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(32);
    w.write_varint(0); // InteractionHand::MAIN_HAND
    w.write_block_pos(block_pos.0, block_pos.1, block_pos.2);
    w.write_varint(face_direction);
    w.write_f32(cursor[0].clamp(0.0, 1.0));
    w.write_f32(cursor[1].clamp(0.0, 1.0));
    w.write_f32(cursor[2].clamp(0.0, 1.0));
    w.write_bool(false); // inside
    w.write_bool(false); // worldBorderHit
    w.write_varint(sequence);
    w.into_inner()
}

/// Encodes `ServerboundChatCommandPacket` (without leading `/`).
pub fn encode_chat_command(command: &str) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(4 + command.len());
    w.write_string(command.trim_start_matches('/'));
    w.into_inner()
}

/// Encodes MC `26.3` `ServerboundChatPacket` (`c2s::CHAT = 0x09`, unsigned chat message).
pub fn encode_chat_message(message: &str) -> Vec<u8> {
    let clipped: String = message.chars().take(256).collect();
    let epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let mut w = PacketWriter::with_capacity(24 + clipped.len());
    w.write_string(&clipped);
    w.write_i64(epoch_ms);
    w.write_i64(0); // salt
    w.write_bool(false); // Optional<MessageSignature> = None
    w.write_varint(0); // LastSeenMessages.Update offset
    w.write_u8(0); // fixedBitSet(20) byte 0
    w.write_u8(0); // fixedBitSet(20) byte 1
    w.write_u8(0); // fixedBitSet(20) byte 2
    w.write_u8(0); // checksum
    w.into_inner()
}

/// Encodes `ServerboundUseItemPacket` (`c2s::USE_ITEM = 0x43`, right-click held item in air).
pub fn encode_use_item_air(sequence: i32, yaw_deg: f32, pitch_deg: f32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(16);
    w.write_varint(0); // MAIN_HAND
    w.write_varint(sequence);
    w.write_f32(yaw_deg);
    w.write_f32(pitch_deg);
    w.into_inner()
}

/// Encodes `ServerboundSwingPacket` (`c2s::PUNCH = 0x2E`, main-hand arm swing).
pub fn encode_swing_arm() -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(2);
    w.write_varint(0); // MAIN_HAND
    w.into_inner()
}

/// Encodes `ServerboundAttackPacket` (`c2s::ATTACK = 0x01`, `entityId: VarInt`).
pub fn encode_attack_entity(entity_id: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(5);
    w.write_varint(entity_id);
    w.into_inner()
}

/// Encodes `ServerboundClientCommandPacket` (`PERFORM_RESPAWN = 0`).
pub fn encode_perform_respawn() -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(2);
    w.write_varint(0);
    w.into_inner()
}

/// Encodes `ServerboundCommandSuggestionPacket` (`id: VarInt, command: String`).
pub fn encode_request_command_suggestions(tx_id: i32, input: &str) -> Vec<u8> {
    let mut w = PacketWriter::with_capacity(8 + input.len());
    w.write_varint(tx_id);
    w.write_string(input);
    w.into_inner()
}

/// Decoded live Play-state server event processed during gameplay.
#[derive(Debug, Clone)]
pub enum PlayServerEvent {
    LevelChunkWithLight(Vec<u8>),
    BlockUpdate {
        pos: (i32, i32, i32),
        state_id: u32,
    },
    SystemChat {
        text: String,
        overlay: bool,
    },
    Teleport(PlayerSpawnTransform),
    BlockChangedAck(i32),
    PlayerInfoUpdate(Vec<RemotePlayerInfo>),
    PlayerInfoRemove(Vec<Uuid>),
    AddEntity(RemoteEntitySpawn),
    TeleportEntity(RemoteEntityTeleport),
    RemoveEntities(Vec<i32>),
    SetHealth {
        health: f32,
        food: i32,
        saturation: f32,
    },
    HurtAnimation {
        entity_id: i32,
        yaw_deg: f32,
    },
    Respawn,
    CommandSuggestions {
        tx_id: i32,
        start: usize,
        length: usize,
        matches: Vec<String>,
    },
    SetTime {
        game_time: i64,
        day_time: i64,
    },
    SetPlayerInventory {
        slot: usize,
        item: DecodedItemStack,
    },
    OpenScreen {
        container_id: i32,
        menu_type: i32,
        title: String,
    },
    ContainerSetContent {
        container_id: i32,
        state_id: i32,
        items: Vec<DecodedItemStack>,
        carried: DecodedItemStack,
    },
    ContainerSetSlot {
        container_id: i32,
        state_id: i32,
        slot: i16,
        item: DecodedItemStack,
    },
    ContainerSetData {
        container_id: i32,
        id: i16,
        value: i16,
    },
    ContainerClose(i32),
    RecipeBookSettings(RecipeBookSettings),
    RecipeBookAdd {
        entries: Vec<WireRecipeBookEntry>,
        replace: bool,
    },
    RecipeBookRemove(Vec<u32>),
    PlaceGhostRecipe {
        container_id: i32,
        display: WireRecipeDisplay,
    },
    BlockDestruction {
        breaker_id: i32,
        pos: (i32, i32, i32),
        progress: u8,
    },
    EntityPoseFlags {
        entity_id: i32,
        on_fire: bool,
        sneaking: bool,
        sprinting: bool,
        invisible: bool,
        glowing: bool,
        air_supply: Option<i32>,
        is_baby: Option<bool>,
        sheared: Option<bool>,
        xp_value: Option<i32>,
        cloud_radius: Option<f32>,
        cloud_color: Option<u32>,
        arrow_effect_color: Option<i32>,
        item_potion: Option<u8>,
        paddle_left: Option<bool>,
        paddle_right: Option<bool>,
        fishing_biting: Option<bool>,
        hooked_entity_id: Option<i32>,
        horse_tamed: Option<bool>,
        horse_variant: Option<i32>,
        horse_has_chest: Option<bool>,
    },
    MountScreenOpen {
        container_id: i32,
        columns: i32,
        entity_id: i32,
    },
    MoveVehicle {
        pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
    },
    SetEntityLink {
        entity_id: i32,
        holder_entity_id: i32,
    },
    SetEquipment {
        entity_id: i32,
        slots: Vec<(u8, DecodedItemStack)>,
    },
    SetPassengers {
        vehicle_id: i32,
        passengers: Vec<i32>,
    },
    EntityEvent {
        entity_id: i32,
        status: i8,
    },
    TakeItemEntity {
        item_entity_id: i32,
        collector_entity_id: i32,
        amount: u8,
    },
    Animate {
        entity_id: i32,
        action: u8,
    },
    LevelEvent {
        event_type: i32,
        pos: (i32, i32, i32),
        data: i32,
    },
    WeatherRain(bool),
    SetExperience {
        progress: f32,
        level: i32,
        total_xp: i32,
    },
    UpdateMobEffect {
        entity_id: i32,
        effect_id: u32,
        amplifier: u8,
        duration_ticks: i32,
    },
    RemoveMobEffect {
        entity_id: i32,
        effect_id: u32,
    },
    Sound {
        sound: SoundHolder,
        source: SoundSource,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    SoundEntity {
        sound: SoundHolder,
        source: SoundSource,
        entity_id: i32,
        volume: f32,
        pitch: f32,
        seed: i64,
    },
    Other(i32),
}

/// Reads the next Play-state packet, automatically replying to `KeepAlive`, `Ping`, and `ChunkBatchFinished`.
pub async fn read_next_play_event(conn: &mut ClientConnection) -> ProtocolResult<PlayServerEvent> {
    use generated_packets::play::{clientbound as s2c, serverbound as c2s};

    loop {
        let (pkt_id, payload) = conn.read_packet().await?;
        match pkt_id {
            s2c::KEEP_ALIVE => {
                conn.send_packet(c2s::KEEP_ALIVE, &payload).await?;
            }
            s2c::PING => {
                conn.send_packet(c2s::PONG, &payload).await?;
            }
            s2c::CHUNK_BATCH_FINISHED => {
                let mut w = PacketWriter::with_capacity(4);
                w.write_f32(25.0);
                conn.send_packet(c2s::CHUNK_BATCH_RECEIVED, w.as_slice())
                    .await?;
            }
            s2c::LEVEL_CHUNK_WITH_LIGHT => {
                return Ok(PlayServerEvent::LevelChunkWithLight(payload));
            }
            s2c::BLOCK_UPDATE => {
                let mut r = PacketReader::new(&payload);
                let pos = r.read_block_pos()?;
                let state_id = r.read_varint()? as u32;
                return Ok(PlayServerEvent::BlockUpdate { pos, state_id });
            }
            s2c::SYSTEM_CHAT => {
                let mut r = PacketReader::new(&payload);
                let tag = read_network_nbt(&mut r)?;
                let overlay = r.read_bool()?;
                let text = match &tag {
                    crate::nbt::NbtTag::String(s) => s.clone(),
                    crate::nbt::NbtTag::Compound(entries) => entries
                        .iter()
                        .find(|(k, _)| k == "text")
                        .and_then(|(_, v)| match v {
                            crate::nbt::NbtTag::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| format!("{tag:?}")),
                    _ => format!("{tag:?}"),
                };
                return Ok(PlayServerEvent::SystemChat { text, overlay });
            }
            s2c::PLAYER_POSITION => {
                let mut r = PacketReader::new(&payload);
                let tp = PlayerSpawnTransform::decode(&mut r)?;
                conn.send_packet(c2s::ACCEPT_TELEPORTATION, &tp.encode_accept())
                    .await?;
                return Ok(PlayServerEvent::Teleport(tp));
            }
            s2c::BLOCK_CHANGED_ACK => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::BlockChangedAck(r.read_varint()?));
            }
            s2c::PLAYER_INFO_UPDATE => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::PlayerInfoUpdate(
                    decode_player_info_update(&mut r)?,
                ));
            }
            s2c::PLAYER_INFO_REMOVE => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::PlayerInfoRemove(
                    decode_player_info_remove(&mut r)?,
                ));
            }
            s2c::ADD_ENTITY => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::AddEntity(decode_add_entity(&mut r)?));
            }
            s2c::TELEPORT_ENTITY => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::TeleportEntity(decode_teleport_entity(
                    &mut r,
                )?));
            }
            s2c::REMOVE_ENTITIES => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::RemoveEntities(decode_remove_entities(
                    &mut r,
                )?));
            }
            s2c::SOUND => {
                let mut r = PacketReader::new(&payload);
                let (sound, source, pos, volume, pitch, seed) = decode_sound_packet(&mut r)?;
                return Ok(PlayServerEvent::Sound {
                    sound,
                    source,
                    pos,
                    volume,
                    pitch,
                    seed,
                });
            }
            s2c::SOUND_ENTITY => {
                let mut r = PacketReader::new(&payload);
                let (sound, source, entity_id, volume, pitch, seed) =
                    decode_sound_entity_packet(&mut r)?;
                return Ok(PlayServerEvent::SoundEntity {
                    sound,
                    source,
                    entity_id,
                    volume,
                    pitch,
                    seed,
                });
            }
            s2c::SET_HEALTH => {
                let mut r = PacketReader::new(&payload);
                let health = r.read_f32()?;
                let food = r.read_varint()?;
                let saturation = r.read_f32()?;
                return Ok(PlayServerEvent::SetHealth {
                    health,
                    food,
                    saturation,
                });
            }
            s2c::HURT_ANIMATION => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                let yaw_deg = r.read_f32()?;
                return Ok(PlayServerEvent::HurtAnimation { entity_id, yaw_deg });
            }
            s2c::RESPAWN => {
                return Ok(PlayServerEvent::Respawn);
            }
            s2c::COMMAND_SUGGESTIONS => {
                let mut r = PacketReader::new(&payload);
                let tx_id = r.read_varint()?;
                let start = r.read_usize_bounded(32500)?;
                let length = r.read_usize_bounded(32500)?;
                let count = r.read_usize_bounded(1024)?;
                let mut matches = Vec::with_capacity(count);
                for _ in 0..count {
                    let text = r.read_string(32500)?;
                    if r.read_bool()? {
                        let _tooltip = read_network_nbt(&mut r)?;
                    }
                    matches.push(text);
                }
                return Ok(PlayServerEvent::CommandSuggestions {
                    tx_id,
                    start,
                    length,
                    matches,
                });
            }
            s2c::SET_TIME => {
                let mut r = PacketReader::new(&payload);
                let game_time = r.read_i64()?;
                let map_len = r.read_usize_bounded(16)?;
                let mut day_time = 1000i64;
                for i in 0..map_len {
                    let clock_id = r.read_varint()?;
                    let total_ticks = r.read_varlong()?;
                    let _partial = r.read_f32()?;
                    let _rate = r.read_f32()?;
                    if i == 0 || clock_id == 0 {
                        day_time = total_ticks;
                    }
                }
                return Ok(PlayServerEvent::SetTime {
                    game_time,
                    day_time,
                });
            }
            s2c::OPEN_SCREEN => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let menu_type = r.read_varint()?;
                let tag = read_network_nbt(&mut r)?;
                let title = match tag {
                    crate::nbt::NbtTag::String(s) => s,
                    _ => "Container".to_owned(),
                };
                return Ok(PlayServerEvent::OpenScreen {
                    container_id,
                    menu_type,
                    title,
                });
            }
            s2c::MOUNT_SCREEN_OPEN => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let columns = r.read_varint()?;
                let entity_id = r.read_i32()?;
                return Ok(PlayServerEvent::MountScreenOpen {
                    container_id,
                    columns,
                    entity_id,
                });
            }
            s2c::MOVE_VEHICLE => {
                let mut r = PacketReader::new(&payload);
                let pos = [r.read_f64()?, r.read_f64()?, r.read_f64()?];
                let yaw_deg = r.read_f32()?;
                let pitch_deg = r.read_f32()?;
                return Ok(PlayServerEvent::MoveVehicle {
                    pos,
                    yaw_deg,
                    pitch_deg,
                });
            }
            s2c::SET_ENTITY_LINK => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_i32()?;
                let holder_entity_id = r.read_i32()?;
                return Ok(PlayServerEvent::SetEntityLink {
                    entity_id,
                    holder_entity_id,
                });
            }
            s2c::SET_EQUIPMENT => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                let mut slots = Vec::new();
                for _ in 0..8 {
                    let b = r.read_u8()?;
                    let slot_id = b & 0x7F;
                    let item = read_optional_item_stack_full(&mut r)?;
                    slots.push((slot_id, item));
                    if (b & 0x80) == 0 {
                        break;
                    }
                }
                return Ok(PlayServerEvent::SetEquipment { entity_id, slots });
            }
            s2c::SET_PASSENGERS => {
                let mut r = PacketReader::new(&payload);
                let vehicle_id = r.read_varint()?;
                let count = r.read_usize_bounded(64)?;
                let mut passengers = Vec::with_capacity(count);
                for _ in 0..count {
                    passengers.push(r.read_varint()?);
                }
                return Ok(PlayServerEvent::SetPassengers {
                    vehicle_id,
                    passengers,
                });
            }
            s2c::CONTAINER_SET_CONTENT => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let state_id = r.read_varint()?;
                let count = r.read_usize_bounded(256)?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(read_optional_item_stack_full(&mut r)?);
                }
                let carried = read_optional_item_stack_full(&mut r)?;
                return Ok(PlayServerEvent::ContainerSetContent {
                    container_id,
                    state_id,
                    items,
                    carried,
                });
            }
            s2c::CONTAINER_SET_SLOT => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let state_id = r.read_varint()?;
                let slot = r.read_i16()?;
                let item = read_optional_item_stack_full(&mut r)?;
                return Ok(PlayServerEvent::ContainerSetSlot {
                    container_id,
                    state_id,
                    slot,
                    item,
                });
            }
            s2c::CONTAINER_SET_DATA => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let id = r.read_i16()?;
                let value = r.read_i16()?;
                return Ok(PlayServerEvent::ContainerSetData {
                    container_id,
                    id,
                    value,
                });
            }
            s2c::CONTAINER_CLOSE => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::ContainerClose(r.read_varint()?));
            }
            s2c::RECIPE_BOOK_SETTINGS => {
                let mut r = PacketReader::new(&payload);
                return Ok(PlayServerEvent::RecipeBookSettings(RecipeBookSettings {
                    crafting_open: r.read_bool()?,
                    crafting_filtering: r.read_bool()?,
                    furnace_open: r.read_bool()?,
                    furnace_filtering: r.read_bool()?,
                    blast_furnace_open: r.read_bool()?,
                    blast_furnace_filtering: r.read_bool()?,
                    smoker_open: r.read_bool()?,
                    smoker_filtering: r.read_bool()?,
                }));
            }
            s2c::RECIPE_BOOK_ADD => {
                let mut r = PacketReader::new(&payload);
                let count = r.read_varint()?.clamp(0, 16_384) as usize;
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = r.read_varint()?.max(0) as u32;
                    let display = read_recipe_display(&mut r)?;
                    let has_group = r.read_bool()?;
                    let group = if has_group {
                        Some(r.read_varint()?.max(0) as u32)
                    } else {
                        None
                    };
                    let category_id = r.read_varint()?.max(0) as u32;
                    let has_req = r.read_bool()?;
                    if has_req {
                        let req_len = r.read_varint()?.clamp(0, 32) as usize;
                        for _ in 0..req_len {
                            skip_holder_set(&mut r)?;
                        }
                    }
                    let flags = r.read_u8()?;
                    entries.push(WireRecipeBookEntry {
                        id,
                        display,
                        group,
                        category_id,
                        flags,
                    });
                }
                let replace = r.read_bool()?;
                return Ok(PlayServerEvent::RecipeBookAdd { entries, replace });
            }
            s2c::RECIPE_BOOK_REMOVE => {
                let mut r = PacketReader::new(&payload);
                let count = r.read_varint()?.clamp(0, 16_384) as usize;
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(r.read_varint()?.max(0) as u32);
                }
                return Ok(PlayServerEvent::RecipeBookRemove(ids));
            }
            s2c::PLACE_GHOST_RECIPE => {
                let mut r = PacketReader::new(&payload);
                let container_id = r.read_varint()?;
                let display = read_recipe_display(&mut r)?;
                return Ok(PlayServerEvent::PlaceGhostRecipe {
                    container_id,
                    display,
                });
            }
            s2c::BLOCK_DESTRUCTION => {
                let mut r = PacketReader::new(&payload);
                let breaker_id = r.read_varint()?;
                let pos = r.read_block_pos()?;
                let progress = r.read_u8()?;
                return Ok(PlayServerEvent::BlockDestruction {
                    breaker_id,
                    pos,
                    progress,
                });
            }
            s2c::SET_ENTITY_DATA => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                if let Some(meta) = decode_entity_metadata_ext(&mut r) {
                    return Ok(PlayServerEvent::EntityPoseFlags {
                        entity_id,
                        on_fire: meta.on_fire,
                        sneaking: meta.sneaking,
                        sprinting: meta.sprinting,
                        invisible: meta.invisible,
                        glowing: meta.glowing,
                        air_supply: meta.air_supply,
                        is_baby: meta.is_baby,
                        sheared: meta.sheared,
                        xp_value: meta.xp_value,
                        cloud_radius: meta.cloud_radius,
                        cloud_color: meta.cloud_color.map(|c| c as u32),
                        arrow_effect_color: meta.arrow_effect_color,
                        item_potion: meta.item_potion.and_then(|(_, p)| p),
                        paddle_left: meta.paddle_left,
                        paddle_right: meta.paddle_right,
                        fishing_biting: meta.fishing_biting,
                        hooked_entity_id: meta.hooked_entity_id,
                        horse_tamed: meta.horse_tamed,
                        horse_variant: meta.horse_variant,
                        horse_has_chest: meta.horse_has_chest,
                    });
                }
                return Ok(PlayServerEvent::Other(pkt_id));
            }
            s2c::ENTITY_EVENT => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_i32()?;
                let status = r.read_i8()?;
                return Ok(PlayServerEvent::EntityEvent { entity_id, status });
            }
            s2c::SET_PLAYER_INVENTORY => {
                let mut r = PacketReader::new(&payload);
                let (slot, item) = decode_set_player_inventory_slot_full(&mut r)?;
                return Ok(PlayServerEvent::SetPlayerInventory { slot, item });
            }
            s2c::TAKE_ITEM_ENTITY => {
                let mut r = PacketReader::new(&payload);
                let item_entity_id = r.read_varint()?;
                let collector_entity_id = r.read_varint()?;
                let amount = r.read_varint()?.clamp(0, 99) as u8;
                return Ok(PlayServerEvent::TakeItemEntity {
                    item_entity_id,
                    collector_entity_id,
                    amount,
                });
            }
            s2c::ANIMATE => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                let action = r.read_u8()?;
                return Ok(PlayServerEvent::Animate { entity_id, action });
            }
            s2c::LEVEL_EVENT => {
                let mut r = PacketReader::new(&payload);
                let event_type = r.read_i32()?;
                let pos = r.read_block_pos()?;
                let data = r.read_i32()?;
                let _global = r.read_bool()?;
                return Ok(PlayServerEvent::LevelEvent {
                    event_type,
                    pos,
                    data,
                });
            }
            s2c::GAME_EVENT => {
                let mut r = PacketReader::new(&payload);
                let event_id = r.read_u8()?;
                let param = r.read_f32()?;
                match event_id {
                    1 => return Ok(PlayServerEvent::WeatherRain(false)),
                    2 => return Ok(PlayServerEvent::WeatherRain(true)),
                    7 => return Ok(PlayServerEvent::WeatherRain(param > 0.05)),
                    _ => return Ok(PlayServerEvent::Other(pkt_id)),
                }
            }
            s2c::SET_EXPERIENCE => {
                let mut r = PacketReader::new(&payload);
                let progress = r.read_f32()?;
                let level = r.read_varint()?;
                let total_xp = r.read_varint()?;
                return Ok(PlayServerEvent::SetExperience {
                    progress,
                    level,
                    total_xp,
                });
            }
            s2c::UPDATE_MOB_EFFECT => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                let effect_id = r.read_varint()?.max(0) as u32;
                let amplifier = r.read_varint()?.clamp(0, 255) as u8;
                let duration_ticks = r.read_varint()?;
                let _flags = r.read_u8()?;
                return Ok(PlayServerEvent::UpdateMobEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration_ticks,
                });
            }
            s2c::REMOVE_MOB_EFFECT => {
                let mut r = PacketReader::new(&payload);
                let entity_id = r.read_varint()?;
                let effect_id = r.read_varint()?.max(0) as u32;
                return Ok(PlayServerEvent::RemoveMobEffect {
                    entity_id,
                    effect_id,
                });
            }
            other => return Ok(PlayServerEvent::Other(other)),
        }
    }
}

/// Decodes MC `26.3` `ItemStack.OPTIONAL_STREAM_CODEC` including `damage`, `custom_name`,
/// `enchantments` (`13`), `stored_enchantments` (`45`), `repair_cost` (`19`), and `enchantment_glint_override` (`21`).
pub fn read_optional_item_stack_full(r: &mut PacketReader<'_>) -> ProtocolResult<DecodedItemStack> {
    let raw_cnt = r.read_varint()?;
    if raw_cnt <= 0 {
        return Ok(DecodedItemStack::default());
    }
    let item_id = r.read_varint()?.max(0) as u32;
    let count = raw_cnt.min(99) as u8;
    let mut out = DecodedItemStack {
        item_id,
        count,
        ..Default::default()
    };
    if r.remaining() > 0 {
        let added = r.read_varint()?.max(0) as usize;
        let removed = r.read_varint()?.max(0) as usize;
        for _ in 0..added.min(64) {
            if r.remaining() == 0 {
                break;
            }
            let comp_id = r.read_varint()?;
            match comp_id {
                DATA_COMPONENT_DAMAGE_ID => {
                    out.damage = r.read_varint()?.clamp(0, 65535) as u16;
                }
                DATA_COMPONENT_REPAIR_COST_ID => {
                    out.repair_cost = r.read_varint()?.clamp(0, 255) as u8;
                }
                1 | DATA_COMPONENT_MAX_DAMAGE_ID => {
                    let _ = r.read_varint()?;
                }
                DATA_COMPONENT_CUSTOM_NAME_ID => {
                    if let Ok(tag) = read_network_nbt(r) {
                        let s = nbt_text_to_plain(&tag);
                        if !s.is_empty() {
                            out.custom_name = Some(s);
                        }
                    } else {
                        break;
                    }
                }
                DATA_COMPONENT_ENCHANTMENTS_ID | DATA_COMPONENT_STORED_ENCHANTMENTS_ID => {
                    let len = r.read_varint()?.clamp(0, 32) as usize;
                    for _ in 0..len {
                        let eid = r.read_varint()?.clamp(0, 255) as u8;
                        let lvl = r.read_varint()?.clamp(0, 255) as u8;
                        if lvl > 0 {
                            out.enchantments.push((eid, lvl));
                        }
                    }
                }
                DATA_COMPONENT_GLINT_OVERRIDE_ID => {
                    out.glint_override = Some(r.read_bool()?);
                }
                DATA_COMPONENT_POTION_CONTENTS_ID => {
                    if r.read_bool()? {
                        out.potion_id = Some(r.read_varint()?.clamp(0, 255) as u8);
                    }
                    if r.read_bool()? {
                        out.custom_potion_color = Some(r.read_i32()?);
                    }
                    let custom_fx_len = r.read_varint()?.clamp(0, 16) as usize;
                    for _ in 0..custom_fx_len {
                        let _eff = r.read_varint()?;
                        skip_mob_effect_details(r, 0)?;
                    }
                    if r.read_bool()? {
                        let cname = r.read_string(256)?;
                        if !cname.is_empty() && out.custom_name.is_none() {
                            out.custom_name = Some(cname);
                        }
                    }
                }
                4 => {}
                _ => break,
            }
        }
        for _ in 0..removed.min(64) {
            if r.remaining() == 0 {
                break;
            }
            let _ = r.read_varint()?;
        }
    }
    Ok(out)
}

fn skip_mob_effect_details(r: &mut PacketReader<'_>, depth: u8) -> ProtocolResult<()> {
    if depth >= 4 {
        return Ok(());
    }
    let _amplifier = r.read_varint()?;
    let _duration = r.read_varint()?;
    let _ambient = r.read_bool()?;
    let _show_particles = r.read_bool()?;
    let _show_icon = r.read_bool()?;
    if r.read_bool()? {
        skip_mob_effect_details(r, depth + 1)?;
    }
    Ok(())
}

fn nbt_text_to_plain(tag: &crate::nbt::NbtTag) -> String {
    match tag {
        crate::nbt::NbtTag::String(s) => s.clone(),
        crate::nbt::NbtTag::Compound(fields) => {
            for (k, v) in fields {
                if k == "text"
                    && let crate::nbt::NbtTag::String(s) = v
                {
                    return s.clone();
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// Decodes MC `26.3` `ItemStack.OPTIONAL_STREAM_CODEC` into `(item_id, count, damage)`.
pub fn read_optional_item_stack(r: &mut PacketReader<'_>) -> ProtocolResult<(u32, u8, u16)> {
    let full = read_optional_item_stack_full(r)?;
    Ok((full.item_id, full.count, full.damage))
}

/// Decodes `(slot, DecodedItemStack)` from MC `26.3` `ClientboundSetPlayerInventoryPacket` (`0x6E`).
pub fn decode_set_player_inventory_slot_full(
    r: &mut PacketReader<'_>,
) -> ProtocolResult<(usize, DecodedItemStack)> {
    let slot = r.read_varint()?.max(0) as usize;
    let item = read_optional_item_stack_full(r)?;
    Ok((slot, item))
}

/// Decodes `(slot, item_id, count, damage)` from MC `26.3` `ClientboundSetPlayerInventoryPacket` (`0x6E`).
pub fn decode_set_player_inventory_slot(
    r: &mut PacketReader<'_>,
) -> ProtocolResult<(usize, u32, u8, u16)> {
    let (slot, item) = decode_set_player_inventory_slot_full(r)?;
    Ok((slot, item.item_id, item.count, item.damage))
}

/// Safely extracts player flags/air, AgeableMob `DATA_BABY_ID` (`16`), Sheep `DATA_WOOL_ID` (`18`),
/// and ExperienceOrb `DATA_VALUE` (`8`) from MC `26.3` `ClientboundSetEntityDataPacket` (`0x65`).
pub fn decode_entity_metadata_ext(r: &mut PacketReader<'_>) -> Option<EntityMetadataUpdate> {
    let mut saw_any = false;
    let mut out = EntityMetadataUpdate::default();
    while r.remaining() > 0 {
        let index = r.read_u8().ok()?;
        if index == 0xFF {
            break;
        }
        let serializer_id = r.read_varint().ok()?;
        match serializer_id {
            0 => {
                // BYTE
                let b = r.read_u8().ok()?;
                if index == 0 {
                    out.has_shared_flags = true;
                    out.on_fire |= (b & 0x01) != 0;
                    out.sneaking |= (b & 0x02) != 0;
                    out.sprinting |= (b & 0x08) != 0;
                    out.invisible |= (b & 0x20) != 0;
                    out.glowing |= (b & 0x40) != 0;
                    saw_any = true;
                } else if index == 18 {
                    // Sheep DATA_WOOL_ID (0x10 sheared) or AbstractHorse DATA_ID_FLAGS (0x02 tame)
                    out.sheared = Some((b & 0x10) != 0);
                    out.horse_tamed = Some((b & 0x02) != 0);
                    saw_any = true;
                }
            }
            1 | 14 | 20 => {
                // INT (1), BLOCK_STATE (14), POSE (20) -> VarInt
                let v = r.read_varint().ok()?;
                if index == 1 && serializer_id == 1 {
                    out.air_supply = Some(v);
                    saw_any = true;
                } else if index == 6 && serializer_id == 20 {
                    if v == 5 {
                        out.sneaking = true;
                    }
                    saw_any = true;
                } else if index == 8 && serializer_id == 1 {
                    // ExperienceOrb DATA_VALUE OR FishingHook DATA_HOOKED_ENTITY (id + 1)
                    out.xp_value = Some(v);
                    out.hooked_entity_id = Some(if v > 0 { v - 1 } else { 0 });
                    saw_any = true;
                } else if index == 11 && serializer_id == 1 {
                    // Arrow ID_EFFECT_COLOR
                    out.arrow_effect_color = Some(v);
                    saw_any = true;
                } else if index == 19 && serializer_id == 1 {
                    // Horse DATA_ID_TYPE_VARIANT
                    out.horse_variant = Some(v);
                    saw_any = true;
                }
            }
            3 => {
                let f = r.read_f32().ok()?;
                if index == 8 {
                    // AreaEffectCloud DATA_RADIUS
                    out.cloud_radius = Some(f);
                    saw_any = true;
                }
            }
            7 => {
                // ITEM_STACK
                let st = read_optional_item_stack_full(r).ok()?;
                if index == 8 {
                    out.item_potion = Some((st.item_id, st.potion_id));
                    saw_any = true;
                }
            }
            8 => {
                // BOOLEAN
                let b = r.read_bool().ok()?;
                if index == 9 {
                    // AreaEffectCloud DATA_WAITING or FishingHook DATA_BITING
                    out.cloud_waiting = Some(b);
                    out.fishing_biting = Some(b);
                    saw_any = true;
                } else if index == 11 {
                    out.paddle_left = Some(b);
                    saw_any = true;
                } else if index == 12 {
                    out.paddle_right = Some(b);
                    saw_any = true;
                } else if index == 16 {
                    // AgeableMob DATA_BABY_ID
                    out.is_baby = Some(b);
                    saw_any = true;
                } else if index == 19 {
                    // AbstractChestedHorse DATA_ID_CHEST
                    out.horse_has_chest = Some(b);
                    saw_any = true;
                }
            }
            9 => {
                // PARTICLE
                let ptype = r.read_varint().ok()?;
                if ptype == 28 || ptype == 27 || ptype == 104 {
                    // ColorParticleOption / TintedLeaves (i32 color)
                    let argb = r.read_i32().ok()?;
                    if index == 10 {
                        out.cloud_color = Some(argb);
                        saw_any = true;
                    }
                }
            }
            _ => break,
        }
    }
    saw_any.then_some(out)
}

/// Safely extracts `(on_fire, sneaking, sprinting, air_supply)` from MC `26.3` `ClientboundSetEntityDataPacket` (`0x65`).
pub fn decode_entity_metadata_partial(
    r: &mut PacketReader<'_>,
) -> Option<(bool, bool, bool, Option<i32>)> {
    let m = decode_entity_metadata_ext(r)?;
    Some((m.on_fire, m.sneaking, m.sprinting, m.air_supply))
}

pub fn decode_entity_pose_and_flags_partial(r: &mut PacketReader<'_>) -> Option<(bool, bool)> {
    let (_, sneaking, sprinting, _) = decode_entity_metadata_partial(r)?;
    Some((sneaking, sprinting))
}

/// Snapshot of initial `Play` state data received upon joining a server
/// (`Login` + initial chunks + tab-list players + already-online visible entities + spawn position).
#[derive(Debug)]
pub struct InitialPlayBootstrap {
    pub join_info: PlayJoinInfo,
    pub spawn: PlayerSpawnTransform,
    pub raw_chunk_packets: Vec<Vec<u8>>,
    pub initial_players: Vec<RemotePlayerInfo>,
    pub initial_entities: Vec<RemoteEntitySpawn>,
    pub initial_health: (f32, i32),
    pub initial_day_time: i64,
    pub initial_inventory: [(u32, u8); 40],
    pub initial_inventory_damage: [u16; 40],
    pub initial_inventory_full: Vec<DecodedItemStack>,
    pub initial_entity_metadata: Vec<(i32, EntityMetadataUpdate)>,
    pub initial_entity_links: Vec<(i32, i32)>,
    pub initial_entity_equipment: Vec<(i32, Vec<(u8, DecodedItemStack)>)>,
    pub initial_passengers: Vec<(i32, Vec<i32>)>,
    pub initial_xp: (f32, i32, i32),
}

/// Collects the initial Play state login, streamed spawn chunks, initial players/entities,
/// and player spawn position, replying to `KeepAlive` and acknowledging the initial teleport.
pub async fn bootstrap_play_session(
    conn: &mut ClientConnection,
) -> ProtocolResult<InitialPlayBootstrap> {
    use generated_packets::play::{clientbound as s2c, serverbound as c2s};

    let mut join_info: Option<PlayJoinInfo> = None;
    let mut raw_chunk_packets = Vec::new();
    let mut initial_players = Vec::new();
    let mut initial_entities = Vec::new();
    let mut initial_entity_metadata = Vec::new();
    let mut initial_entity_links = Vec::new();
    let mut initial_entity_equipment = Vec::new();
    let mut initial_passengers = Vec::new();
    let mut initial_health = (20.0f32, 20i32);
    let mut initial_day_time = 1000i64;
    let mut initial_inventory = [(0u32, 0u8); 40];
    let mut initial_inventory_damage = [0u16; 40];
    let mut initial_inventory_full = vec![DecodedItemStack::default(); 40];
    let mut initial_xp = (0.0f32, 0i32, 0i32);

    loop {
        let (pkt_id, payload) = conn.read_packet().await?;
        match pkt_id {
            s2c::DISCONNECT => {
                let mut r = PacketReader::new(&payload);
                let tag = read_network_nbt(&mut r)?;
                return Err(ProtocolError::ServerDisconnect(format!("{tag:?}")));
            }
            s2c::KEEP_ALIVE => {
                conn.send_packet(c2s::KEEP_ALIVE, &payload).await?;
            }
            s2c::PING => {
                conn.send_packet(c2s::PONG, &payload).await?;
            }
            s2c::LOGIN => {
                let mut r = PacketReader::new(&payload);
                join_info = Some(PlayJoinInfo::decode(&mut r)?);
            }
            s2c::LEVEL_CHUNK_WITH_LIGHT => {
                raw_chunk_packets.push(payload);
            }
            s2c::PLAYER_INFO_UPDATE => {
                let mut r = PacketReader::new(&payload);
                initial_players.extend(decode_player_info_update(&mut r)?);
            }
            s2c::ADD_ENTITY => {
                let mut r = PacketReader::new(&payload);
                initial_entities.push(decode_add_entity(&mut r)?);
            }
            s2c::SET_HEALTH => {
                let mut r = PacketReader::new(&payload);
                let hp = r.read_f32()?;
                let food = r.read_varint()?;
                initial_health = (hp, food);
            }
            s2c::SET_EXPERIENCE => {
                let mut r = PacketReader::new(&payload);
                let p = r.read_f32()?;
                let lvl = r.read_varint()?;
                let tot = r.read_varint()?;
                initial_xp = (p, lvl, tot);
            }
            s2c::SET_TIME => {
                let mut r = PacketReader::new(&payload);
                let _gt = r.read_i64()?;
                let map_len = r.read_usize_bounded(16)?;
                for i in 0..map_len {
                    let clock_id = r.read_varint()?;
                    let total_ticks = r.read_varlong()?;
                    let _partial = r.read_f32()?;
                    let _rate = r.read_f32()?;
                    if i == 0 || clock_id == 0 {
                        initial_day_time = total_ticks;
                    }
                }
            }
            s2c::SET_ENTITY_DATA => {
                let mut r = PacketReader::new(&payload);
                if let Ok(eid) = r.read_varint()
                    && let Some(meta) = decode_entity_metadata_ext(&mut r)
                {
                    initial_entity_metadata.push((eid, meta));
                }
            }
            s2c::SET_ENTITY_LINK => {
                let mut r = PacketReader::new(&payload);
                if let (Ok(eid), Ok(hid)) = (r.read_i32(), r.read_i32()) {
                    initial_entity_links.push((eid, hid));
                }
            }
            s2c::SET_EQUIPMENT => {
                let mut r = PacketReader::new(&payload);
                if let Ok(eid) = r.read_varint() {
                    let mut slots = Vec::new();
                    for _ in 0..8 {
                        let Ok(b) = r.read_u8() else {
                            break;
                        };
                        let Ok(item) = read_optional_item_stack_full(&mut r) else {
                            break;
                        };
                        slots.push((b & 0x7F, item));
                        if (b & 0x80) == 0 {
                            break;
                        }
                    }
                    initial_entity_equipment.push((eid, slots));
                }
            }
            s2c::SET_PASSENGERS => {
                let mut r = PacketReader::new(&payload);
                if let (Ok(vid), Ok(cnt)) = (r.read_varint(), r.read_usize_bounded(64)) {
                    let mut pass = Vec::with_capacity(cnt);
                    for _ in 0..cnt {
                        if let Ok(pid) = r.read_varint() {
                            pass.push(pid);
                        }
                    }
                    initial_passengers.push((vid, pass));
                }
            }
            s2c::SET_PLAYER_INVENTORY => {
                let mut r = PacketReader::new(&payload);
                let (slot, item) = decode_set_player_inventory_slot_full(&mut r)?;
                if slot < initial_inventory.len() {
                    initial_inventory[slot] = (item.item_id, item.count);
                    initial_inventory_damage[slot] = item.damage;
                    initial_inventory_full[slot] = item;
                }
            }
            s2c::CHUNK_BATCH_FINISHED => {
                let mut w = PacketWriter::with_capacity(4);
                w.write_f32(25.0);
                conn.send_packet(c2s::CHUNK_BATCH_RECEIVED, w.as_slice())
                    .await?;
            }
            s2c::PLAYER_POSITION => {
                let mut r = PacketReader::new(&payload);
                let spawn = PlayerSpawnTransform::decode(&mut r)?;
                conn.send_packet(c2s::ACCEPT_TELEPORTATION, &spawn.encode_accept())
                    .await?;
                conn.send_packet(c2s::PLAYER_LOADED, &[]).await?;
                let info = join_info.ok_or_else(|| {
                    ProtocolError::Auth("received PlayerPosition before Play Login".into())
                })?;
                return Ok(InitialPlayBootstrap {
                    join_info: info,
                    spawn,
                    raw_chunk_packets,
                    initial_players,
                    initial_entities,
                    initial_health,
                    initial_day_time,
                    initial_inventory,
                    initial_inventory_damage,
                    initial_inventory_full,
                    initial_entity_metadata,
                    initial_entity_links,
                    initial_entity_equipment,
                    initial_passengers,
                    initial_xp,
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_input_abort_destroy_and_damaged_inventory_slot_roundtrip() {
        let flags = PlayerInputFlags::from_movement(true, false, false, false, false, true, true);
        assert!(flags.sneaking());
        assert!(!flags.sprinting()); // sneaking suppresses sprint bit!
        assert_eq!(
            encode_player_input(flags),
            vec![PlayerInputFlags::FORWARD | PlayerInputFlags::SHIFT]
        );

        let abort = encode_abort_destroy_block((3, -60, 4), 1, 9);
        let mut ar = PacketReader::new(&abort);
        assert_eq!(ar.read_varint().unwrap(), 1); // ABORT_DESTROY_BLOCK
        assert_eq!(ar.read_block_pos().unwrap(), (3, -60, 4));
        assert_eq!(ar.read_u8().unwrap(), 1);
        assert_eq!(ar.read_varint().unwrap(), 9);

        // Damaged item slot with minecraft:damage = 3
        let mut w = PacketWriter::new();
        w.write_varint(0); // slot 0
        w.write_varint(1); // count 1
        w.write_varint(850); // item_id
        w.write_varint(1); // added = 1
        w.write_varint(0); // removed = 0
        w.write_varint(DATA_COMPONENT_DAMAGE_ID);
        w.write_varint(24);
        let mut sr = PacketReader::new(w.as_slice());
        assert_eq!(
            decode_set_player_inventory_slot(&mut sr).unwrap(),
            (0, 850, 1, 24)
        );

        let click_bytes = encode_container_click(2, 5, 1, 0, 0, (105, 4));
        let mut ckr = PacketReader::new(&click_bytes);
        assert_eq!(ckr.read_varint().unwrap(), 2);
        assert_eq!(ckr.read_varint().unwrap(), 5);
        assert_eq!(ckr.read_i16().unwrap(), 1);
        assert_eq!(ckr.read_i8().unwrap(), 0);
        assert_eq!(ckr.read_varint().unwrap(), 0);
        assert_eq!(ckr.read_varint().unwrap(), 0);
        assert!(ckr.read_bool().unwrap());
        assert_eq!(ckr.read_varint().unwrap(), 105);
        assert_eq!(ckr.read_varint().unwrap(), 4);

        let pr = encode_place_recipe(3, 42, true);
        let mut prr = PacketReader::new(&pr);
        assert_eq!(prr.read_varint().unwrap(), 3);
        assert_eq!(prr.read_varint().unwrap(), 42);
        assert!(prr.read_bool().unwrap());

        let rbs = encode_recipe_book_change_settings(0, true, true);
        let mut rbsr = PacketReader::new(&rbs);
        assert_eq!(rbsr.read_varint().unwrap(), 0);
        assert!(rbsr.read_bool().unwrap());
        assert!(rbsr.read_bool().unwrap());
    }

    #[test]
    fn sound_sound_entity_and_player_profile_properties_decode() {
        // SOUND packet with registry holder (id 42 -> wire tag 43)
        let mut sw = PacketWriter::new();
        sw.write_varint(43);
        sw.write_varint(SoundSource::Blocks as i32);
        sw.write_i32(68);
        sw.write_i32(-472);
        sw.write_i32(74);
        sw.write_f32(1.0);
        sw.write_f32(0.95);
        sw.write_i64(777);
        let mut sr = PacketReader::new(sw.as_slice());
        let (holder, source, pos, vol, pitch, seed) = decode_sound_packet(&mut sr).unwrap();
        assert_eq!(holder, SoundHolder::RegistryId(42));
        assert_eq!(source, SoundSource::Blocks);
        assert_eq!(pos, [8.5, -59.0, 9.25]);
        assert!((vol - 1.0).abs() < 1e-6);
        assert!((pitch - 0.95).abs() < 1e-6);
        assert_eq!(seed, 777);

        // SOUND_ENTITY packet with direct sound location (wire tag 0)
        let mut sew = PacketWriter::new();
        sew.write_varint(0);
        sew.write_string("minecraft:entity.player.hurt");
        sew.write_bool(true);
        sew.write_f32(16.0);
        sew.write_varint(SoundSource::Players as i32);
        sew.write_varint(9);
        sew.write_f32(0.8);
        sew.write_f32(1.1);
        sew.write_i64(-1);
        let mut ser = PacketReader::new(sew.as_slice());
        let (holder2, source2, eid, vol2, pitch2, seed2) =
            decode_sound_entity_packet(&mut ser).unwrap();
        assert_eq!(
            holder2,
            SoundHolder::DirectLocation {
                location: "minecraft:entity.player.hurt".into(),
                fixed_range: Some(16.0),
            }
        );
        assert_eq!(source2, SoundSource::Players);
        assert_eq!(eid, 9);
        assert!((vol2 - 0.8).abs() < 1e-6);
        assert!((pitch2 - 1.1).abs() < 1e-6);
        assert_eq!(seed2, -1);

        // PLAYER_INFO_UPDATE preserving textures property
        let uid = Uuid::new_v4();
        let mut pw = PacketWriter::new();
        pw.write_u8(0b0001_1101);
        pw.write_varint(1);
        pw.write_uuid(uid);
        pw.write_string("Steve");
        pw.write_varint(1);
        pw.write_string("textures");
        pw.write_string("base64_payload");
        pw.write_bool(true);
        pw.write_string("mojang_sig");
        pw.write_varint(0);
        pw.write_bool(true);
        pw.write_varint(12);
        let mut pr = PacketReader::new(pw.as_slice());
        let entries = decode_player_info_update(&mut pr).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].properties.len(), 1);
        assert_eq!(entries[0].properties[0].name, "textures");
        assert_eq!(entries[0].properties[0].value, "base64_payload");
        assert_eq!(
            entries[0].properties[0].signature.as_deref(),
            Some("mojang_sig")
        );
    }

    #[test]
    fn enchanting_anvil_item_components_and_mob_metadata_decode() {
        // Enchanted + renamed + damaged item stack
        let mut w = PacketWriter::new();
        w.write_varint(1); // count
        w.write_varint(850); // item_id
        w.write_varint(4); // added: damage, custom_name, enchantments, repair_cost
        w.write_varint(0); // removed
        w.write_varint(DATA_COMPONENT_DAMAGE_ID);
        w.write_varint(15);
        w.write_varint(DATA_COMPONENT_CUSTOM_NAME_ID);
        w.write_u8(0x08);
        w.write_u16(9);
        w.write_slice(b"Star Pick");
        w.write_varint(DATA_COMPONENT_ENCHANTMENTS_ID);
        w.write_varint(2);
        w.write_varint(8); // efficiency
        w.write_varint(4);
        w.write_varint(23); // mending
        w.write_varint(1);
        w.write_varint(DATA_COMPONENT_REPAIR_COST_ID);
        w.write_varint(3);
        let mut r = PacketReader::new(w.as_slice());
        let st = read_optional_item_stack_full(&mut r).unwrap();
        assert_eq!(st.item_id, 850);
        assert_eq!(st.damage, 15);
        assert_eq!(st.repair_cost, 3);
        assert_eq!(st.custom_name.as_deref(), Some("Star Pick"));
        assert_eq!(st.enchantments, vec![(8, 4), (23, 1)]);
        assert!(st.has_glint());

        // Baby sheared sheep metadata
        let mut mw = PacketWriter::new();
        mw.write_u8(16);
        mw.write_varint(8);
        mw.write_bool(true);
        mw.write_u8(18);
        mw.write_varint(0);
        mw.write_u8(0x10);
        mw.write_u8(0xFF);
        let mut mr = PacketReader::new(mw.as_slice());
        let meta = decode_entity_metadata_ext(&mut mr).unwrap();
        assert_eq!(meta.is_baby, Some(true));
        assert_eq!(meta.sheared, Some(true));

        // XP orb metadata
        let mut xw = PacketWriter::new();
        xw.write_u8(8);
        xw.write_varint(1);
        xw.write_varint(7);
        xw.write_u8(0xFF);
        let mut xr = PacketReader::new(xw.as_slice());
        let xmeta = decode_entity_metadata_ext(&mut xr).unwrap();
        assert_eq!(xmeta.xp_value, Some(7));

        let btn = encode_container_button_click(3, 2);
        let mut br = PacketReader::new(&btn);
        assert_eq!(br.read_varint().unwrap(), 3);
        assert_eq!(br.read_varint().unwrap(), 2);

        let ren = encode_rename_item("Excalibur");
        let mut rr = PacketReader::new(&ren);
        assert_eq!(rr.read_string(64).unwrap(), "Excalibur");

        let inter = encode_interact_entity(55, 0, false);
        let mut ir = PacketReader::new(&inter);
        assert_eq!(ir.read_varint().unwrap(), 55);
        assert_eq!(ir.read_varint().unwrap(), 0);
        assert_eq!(ir.read_u8().unwrap(), 0);
        assert!(!ir.read_bool().unwrap());

        // Phase 19: PotionContents component + AreaEffectCloud metadata
        let mut pw = PacketWriter::new();
        pw.write_varint(1);
        pw.write_varint(1271);
        pw.write_varint(1);
        pw.write_varint(0);
        pw.write_varint(DATA_COMPONENT_POTION_CONTENTS_ID);
        pw.write_bool(true);
        pw.write_varint(13); // swiftness
        pw.write_bool(false);
        pw.write_varint(0);
        pw.write_bool(false);
        let mut pr = PacketReader::new(pw.as_slice());
        let pst = read_optional_item_stack_full(&mut pr).unwrap();
        assert_eq!(pst.potion_id, Some(13));
        assert!(pst.has_glint());

        let mut cw = PacketWriter::new();
        cw.write_u8(8);
        cw.write_varint(3);
        cw.write_f32(3.0);
        cw.write_u8(9);
        cw.write_varint(8);
        cw.write_bool(false);
        cw.write_u8(10);
        cw.write_varint(9);
        cw.write_varint(28);
        cw.write_i32(0xFF33_EBFFu32 as i32);
        cw.write_u8(0xFF);
        let mut cr = PacketReader::new(cw.as_slice());
        let cmeta = decode_entity_metadata_ext(&mut cr).unwrap();
        assert_eq!(cmeta.cloud_radius, Some(3.0));
        assert_eq!(cmeta.cloud_waiting, Some(false));
        assert_eq!(cmeta.cloud_color, Some(0xFF33_EBFFu32 as i32));

        // Phase 20: MoveVehicle, PaddleBoat, PlayerCommand, Boat/Horse/FishingHook metadata
        let mv = encode_move_vehicle([10.5, -59.0, 4.25], 90.0, 0.0, true);
        let mut mvr = PacketReader::new(&mv);
        assert_eq!(mvr.read_f64().unwrap(), 10.5);
        assert_eq!(mvr.read_f64().unwrap(), -59.0);
        assert_eq!(mvr.read_f64().unwrap(), 4.25);
        assert!((mvr.read_f32().unwrap() - 90.0).abs() < 1e-6);
        assert!(mvr.read_f32().unwrap().abs() < 1e-6);
        assert!(mvr.read_bool().unwrap());

        assert_eq!(encode_paddle_boat(true, false), vec![1, 0]);
        let pc = encode_player_command(7, player_command_action::OPEN_INVENTORY, 0);
        let mut pcr = PacketReader::new(&pc);
        assert_eq!(pcr.read_varint().unwrap(), 7);
        assert_eq!(pcr.read_varint().unwrap(), 5);
        assert_eq!(pcr.read_varint().unwrap(), 0);

        let mut bw = PacketWriter::new();
        bw.write_u8(11);
        bw.write_varint(8);
        bw.write_bool(true);
        bw.write_u8(12);
        bw.write_varint(8);
        bw.write_bool(false);
        bw.write_u8(0xFF);
        let mut br = PacketReader::new(bw.as_slice());
        let bmeta = decode_entity_metadata_ext(&mut br).unwrap();
        assert_eq!(bmeta.paddle_left, Some(true));
        assert_eq!(bmeta.paddle_right, Some(false));

        let mut hw = PacketWriter::new();
        hw.write_u8(16);
        hw.write_varint(8);
        hw.write_bool(false);
        hw.write_u8(18);
        hw.write_varint(0);
        hw.write_u8(0x02);
        hw.write_u8(19);
        hw.write_varint(1);
        hw.write_varint(258);
        hw.write_u8(0xFF);
        let mut hr = PacketReader::new(hw.as_slice());
        let hmeta = decode_entity_metadata_ext(&mut hr).unwrap();
        assert_eq!(hmeta.horse_tamed, Some(true));
        assert_eq!(hmeta.horse_variant, Some(258));
    }
}
