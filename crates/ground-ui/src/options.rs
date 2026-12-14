//! Persistent `options.txt` configuration, configurable keybinds, Multiplayer server list,
//! and Singleplayer world metadata for Solara-Ground (Phase 17).
//!
//! All parsers are strictly panic-free on untrusted or malformed input and fall back to
//! safe defaults.

use std::fmt::Write as _;

/// Logical bindable gameplay actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyAction {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Sneak,
    Sprint,
    Inventory,
    Chat,
    Drop,
    TogglePerspective,
    DebugScreen,
}

impl KeyAction {
    pub const ALL: [Self; 12] = [
        Self::Forward,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Jump,
        Self::Sneak,
        Self::Sprint,
        Self::Inventory,
        Self::Chat,
        Self::Drop,
        Self::TogglePerspective,
        Self::DebugScreen,
    ];

    pub const fn options_key(self) -> &'static str {
        match self {
            Self::Forward => "key_key.forward",
            Self::Back => "key_key.back",
            Self::Left => "key_key.left",
            Self::Right => "key_key.right",
            Self::Jump => "key_key.jump",
            Self::Sneak => "key_key.sneak",
            Self::Sprint => "key_key.sprint",
            Self::Inventory => "key_key.inventory",
            Self::Chat => "key_key.chat",
            Self::Drop => "key_key.drop",
            Self::TogglePerspective => "key_key.togglePerspective",
            Self::DebugScreen => "key_key.debugScreen",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Forward => "WALK FORWARD",
            Self::Back => "WALK BACKWARD",
            Self::Left => "STRAFE LEFT",
            Self::Right => "STRAFE RIGHT",
            Self::Jump => "JUMP",
            Self::Sneak => "SNEAK",
            Self::Sprint => "SPRINT",
            Self::Inventory => "INVENTORY",
            Self::Chat => "OPEN CHAT",
            Self::Drop => "DROP ITEM",
            Self::TogglePerspective => "TOGGLE CAMERA (F5)",
            Self::DebugScreen => "DEBUG SCREEN (F3)",
        }
    }
}

/// Persistent keyboard bindings stored as Minecraft-style key names (e.g. `key.keyboard.w`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindings {
    pub forward: String,
    pub back: String,
    pub left: String,
    pub right: String,
    pub jump: String,
    pub sneak: String,
    pub sprint: String,
    pub inventory: String,
    pub chat: String,
    pub drop: String,
    pub toggle_perspective: String,
    pub debug_screen: String,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            forward: "key.keyboard.w".into(),
            back: "key.keyboard.s".into(),
            left: "key.keyboard.a".into(),
            right: "key.keyboard.d".into(),
            jump: "key.keyboard.space".into(),
            sneak: "key.keyboard.left.shift".into(),
            sprint: "key.keyboard.left.control".into(),
            inventory: "key.keyboard.e".into(),
            chat: "key.keyboard.t".into(),
            drop: "key.keyboard.q".into(),
            toggle_perspective: "key.keyboard.f5".into(),
            debug_screen: "key.keyboard.f3".into(),
        }
    }
}

impl KeyBindings {
    pub fn get(&self, action: KeyAction) -> &str {
        match action {
            KeyAction::Forward => &self.forward,
            KeyAction::Back => &self.back,
            KeyAction::Left => &self.left,
            KeyAction::Right => &self.right,
            KeyAction::Jump => &self.jump,
            KeyAction::Sneak => &self.sneak,
            KeyAction::Sprint => &self.sprint,
            KeyAction::Inventory => &self.inventory,
            KeyAction::Chat => &self.chat,
            KeyAction::Drop => &self.drop,
            KeyAction::TogglePerspective => &self.toggle_perspective,
            KeyAction::DebugScreen => &self.debug_screen,
        }
    }

    pub fn set(&mut self, action: KeyAction, key_name: String) {
        let trimmed = key_name.trim();
        if trimmed.is_empty() || trimmed.len() > 48 {
            return;
        }
        let target = match action {
            KeyAction::Forward => &mut self.forward,
            KeyAction::Back => &mut self.back,
            KeyAction::Left => &mut self.left,
            KeyAction::Right => &mut self.right,
            KeyAction::Jump => &mut self.jump,
            KeyAction::Sneak => &mut self.sneak,
            KeyAction::Sprint => &mut self.sprint,
            KeyAction::Inventory => &mut self.inventory,
            KeyAction::Chat => &mut self.chat,
            KeyAction::Drop => &mut self.drop,
            KeyAction::TogglePerspective => &mut self.toggle_perspective,
            KeyAction::DebugScreen => &mut self.debug_screen,
        };
        *target = trimmed.to_string();
    }

    /// Short human-readable label for UI display (e.g. `key.keyboard.left.shift` -> `LSHIFT`).
    pub fn short_label(key_name: &str) -> String {
        let stripped = key_name.strip_prefix("key.keyboard.").unwrap_or(key_name);
        match stripped {
            "left.shift" => "LSHIFT".into(),
            "right.shift" => "RSHIFT".into(),
            "left.control" => "LCTRL".into(),
            "right.control" => "RCTRL".into(),
            "left.alt" => "LALT".into(),
            "right.alt" => "RALT".into(),
            "space" => "SPACE".into(),
            "tab" => "TAB".into(),
            "escape" => "ESC".into(),
            other => other.to_ascii_uppercase(),
        }
    }
}

/// Audio volume sliders matching `ground-audio::CategoryVolumes`.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioOptions {
    pub master: f32,
    pub music: f32,
    pub records: f32,
    pub weather: f32,
    pub blocks: f32,
    pub hostile: f32,
    pub neutral: f32,
    pub players: f32,
    pub ambient: f32,
    pub voice: f32,
    pub ui: f32,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 0.7,
            records: 1.0,
            weather: 0.85,
            blocks: 1.0,
            hostile: 1.0,
            neutral: 1.0,
            players: 1.0,
            ambient: 0.85,
            voice: 1.0,
            ui: 1.0,
        }
    }
}

impl AudioOptions {
    pub const SLIDER_LABELS: [(&'static str, &'static str); 9] = [
        ("MASTER", "soundCategory_master"),
        ("MUSIC", "soundCategory_music"),
        ("BLOCKS", "soundCategory_block"),
        ("HOSTILE", "soundCategory_hostile"),
        ("NEUTRAL", "soundCategory_neutral"),
        ("PLAYERS", "soundCategory_player"),
        ("WEATHER", "soundCategory_weather"),
        ("AMBIENT", "soundCategory_ambient"),
        ("UI", "soundCategory_ui"),
    ];

    pub fn get_slider(&self, idx: usize) -> f32 {
        match idx {
            0 => self.master,
            1 => self.music,
            2 => self.blocks,
            3 => self.hostile,
            4 => self.neutral,
            5 => self.players,
            6 => self.weather,
            7 => self.ambient,
            8 => self.ui,
            _ => 1.0,
        }
    }

    pub fn adjust_slider(&mut self, idx: usize, delta: f32) {
        let slot = match idx {
            0 => &mut self.master,
            1 => &mut self.music,
            2 => &mut self.blocks,
            3 => &mut self.hostile,
            4 => &mut self.neutral,
            5 => &mut self.players,
            6 => &mut self.weather,
            7 => &mut self.ambient,
            8 => &mut self.ui,
            _ => return,
        };
        *slot = ((*slot + delta) * 20.0).round().clamp(0.0, 20.0) / 20.0;
    }
}

/// Complete client options persisted to `options.txt` in standard `key:value` format.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientOptions {
    pub render_distance: u8,
    pub fov_deg: f32,
    pub gui_scale: u8,
    pub vsync: bool,
    /// `260` means Unlimited FPS (matching Minecraft's `maxFps:260`).
    pub max_fps: u32,
    pub mouse_sensitivity: f32,
    pub audio: AudioOptions,
    pub keybinds: KeyBindings,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            render_distance: 8,
            fov_deg: 75.0,
            gui_scale: 1,
            vsync: false,
            max_fps: 260,
            mouse_sensitivity: 0.5,
            audio: AudioOptions::default(),
            keybinds: KeyBindings::default(),
        }
    }
}

impl ClientOptions {
    /// Converts `mouse_sensitivity` (`0.1..=2.0`, default `0.5`) to radians per mouse pixel.
    pub fn mouse_rad_per_px(&self) -> f32 {
        0.0048 * self.mouse_sensitivity.clamp(0.05, 2.0)
    }

    /// Cycles `max_fps` across standard presets (`30 -> 60 -> 120 -> 144 -> 240 -> 260 Unlimited`).
    pub fn cycle_max_fps(&mut self, forward: bool) {
        const PRESETS: [u32; 6] = [30, 60, 120, 144, 240, 260];
        let pos = PRESETS
            .iter()
            .position(|&v| v == self.max_fps)
            .unwrap_or(PRESETS.len() - 1);
        let next = if forward {
            (pos + 1) % PRESETS.len()
        } else {
            (pos + PRESETS.len() - 1) % PRESETS.len()
        };
        self.max_fps = PRESETS[next];
    }

    /// Parses Minecraft-compatible `options.txt` (`key:value` lines). Unknown or malformed lines
    /// are safely ignored without panicking.
    pub fn parse_options_txt(text: &str) -> Self {
        let mut opts = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, val)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let val = val.trim();
            match key {
                "renderDistance" => {
                    if let Ok(v) = val.parse::<u8>() {
                        opts.render_distance = v.clamp(2, 32);
                    }
                }
                "fov" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        opts.fov_deg = v.clamp(50.0, 110.0);
                    }
                }
                "guiScale" => {
                    if let Ok(v) = val.parse::<u8>() {
                        opts.gui_scale = v.clamp(1, 4);
                    }
                }
                "enableVsync" => {
                    if let Ok(v) = val.parse::<bool>() {
                        opts.vsync = v;
                    }
                }
                "maxFps" => {
                    if let Ok(v) = val.parse::<u32>() {
                        opts.max_fps = v.clamp(30, 260);
                    }
                }
                "mouseSensitivity" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        opts.mouse_sensitivity = v.clamp(0.05, 2.0);
                    }
                }
                "soundCategory_master" => parse_vol(val, &mut opts.audio.master),
                "soundCategory_music" => parse_vol(val, &mut opts.audio.music),
                "soundCategory_record" => parse_vol(val, &mut opts.audio.records),
                "soundCategory_weather" => parse_vol(val, &mut opts.audio.weather),
                "soundCategory_block" => parse_vol(val, &mut opts.audio.blocks),
                "soundCategory_hostile" => parse_vol(val, &mut opts.audio.hostile),
                "soundCategory_neutral" => parse_vol(val, &mut opts.audio.neutral),
                "soundCategory_player" => parse_vol(val, &mut opts.audio.players),
                "soundCategory_ambient" => parse_vol(val, &mut opts.audio.ambient),
                "soundCategory_voice" => parse_vol(val, &mut opts.audio.voice),
                "soundCategory_ui" => parse_vol(val, &mut opts.audio.ui),
                other => {
                    for action in KeyAction::ALL {
                        if other == action.options_key() {
                            opts.keybinds.set(action, val.to_string());
                            break;
                        }
                    }
                }
            }
        }
        opts
    }

    /// Serializes options to `options.txt` (`key:value` lines).
    pub fn to_options_txt(&self) -> String {
        let mut out = String::with_capacity(1024);
        let _ = writeln!(out, "# Solara-Ground options.txt");
        let _ = writeln!(out, "renderDistance:{}", self.render_distance);
        let _ = writeln!(out, "fov:{:.1}", self.fov_deg);
        let _ = writeln!(out, "guiScale:{}", self.gui_scale);
        let _ = writeln!(out, "enableVsync:{}", self.vsync);
        let _ = writeln!(out, "maxFps:{}", self.max_fps);
        let _ = writeln!(out, "mouseSensitivity:{:.3}", self.mouse_sensitivity);
        let _ = writeln!(out, "soundCategory_master:{:.2}", self.audio.master);
        let _ = writeln!(out, "soundCategory_music:{:.2}", self.audio.music);
        let _ = writeln!(out, "soundCategory_record:{:.2}", self.audio.records);
        let _ = writeln!(out, "soundCategory_weather:{:.2}", self.audio.weather);
        let _ = writeln!(out, "soundCategory_block:{:.2}", self.audio.blocks);
        let _ = writeln!(out, "soundCategory_hostile:{:.2}", self.audio.hostile);
        let _ = writeln!(out, "soundCategory_neutral:{:.2}", self.audio.neutral);
        let _ = writeln!(out, "soundCategory_player:{:.2}", self.audio.players);
        let _ = writeln!(out, "soundCategory_ambient:{:.2}", self.audio.ambient);
        let _ = writeln!(out, "soundCategory_voice:{:.2}", self.audio.voice);
        let _ = writeln!(out, "soundCategory_ui:{:.2}", self.audio.ui);
        for action in KeyAction::ALL {
            let _ = writeln!(
                out,
                "{}:{}",
                action.options_key(),
                self.keybinds.get(action)
            );
        }
        out
    }
}

fn parse_vol(val: &str, out: &mut f32) {
    if let Ok(v) = val.parse::<f32>()
        && v.is_finite()
    {
        *out = v.clamp(0.0, 1.0);
    }
}

/// Live asynchronous ping status for a Multiplayer server entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ServerPingState {
    #[default]
    Unknown,
    Pinging,
    Online {
        motd: String,
        players_online: i32,
        players_max: i32,
        latency_ms: u64,
        protocol: i32,
    },
    Offline(String),
}

/// Saved Multiplayer server record (`servers.dat`-style local storage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerListEntry {
    pub name: String,
    pub address: String,
    pub ping: ServerPingState,
}

impl ServerListEntry {
    pub fn new(name: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            name: sanitize_field(&name.into()),
            address: sanitize_field(&address.into()),
            ping: ServerPingState::Unknown,
        }
    }
}

/// Parses a `servers.dat`-style line-based server list (`name\taddress` per line).
pub fn parse_server_list(text: &str) -> Vec<ServerListEntry> {
    let mut list = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, addr)) = line.split_once('\t') {
            let name = sanitize_field(name);
            let addr = sanitize_field(addr);
            if !addr.is_empty() {
                list.push(ServerListEntry::new(
                    if name.is_empty() { addr.clone() } else { name },
                    addr,
                ));
            }
        }
    }
    list
}

/// Serializes saved servers into a clean `servers.dat` local text format.
pub fn serialize_server_list(servers: &[ServerListEntry]) -> String {
    let mut out = String::from("# Solara-Ground servers.dat (name<TAB>address)\n");
    for s in servers {
        let name = sanitize_field(&s.name);
        let addr = sanitize_field(&s.address);
        if !addr.is_empty() {
            let _ = writeln!(out, "{name}\t{addr}");
        }
    }
    out
}

/// Singleplayer world metadata entry stored in `<worlds_dir>/<folder>/world.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SingleplayerWorldEntry {
    pub folder_name: String,
    pub display_name: String,
    pub seed: String,
    pub gamemode: String,
    pub difficulty: String,
}

impl SingleplayerWorldEntry {
    pub fn parse_meta(folder_name: &str, text: &str) -> Self {
        let mut entry = Self {
            folder_name: folder_name.to_string(),
            display_name: folder_name.to_string(),
            seed: String::new(),
            gamemode: "survival".into(),
            difficulty: "normal".into(),
        };
        for raw in text.lines() {
            let Some((k, v)) = raw.trim().split_once(':') else {
                continue;
            };
            match k.trim() {
                "name" if !v.trim().is_empty() => entry.display_name = sanitize_field(v),
                "seed" => entry.seed = sanitize_field(v),
                "gamemode" if !v.trim().is_empty() => {
                    entry.gamemode = sanitize_field(v).to_ascii_lowercase();
                }
                "difficulty" if !v.trim().is_empty() => {
                    entry.difficulty = sanitize_field(v).to_ascii_lowercase();
                }
                _ => {}
            }
        }
        entry
    }

    pub fn to_meta_txt(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "name:{}", sanitize_field(&self.display_name));
        let _ = writeln!(out, "seed:{}", sanitize_field(&self.seed));
        let _ = writeln!(out, "gamemode:{}", sanitize_field(&self.gamemode));
        let _ = writeln!(out, "difficulty:{}", sanitize_field(&self.difficulty));
        out
    }
}

/// Converts a user-supplied world name into a safe filesystem folder name (no path traversal).
pub fn sanitize_world_folder_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len().min(32));
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if ch == ' ' && !out.ends_with('_') {
            out.push('_');
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "new_world".into()
    } else {
        trimmed
    }
}

fn sanitize_field(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && c != '\t')
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_txt_round_trips_and_clamps_invalid_values() {
        let mut opts = ClientOptions {
            render_distance: 16,
            fov_deg: 90.0,
            gui_scale: 2,
            vsync: true,
            max_fps: 144,
            mouse_sensitivity: 0.75,
            ..Default::default()
        };
        opts.audio.master = 0.8;
        opts.audio.music = 0.35;
        opts.keybinds
            .set(KeyAction::Forward, "key.keyboard.i".into());

        let serialized = opts.to_options_txt();
        let parsed = ClientOptions::parse_options_txt(&serialized);
        assert_eq!(parsed.render_distance, 16);
        assert!((parsed.fov_deg - 90.0).abs() < 0.01);
        assert_eq!(parsed.gui_scale, 2);
        assert!(parsed.vsync);
        assert_eq!(parsed.max_fps, 144);
        assert!((parsed.mouse_sensitivity - 0.75).abs() < 0.01);
        assert!((parsed.audio.master - 0.8).abs() < 0.01);
        assert!((parsed.audio.music - 0.35).abs() < 0.01);
        assert_eq!(parsed.keybinds.forward, "key.keyboard.i");

        // Malformed / out-of-range values never panic and clamp cleanly
        let broken = "renderDistance:255\nfov:NaN\nmaxFps:9999\nguiScale:0\nnot_a_pair\n";
        let clamped = ClientOptions::parse_options_txt(broken);
        assert_eq!(clamped.render_distance, 32);
        assert_eq!(clamped.fov_deg, 75.0);
        assert_eq!(clamped.max_fps, 260);
        assert_eq!(clamped.gui_scale, 1);
    }

    #[test]
    fn server_list_and_world_folder_sanitize_round_trip() {
        let servers = vec![
            ServerListEntry::new("Local Solara-Sky", "127.0.0.1:25565"),
            ServerListEntry::new("SMP\tBad\n", "play.example.com:25565"),
        ];
        let raw = serialize_server_list(&servers);
        let parsed = parse_server_list(&raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Local Solara-Sky");
        assert_eq!(parsed[0].address, "127.0.0.1:25565");
        assert_eq!(parsed[1].name, "SMPBad");

        assert_eq!(sanitize_world_folder_name("../My World!!"), "my_world");
        assert_eq!(sanitize_world_folder_name("   ...  "), "new_world");
    }
}
