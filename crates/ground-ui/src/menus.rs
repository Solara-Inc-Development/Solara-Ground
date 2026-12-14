//! Full-screen menus (Title Screen, Singleplayer, Create World, Multiplayer, Add/Edit Server,
//! Direct Connect, Options/Video/Audio/Controls/Keybinds, and Connecting overlay) with
//! unified pixel-space hit-testing for Solara-Ground (Phase 17).

use crate::UiVertex;
use crate::font::{push_rect_px, push_text_px};
use crate::options::{
    AudioOptions, ClientOptions, KeyAction, KeyBindings, ServerListEntry, ServerPingState,
    SingleplayerWorldEntry,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionsTab {
    #[default]
    Video,
    Audio,
    Controls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppScreen {
    #[default]
    Title,
    Singleplayer,
    CreateWorld,
    Multiplayer,
    AddServer {
        editing_idx: Option<usize>,
    },
    DirectConnect,
    Options {
        return_to_game: bool,
        tab: OptionsTab,
    },
    Connecting,
    InGame,
}

/// Complete client menu & settings state rendered by `ground-ui`.
#[derive(Debug, Clone)]
pub struct MenuState {
    pub screen: AppScreen,
    pub options: ClientOptions,
    pub servers: Vec<ServerListEntry>,
    pub selected_server: Option<usize>,
    pub worlds: Vec<SingleplayerWorldEntry>,
    pub selected_world: Option<usize>,
    pub input_primary: String,
    pub input_secondary: String,
    pub active_field: usize,
    pub create_gamemode: u8,
    pub create_difficulty: u8,
    pub rebinding_action: Option<KeyAction>,
    pub status_message: String,
    pub error_message: String,
    pub cursor_px: [f32; 2],
    pub singleplayer_server_found: bool,
    pub anim_time: f32,
}

impl Default for MenuState {
    fn default() -> Self {
        Self {
            screen: AppScreen::InGame,
            options: ClientOptions::default(),
            servers: vec![ServerListEntry::new("Local Solara-Sky", "127.0.0.1:25565")],
            selected_server: Some(0),
            worlds: Vec::new(),
            selected_world: None,
            input_primary: String::new(),
            input_secondary: String::new(),
            active_field: 0,
            create_gamemode: 0,
            create_difficulty: 2,
            rebinding_action: None,
            status_message: String::new(),
            error_message: String::new(),
            cursor_px: [0.0, 0.0],
            singleplayer_server_found: false,
            anim_time: 0.0,
        }
    }
}

impl MenuState {
    pub fn gamemode_str(&self) -> &'static str {
        if self.create_gamemode == 0 {
            "survival"
        } else {
            "creative"
        }
    }

    pub fn difficulty_str(&self) -> &'static str {
        match self.create_difficulty {
            0 => "peaceful",
            1 => "easy",
            2 => "normal",
            _ => "hard",
        }
    }
}

/// Interactive button/row actions produced by clicking anywhere on a menu screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuHitAction {
    // Title
    OpenSingleplayer,
    OpenMultiplayer,
    OpenOptionsFromTitle,
    QuitGame,

    // Singleplayer
    SelectWorld(usize),
    PlaySelectedWorld,
    OpenCreateWorld,
    DeleteSelectedWorld,
    BackToTitle,

    // Create World
    FocusField(usize),
    ToggleCreateGamemode,
    CycleCreateDifficulty,
    ConfirmCreateWorld,
    CancelCreateWorld,

    // Multiplayer
    SelectServer(usize),
    JoinSelectedServer,
    OpenDirectConnect,
    OpenAddServer,
    OpenEditServer,
    DeleteSelectedServer,
    RefreshServers,

    // Add/Edit Server & Direct Connect
    ConfirmSaveServer,
    CancelAddServer,
    ConfirmDirectConnect,
    CancelDirectConnect,

    // Options
    SelectOptionsTab(OptionsTab),
    AdjustRenderDistance(i8),
    AdjustFov(i8),
    CycleGuiScale,
    ToggleVsync,
    CycleMaxFps,
    AdjustAudioSlider(usize, i8),
    AdjustMouseSensitivity(i8),
    StartRebindKey(KeyAction),
    ResetKeybinds,
    OptionsDone,

    // Connecting
    CancelConnecting,

    // Pause menu clickable actions
    PauseResume,
    PauseOptions,
    PauseToggleMode,
    PauseDisconnectToTitle,
    PauseQuit,
}

#[derive(Debug, Clone)]
struct UiButton {
    rect: [f32; 4],
    label: String,
    action: MenuHitAction,
    enabled: bool,
    accent: bool,
}

fn point_in_rect(p: [f32; 2], r: [f32; 4]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

fn draw_button(
    out: &mut Vec<UiVertex>,
    sw: f32,
    sh: f32,
    b: &UiButton,
    cursor: [f32; 2],
    text_scale: f32,
) {
    let hovered = b.enabled && point_in_rect(cursor, b.rect);
    let border = if !b.enabled {
        [45, 50, 60, 220]
    } else if hovered {
        [124, 240, 178, 255]
    } else if b.accent {
        [86, 188, 134, 245]
    } else {
        [72, 82, 102, 235]
    };
    let fill = if !b.enabled {
        [24, 27, 34, 210]
    } else if hovered {
        [52, 68, 88, 248]
    } else if b.accent {
        [34, 62, 52, 244]
    } else {
        [34, 40, 54, 240]
    };
    let text_col = if !b.enabled {
        [120, 128, 142, 220]
    } else if hovered {
        [255, 255, 255, 255]
    } else {
        [232, 238, 248, 255]
    };

    let [x, y, w, h] = b.rect;
    push_rect_px(out, sw, sh, [x - 2.0, y - 2.0, w + 4.0, h + 4.0], border);
    push_rect_px(out, sw, sh, [x, y, w, h], fill);

    let char_w = 6.0 * text_scale;
    let text_w = (b.label.len() as f32) * char_w;
    let tx = x + ((w - text_w) * 0.5).max(8.0);
    let ty = y + ((h - 7.0 * text_scale) * 0.5).max(4.0);
    push_text_px(out, (sw, sh), (tx, ty), text_scale, &b.label, text_col);
}

fn collect_menu_buttons(sw: f32, sh: f32, m: &MenuState) -> Vec<UiButton> {
    let cx = sw * 0.5;
    let cy = sh * 0.5;
    let mut btns = Vec::new();

    match m.screen {
        AppScreen::Title => {
            let bw = 340.0f32;
            let bh = 38.0f32;
            let bx = cx - bw * 0.5;
            let by = cy - 42.0;
            btns.push(UiButton {
                rect: [bx, by, bw, bh],
                label: "SINGLEPLAYER".into(),
                action: MenuHitAction::OpenSingleplayer,
                enabled: true,
                accent: true,
            });
            btns.push(UiButton {
                rect: [bx, by + 50.0, bw, bh],
                label: "MULTIPLAYER".into(),
                action: MenuHitAction::OpenMultiplayer,
                enabled: true,
                accent: true,
            });
            btns.push(UiButton {
                rect: [bx, by + 108.0, bw * 0.48, bh],
                label: "OPTIONS...".into(),
                action: MenuHitAction::OpenOptionsFromTitle,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [bx + bw * 0.52, by + 108.0, bw * 0.48, bh],
                label: "QUIT GAME".into(),
                action: MenuHitAction::QuitGame,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::Singleplayer => {
            let pw = 660.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let list_y = 92.0f32;
            let row_h = 46.0f32;
            for (idx, _w) in m.worlds.iter().take(7).enumerate() {
                btns.push(UiButton {
                    rect: [
                        px + 12.0,
                        list_y + (idx as f32) * (row_h + 6.0),
                        pw - 24.0,
                        row_h,
                    ],
                    label: String::new(),
                    action: MenuHitAction::SelectWorld(idx),
                    enabled: true,
                    accent: false,
                });
            }
            let by = (sh - 86.0).max(460.0);
            let bw = (pw - 36.0) / 4.0;
            btns.push(UiButton {
                rect: [px, by, bw, 36.0],
                label: "PLAY WORLD".into(),
                action: MenuHitAction::PlaySelectedWorld,
                enabled: m.selected_world.is_some(),
                accent: true,
            });
            btns.push(UiButton {
                rect: [px + bw + 12.0, by, bw, 36.0],
                label: "CREATE NEW".into(),
                action: MenuHitAction::OpenCreateWorld,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 2.0 * (bw + 12.0), by, bw, 36.0],
                label: "DELETE".into(),
                action: MenuHitAction::DeleteSelectedWorld,
                enabled: m.selected_world.is_some(),
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 3.0 * (bw + 12.0), by, bw, 36.0],
                label: "BACK".into(),
                action: MenuHitAction::BackToTitle,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::CreateWorld => {
            let pw = 500.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 170.0;
            btns.push(UiButton {
                rect: [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                label: String::new(),
                action: MenuHitAction::FocusField(0),
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 144.0, pw - 48.0, 32.0],
                label: String::new(),
                action: MenuHitAction::FocusField(1),
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 196.0, (pw - 60.0) * 0.5, 34.0],
                label: format!("MODE: {}", m.gamemode_str().to_ascii_uppercase()),
                action: MenuHitAction::ToggleCreateGamemode,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [
                    px + 36.0 + (pw - 60.0) * 0.5,
                    py + 196.0,
                    (pw - 60.0) * 0.5,
                    34.0,
                ],
                label: format!("DIFF: {}", m.difficulty_str().to_ascii_uppercase()),
                action: MenuHitAction::CycleCreateDifficulty,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 260.0, (pw - 60.0) * 0.5, 38.0],
                label: "CREATE & PLAY".into(),
                action: MenuHitAction::ConfirmCreateWorld,
                enabled: true,
                accent: true,
            });
            btns.push(UiButton {
                rect: [
                    px + 36.0 + (pw - 60.0) * 0.5,
                    py + 260.0,
                    (pw - 60.0) * 0.5,
                    38.0,
                ],
                label: "CANCEL".into(),
                action: MenuHitAction::CancelCreateWorld,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::Multiplayer => {
            let pw = 700.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let list_y = 88.0f32;
            let row_h = 48.0f32;
            for (idx, _s) in m.servers.iter().take(7).enumerate() {
                btns.push(UiButton {
                    rect: [
                        px + 12.0,
                        list_y + (idx as f32) * (row_h + 6.0),
                        pw - 24.0,
                        row_h,
                    ],
                    label: String::new(),
                    action: MenuHitAction::SelectServer(idx),
                    enabled: true,
                    accent: false,
                });
            }
            let by1 = (sh - 116.0).max(468.0);
            let by2 = by1 + 42.0;
            let w3 = (pw - 24.0) / 3.0;
            btns.push(UiButton {
                rect: [px, by1, w3, 34.0],
                label: "JOIN SERVER".into(),
                action: MenuHitAction::JoinSelectedServer,
                enabled: m.selected_server.is_some(),
                accent: true,
            });
            btns.push(UiButton {
                rect: [px + w3 + 12.0, by1, w3, 34.0],
                label: "DIRECT CONNECT".into(),
                action: MenuHitAction::OpenDirectConnect,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 2.0 * (w3 + 12.0), by1, w3, 34.0],
                label: "ADD SERVER".into(),
                action: MenuHitAction::OpenAddServer,
                enabled: true,
                accent: false,
            });

            let w4 = (pw - 36.0) / 4.0;
            btns.push(UiButton {
                rect: [px, by2, w4, 34.0],
                label: "EDIT".into(),
                action: MenuHitAction::OpenEditServer,
                enabled: m.selected_server.is_some(),
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + w4 + 12.0, by2, w4, 34.0],
                label: "DELETE".into(),
                action: MenuHitAction::DeleteSelectedServer,
                enabled: m.selected_server.is_some(),
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 2.0 * (w4 + 12.0), by2, w4, 34.0],
                label: "REFRESH".into(),
                action: MenuHitAction::RefreshServers,
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 3.0 * (w4 + 12.0), by2, w4, 34.0],
                label: "BACK".into(),
                action: MenuHitAction::BackToTitle,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::AddServer { .. } => {
            let pw = 480.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 135.0;
            btns.push(UiButton {
                rect: [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                label: String::new(),
                action: MenuHitAction::FocusField(0),
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 144.0, pw - 48.0, 32.0],
                label: String::new(),
                action: MenuHitAction::FocusField(1),
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 206.0, (pw - 60.0) * 0.5, 36.0],
                label: "SAVE SERVER".into(),
                action: MenuHitAction::ConfirmSaveServer,
                enabled: true,
                accent: true,
            });
            btns.push(UiButton {
                rect: [
                    px + 36.0 + (pw - 60.0) * 0.5,
                    py + 206.0,
                    (pw - 60.0) * 0.5,
                    36.0,
                ],
                label: "CANCEL".into(),
                action: MenuHitAction::CancelAddServer,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::DirectConnect => {
            let pw = 480.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 105.0;
            btns.push(UiButton {
                rect: [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                label: String::new(),
                action: MenuHitAction::FocusField(0),
                enabled: true,
                accent: false,
            });
            btns.push(UiButton {
                rect: [px + 24.0, py + 142.0, (pw - 60.0) * 0.5, 36.0],
                label: "JOIN SERVER".into(),
                action: MenuHitAction::ConfirmDirectConnect,
                enabled: true,
                accent: true,
            });
            btns.push(UiButton {
                rect: [
                    px + 36.0 + (pw - 60.0) * 0.5,
                    py + 142.0,
                    (pw - 60.0) * 0.5,
                    36.0,
                ],
                label: "CANCEL".into(),
                action: MenuHitAction::CancelDirectConnect,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::Options { tab, .. } => {
            let pw = 660.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let tw = (pw - 24.0) / 3.0;
            let tabs = [
                ("VIDEO", OptionsTab::Video),
                ("AUDIO", OptionsTab::Audio),
                ("CONTROLS", OptionsTab::Controls),
            ];
            for (i, (lbl, t)) in tabs.iter().enumerate() {
                btns.push(UiButton {
                    rect: [px + (i as f32) * (tw + 12.0), 66.0, tw, 32.0],
                    label: (*lbl).into(),
                    action: MenuHitAction::SelectOptionsTab(*t),
                    enabled: true,
                    accent: *t == tab,
                });
            }

            let y0 = 118.0f32;
            match tab {
                OptionsTab::Video => {
                    let row_h = 36.0f32;
                    let step = 46.0f32;
                    // Render Distance
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0, 36.0, row_h],
                        label: "-".into(),
                        action: MenuHitAction::AdjustRenderDistance(-1),
                        enabled: m.options.render_distance > 2,
                        accent: false,
                    });
                    btns.push(UiButton {
                        rect: [px + pw - 56.0, y0, 36.0, row_h],
                        label: "+".into(),
                        action: MenuHitAction::AdjustRenderDistance(1),
                        enabled: m.options.render_distance < 32,
                        accent: false,
                    });
                    // FOV
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0 + step, 36.0, row_h],
                        label: "-".into(),
                        action: MenuHitAction::AdjustFov(-5),
                        enabled: m.options.fov_deg > 50.0,
                        accent: false,
                    });
                    btns.push(UiButton {
                        rect: [px + pw - 56.0, y0 + step, 36.0, row_h],
                        label: "+".into(),
                        action: MenuHitAction::AdjustFov(5),
                        enabled: m.options.fov_deg < 110.0,
                        accent: false,
                    });
                    // GUI Scale
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0 + 2.0 * step, 176.0, row_h],
                        label: format!("{}X", m.options.gui_scale),
                        action: MenuHitAction::CycleGuiScale,
                        enabled: true,
                        accent: false,
                    });
                    // VSync
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0 + 3.0 * step, 176.0, row_h],
                        label: if m.options.vsync { "ON" } else { "OFF" }.into(),
                        action: MenuHitAction::ToggleVsync,
                        enabled: true,
                        accent: m.options.vsync,
                    });
                    // Max FPS
                    let fps_lbl = if m.options.max_fps >= 260 {
                        "UNLIMITED".to_string()
                    } else {
                        format!("{} FPS", m.options.max_fps)
                    };
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0 + 4.0 * step, 176.0, row_h],
                        label: fps_lbl,
                        action: MenuHitAction::CycleMaxFps,
                        enabled: true,
                        accent: false,
                    });
                }
                OptionsTab::Audio => {
                    for (idx, _lbl) in AudioOptions::SLIDER_LABELS.iter().enumerate() {
                        let ry = y0 + (idx as f32) * 38.0;
                        btns.push(UiButton {
                            rect: [px + pw - 196.0, ry, 34.0, 28.0],
                            label: "-".into(),
                            action: MenuHitAction::AdjustAudioSlider(idx, -1),
                            enabled: true,
                            accent: false,
                        });
                        btns.push(UiButton {
                            rect: [px + pw - 54.0, ry, 34.0, 28.0],
                            label: "+".into(),
                            action: MenuHitAction::AdjustAudioSlider(idx, 1),
                            enabled: true,
                            accent: false,
                        });
                    }
                }
                OptionsTab::Controls => {
                    // Mouse Sensitivity row
                    btns.push(UiButton {
                        rect: [px + pw - 196.0, y0, 34.0, 28.0],
                        label: "-".into(),
                        action: MenuHitAction::AdjustMouseSensitivity(-1),
                        enabled: true,
                        accent: false,
                    });
                    btns.push(UiButton {
                        rect: [px + pw - 54.0, y0, 34.0, 28.0],
                        label: "+".into(),
                        action: MenuHitAction::AdjustMouseSensitivity(1),
                        enabled: true,
                        accent: false,
                    });
                    // 2-column grid for 12 keybinds
                    let col_w = (pw - 24.0) * 0.5;
                    for (idx, &action) in KeyAction::ALL.iter().enumerate() {
                        let col = idx % 2;
                        let row = idx / 2;
                        let bx = px + (col as f32) * (col_w + 16.0) + col_w - 110.0;
                        let by = y0 + 44.0 + (row as f32) * 40.0;
                        let is_rebinding = m.rebinding_action == Some(action);
                        let lbl = if is_rebinding {
                            "PRESS KEY...".into()
                        } else {
                            KeyBindings::short_label(m.options.keybinds.get(action))
                        };
                        btns.push(UiButton {
                            rect: [bx, by, 102.0, 30.0],
                            label: lbl,
                            action: MenuHitAction::StartRebindKey(action),
                            enabled: true,
                            accent: is_rebinding,
                        });
                    }
                    btns.push(UiButton {
                        rect: [px, (sh - 68.0).max(460.0), 170.0, 36.0],
                        label: "RESET DEFAULTS".into(),
                        action: MenuHitAction::ResetKeybinds,
                        enabled: true,
                        accent: false,
                    });
                }
            }

            btns.push(UiButton {
                rect: [cx - 110.0, (sh - 68.0).max(460.0), 220.0, 36.0],
                label: "DONE (SAVE OPTIONS)".into(),
                action: MenuHitAction::OptionsDone,
                enabled: true,
                accent: true,
            });
        }
        AppScreen::Connecting => {
            btns.push(UiButton {
                rect: [cx - 110.0, cy + 44.0, 220.0, 38.0],
                label: "CANCEL / BACK".into(),
                action: MenuHitAction::CancelConnecting,
                enabled: true,
                accent: false,
            });
        }
        AppScreen::InGame => {}
    }

    btns
}

/// Hit-tests clickable buttons inside the in-game `ESC` Pause Menu overlay.
pub fn hit_test_pause_menu(sw: f32, sh: f32, px: [f32; 2]) -> Option<MenuHitAction> {
    let cx = sw * 0.5;
    let cy = sh * 0.5;
    let mw = 390.0f32;
    let mh = 282.0f32;
    let mx = cx - mw * 0.5;
    let my = cy - mh * 0.5;
    let actions = [
        MenuHitAction::PauseResume,
        MenuHitAction::PauseOptions,
        MenuHitAction::PauseToggleMode,
        MenuHitAction::PauseDisconnectToTitle,
        MenuHitAction::PauseQuit,
    ];
    for (idx, action) in actions.into_iter().enumerate() {
        let iy = my + 60.0 + (idx as f32) * 38.0;
        if point_in_rect(px, [mx + 28.0, iy, mw - 56.0, 30.0]) {
            return Some(action);
        }
    }
    None
}

/// Hit-tests the active full-screen menu at pixel position `px`.
pub fn hit_test_menu(sw: f32, sh: f32, m: &MenuState, px: [f32; 2]) -> Option<MenuHitAction> {
    if m.screen == AppScreen::InGame {
        return None;
    }
    for b in collect_menu_buttons(sw, sh, m) {
        if b.enabled && point_in_rect(px, b.rect) {
            return Some(b.action);
        }
    }
    None
}

fn draw_backdrop(out: &mut Vec<UiVertex>, sw: f32, sh: f32, anim: f32) {
    // Clean-room layered twilight voxel panorama backdrop (zero Mojang textures)
    push_rect_px(out, sw, sh, [0.0, 0.0, sw, sh * 0.55], [16, 24, 42, 255]);
    push_rect_px(
        out,
        sw,
        sh,
        [0.0, sh * 0.55, sw, sh * 0.45],
        [12, 18, 28, 255],
    );
    let band_y = sh * 0.52;
    push_rect_px(
        out,
        sw,
        sh,
        [0.0, band_y - 18.0, sw, 36.0],
        [28, 48, 74, 180],
    );

    // Subtle animated voxel hills silhouette
    let cols = 16usize;
    let col_w = sw / (cols as f32);
    for i in 0..cols {
        let phase = (i as f32) * 0.55 + anim * 0.18;
        let h = 48.0 + (phase.sin() * 0.5 + 0.5) * 72.0;
        let x = (i as f32) * col_w;
        push_rect_px(
            out,
            sw,
            sh,
            [x, sh - h, col_w + 1.0, h],
            [20 + (i as u8 % 4) * 3, 34 + (i as u8 % 3) * 4, 38, 230],
        );
        push_rect_px(
            out,
            sw,
            sh,
            [x, sh - h, col_w + 1.0, 5.0],
            [64, 138, 86, 220],
        );
    }
}

fn draw_text_field(
    out: &mut Vec<UiVertex>,
    sw: f32,
    sh: f32,
    rect: [f32; 4],
    label: &str,
    value: &str,
    focused: bool,
) {
    let [x, y, w, h] = rect;
    push_text_px(
        out,
        (sw, sh),
        (x, y - 18.0),
        1.5,
        label,
        [188, 204, 226, 255],
    );
    let border = if focused {
        [120, 240, 178, 255]
    } else {
        [72, 82, 102, 230]
    };
    push_rect_px(out, sw, sh, [x - 2.0, y - 2.0, w + 4.0, h + 4.0], border);
    push_rect_px(out, sw, sh, [x, y, w, h], [14, 18, 26, 248]);
    let disp = if focused {
        format!("{value}_")
    } else {
        value.to_string()
    };
    push_text_px(
        out,
        (sw, sh),
        (x + 8.0, y + 9.0),
        1.6,
        &disp,
        [242, 246, 255, 255],
    );
}

/// Builds 2D vertices for all full-screen menus (Title, Singleplayer, Multiplayer, Options, Connecting).
pub fn build_menu_ui_vertices(sw: f32, sh: f32, m: &MenuState) -> Vec<UiVertex> {
    let mut out = Vec::with_capacity(4096);
    if m.screen == AppScreen::InGame {
        return out;
    }

    let cx = sw * 0.5;
    let cy = sh * 0.5;
    draw_backdrop(&mut out, sw, sh, m.anim_time);
    let buttons = collect_menu_buttons(sw, sh, m);

    match m.screen {
        AppScreen::Title => {
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 210.0, cy - 172.0),
                5.0,
                "SOLARA-GROUND",
                [112, 242, 176, 255],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 208.0, cy - 122.0),
                1.7,
                "RUST CLIENT FOR MINECRAFT: JAVA EDITION 26.3",
                [214, 228, 246, 255],
            );
            for b in &buttons {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 2.0);
            }
            push_text_px(
                &mut out,
                (sw, sh),
                (16.0, sh - 24.0),
                1.4,
                "SOLARA-GROUND 26.3 (PROTOCOL 777) | GPL-3.0",
                [150, 166, 190, 230],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (sw - 340.0, sh - 24.0),
                1.4,
                "NOT AN OFFICIAL MINECRAFT PRODUCT",
                [150, 166, 190, 230],
            );
        }
        AppScreen::Singleplayer => {
            let pw = 660.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 112.0, 26.0),
                2.6,
                "SINGLEPLAYER",
                [112, 242, 176, 255],
            );
            let srv_note = if m.singleplayer_server_found {
                "LOCAL SERVER READY (127.0.0.1 LOOPBACK)"
            } else {
                "INSTALL SOLARA-SKY OR PASS --SERVER-BIN TO PLAY LOCAL WORLDS"
            };
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 8.0, 62.0),
                1.35,
                srv_note,
                if m.singleplayer_server_found {
                    [136, 224, 168, 255]
                } else {
                    [246, 200, 118, 255]
                },
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px, 84.0, pw, (sh - 186.0).max(368.0)],
                [16, 20, 30, 215],
            );

            if m.worlds.is_empty() {
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (cx - 170.0, 210.0),
                    1.8,
                    "NO WORLDS YET - CLICK [CREATE NEW]",
                    [170, 184, 204, 240],
                );
            } else {
                for (idx, w) in m.worlds.iter().take(7).enumerate() {
                    let ry = 92.0 + (idx as f32) * 52.0;
                    let sel = m.selected_world == Some(idx);
                    let border = if sel {
                        [112, 242, 176, 255]
                    } else {
                        [48, 56, 74, 220]
                    };
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [px + 10.0, ry - 2.0, pw - 20.0, 50.0],
                        border,
                    );
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [px + 12.0, ry, pw - 24.0, 46.0],
                        [26, 32, 44, 240],
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + 24.0, ry + 8.0),
                        1.8,
                        &w.display_name.to_ascii_uppercase(),
                        [242, 248, 255, 255],
                    );
                    let meta = format!(
                        "{} | {} | SEED: {}",
                        w.gamemode.to_ascii_uppercase(),
                        w.difficulty.to_ascii_uppercase(),
                        if w.seed.is_empty() { "RANDOM" } else { &w.seed }
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + 24.0, ry + 28.0),
                        1.3,
                        &meta,
                        [168, 184, 208, 240],
                    );
                }
            }
            for b in buttons.iter().filter(|b| !b.label.is_empty()) {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.6);
            }
        }
        AppScreen::CreateWorld => {
            let pw = 500.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 170.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px - 3.0, py - 3.0, pw + 6.0, 326.0],
                [96, 196, 142, 240],
            );
            push_rect_px(&mut out, sw, sh, [px, py, pw, 320.0], [20, 24, 34, 248]);
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 115.0, py + 18.0),
                2.2,
                "CREATE NEW WORLD",
                [112, 242, 176, 255],
            );
            draw_text_field(
                &mut out,
                sw,
                sh,
                [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                "WORLD NAME",
                &m.input_primary,
                m.active_field == 0,
            );
            draw_text_field(
                &mut out,
                sw,
                sh,
                [px + 24.0, py + 144.0, pw - 48.0, 32.0],
                "WORLD SEED (OPTIONAL)",
                &m.input_secondary,
                m.active_field == 1,
            );
            for b in buttons.iter().filter(|b| !b.label.is_empty()) {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.6);
            }
        }
        AppScreen::Multiplayer => {
            let pw = 700.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 102.0, 26.0),
                2.6,
                "MULTIPLAYER",
                [112, 242, 176, 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px, 80.0, pw, (sh - 210.0).max(376.0)],
                [16, 20, 30, 215],
            );

            if m.servers.is_empty() {
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (cx - 175.0, 210.0),
                    1.8,
                    "NO SERVERS SAVED - CLICK [ADD SERVER]",
                    [170, 184, 204, 240],
                );
            } else {
                for (idx, s) in m.servers.iter().take(7).enumerate() {
                    let ry = 88.0 + (idx as f32) * 54.0;
                    let sel = m.selected_server == Some(idx);
                    let border = if sel {
                        [112, 242, 176, 255]
                    } else {
                        [48, 56, 74, 220]
                    };
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [px + 10.0, ry - 2.0, pw - 20.0, 52.0],
                        border,
                    );
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [px + 12.0, ry, pw - 24.0, 48.0],
                        [26, 32, 44, 242],
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + 24.0, ry + 7.0),
                        1.7,
                        &s.name.to_ascii_uppercase(),
                        [242, 248, 255, 255],
                    );
                    let (sub, right, right_col) = match &s.ping {
                        ServerPingState::Unknown => (
                            s.address.clone(),
                            "NOT PINGED".to_string(),
                            [150, 162, 182, 230],
                        ),
                        ServerPingState::Pinging => (
                            s.address.clone(),
                            "PINGING...".to_string(),
                            [244, 212, 120, 255],
                        ),
                        ServerPingState::Online {
                            motd,
                            players_online,
                            players_max,
                            latency_ms,
                            ..
                        } => (
                            if motd.is_empty() {
                                s.address.clone()
                            } else {
                                motd.chars().take(48).collect()
                            },
                            format!("{players_online}/{players_max}  {latency_ms}MS"),
                            [120, 240, 164, 255],
                        ),
                        ServerPingState::Offline(err) => (
                            s.address.clone(),
                            format!("OFFLINE ({})", err.chars().take(18).collect::<String>()),
                            [240, 118, 118, 255],
                        ),
                    };
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + 24.0, ry + 28.0),
                        1.3,
                        &sub.to_ascii_uppercase(),
                        [168, 184, 208, 240],
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + pw - 220.0, ry + 10.0),
                        1.4,
                        &right,
                        right_col,
                    );
                }
            }
            for b in buttons.iter().filter(|b| !b.label.is_empty()) {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.5);
            }
        }
        AppScreen::AddServer { editing_idx } => {
            let pw = 480.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 135.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px - 3.0, py - 3.0, pw + 6.0, 272.0],
                [96, 196, 142, 240],
            );
            push_rect_px(&mut out, sw, sh, [px, py, pw, 266.0], [20, 24, 34, 248]);
            let title = if editing_idx.is_some() {
                "EDIT SERVER"
            } else {
                "ADD SERVER"
            };
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 150.0, py + 18.0),
                2.2,
                title,
                [112, 242, 176, 255],
            );
            draw_text_field(
                &mut out,
                sw,
                sh,
                [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                "SERVER NAME",
                &m.input_primary,
                m.active_field == 0,
            );
            draw_text_field(
                &mut out,
                sw,
                sh,
                [px + 24.0, py + 144.0, pw - 48.0, 32.0],
                "SERVER ADDRESS (HOST:PORT)",
                &m.input_secondary,
                m.active_field == 1,
            );
            for b in buttons.iter().filter(|b| !b.label.is_empty()) {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.6);
            }
        }
        AppScreen::DirectConnect => {
            let pw = 480.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            let py = cy - 105.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px - 3.0, py - 3.0, pw + 6.0, 208.0],
                [96, 196, 142, 240],
            );
            push_rect_px(&mut out, sw, sh, [px, py, pw, 202.0], [20, 24, 34, 248]);
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 120.0, py + 18.0),
                2.2,
                "DIRECT CONNECT",
                [112, 242, 176, 255],
            );
            draw_text_field(
                &mut out,
                sw,
                sh,
                [px + 24.0, py + 76.0, pw - 48.0, 32.0],
                "SERVER ADDRESS (HOST:PORT)",
                &m.input_primary,
                true,
            );
            for b in buttons.iter().filter(|b| !b.label.is_empty()) {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.6);
            }
        }
        AppScreen::Options { tab, .. } => {
            let pw = 660.0f32.min(sw - 40.0);
            let px = cx - pw * 0.5;
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 118.0, 22.0),
                2.5,
                "SOLARA OPTIONS",
                [112, 242, 176, 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px, 108.0, pw, (sh - 190.0).max(344.0)],
                [16, 20, 30, 220],
            );

            let y0 = 118.0f32;
            match tab {
                OptionsTab::Video => {
                    let rows = [
                        (
                            "RENDER DISTANCE",
                            format!("{} CHUNKS", m.options.render_distance),
                        ),
                        (
                            "FIELD OF VIEW (FOV)",
                            format!("{:.0} DEG", m.options.fov_deg),
                        ),
                        ("GUI SCALE", String::new()),
                        ("VSYNC", String::new()),
                        ("MAX FRAMERATE", String::new()),
                    ];
                    for (idx, (lbl, val)) in rows.iter().enumerate() {
                        let ry = y0 + (idx as f32) * 46.0;
                        push_text_px(
                            &mut out,
                            (sw, sh),
                            (px + 20.0, ry + 10.0),
                            1.8,
                            lbl,
                            [230, 238, 250, 255],
                        );
                        if !val.is_empty() {
                            push_text_px(
                                &mut out,
                                (sw, sh),
                                (px + pw - 150.0, ry + 10.0),
                                1.6,
                                val,
                                [130, 236, 178, 255],
                            );
                        }
                    }
                }
                OptionsTab::Audio => {
                    for (idx, (lbl, _k)) in AudioOptions::SLIDER_LABELS.iter().enumerate() {
                        let ry = y0 + (idx as f32) * 38.0;
                        let pct = (m.options.audio.get_slider(idx) * 100.0).round() as u32;
                        push_text_px(
                            &mut out,
                            (sw, sh),
                            (px + 20.0, ry + 7.0),
                            1.6,
                            lbl,
                            [230, 238, 250, 255],
                        );
                        // Slider bar
                        push_rect_px(
                            &mut out,
                            sw,
                            sh,
                            [px + pw - 154.0, ry + 8.0, 92.0, 12.0],
                            [32, 38, 52, 245],
                        );
                        push_rect_px(
                            &mut out,
                            sw,
                            sh,
                            [px + pw - 154.0, ry + 8.0, 92.0 * (pct as f32 / 100.0), 12.0],
                            [96, 214, 152, 255],
                        );
                        push_text_px(
                            &mut out,
                            (sw, sh),
                            (px + 210.0, ry + 7.0),
                            1.5,
                            &format!("{pct}%"),
                            [160, 224, 188, 255],
                        );
                    }
                }
                OptionsTab::Controls => {
                    let sens_pct = (m.options.mouse_sensitivity * 100.0).round() as u32;
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (px + 20.0, y0 + 7.0),
                        1.6,
                        &format!("MOUSE SENSITIVITY: {sens_pct}%"),
                        [230, 238, 250, 255],
                    );
                    let col_w = (pw - 24.0) * 0.5;
                    for (idx, &action) in KeyAction::ALL.iter().enumerate() {
                        let col = idx % 2;
                        let row = idx / 2;
                        let lx = px + 16.0 + (col as f32) * (col_w + 16.0);
                        let ly = y0 + 52.0 + (row as f32) * 40.0;
                        push_text_px(
                            &mut out,
                            (sw, sh),
                            (lx, ly),
                            1.35,
                            action.display_label(),
                            [214, 224, 240, 255],
                        );
                    }
                }
            }
            for b in &buttons {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.5);
            }
        }
        AppScreen::Connecting => {
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - 180.0, cy - 48.0),
                2.2,
                if m.error_message.is_empty() {
                    "CONNECTING TO SERVER..."
                } else {
                    "CONNECTION FAILED"
                },
                if m.error_message.is_empty() {
                    [112, 242, 176, 255]
                } else {
                    [248, 128, 128, 255]
                },
            );
            let msg = if m.error_message.is_empty() {
                &m.status_message
            } else {
                &m.error_message
            };
            push_text_px(
                &mut out,
                (sw, sh),
                (cx - ((msg.len().min(60) as f32) * 4.5), cy - 6.0),
                1.5,
                &msg.to_ascii_uppercase(),
                [230, 236, 248, 255],
            );
            for b in &buttons {
                draw_button(&mut out, sw, sh, b, m.cursor_px, 1.7);
            }
        }
        AppScreen::InGame => {}
    }

    if !m.error_message.is_empty() && m.screen != AppScreen::Connecting {
        push_rect_px(
            &mut out,
            sw,
            sh,
            [cx - 260.0, sh - 36.0, 520.0, 24.0],
            [110, 24, 30, 230],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (cx - 248.0, sh - 30.0),
            1.35,
            &m.error_message.to_ascii_uppercase(),
            [255, 224, 224, 255],
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_options_multiplayer_and_singleplayer_menus_render_and_hit_test() {
        let mut m = MenuState {
            screen: AppScreen::Title,
            singleplayer_server_found: true,
            ..Default::default()
        };
        let title_verts = build_menu_ui_vertices(1280.0, 720.0, &m);
        assert!(title_verts.len() > 600);
        assert_eq!(title_verts.len() % 6, 0);
        // Singleplayer button is centered around (640, 337)
        assert_eq!(
            hit_test_menu(1280.0, 720.0, &m, [640.0, 335.0]),
            Some(MenuHitAction::OpenSingleplayer)
        );
        assert_eq!(
            hit_test_menu(1280.0, 720.0, &m, [640.0, 385.0]),
            Some(MenuHitAction::OpenMultiplayer)
        );

        m.screen = AppScreen::Multiplayer;
        let mp_verts = build_menu_ui_vertices(1280.0, 720.0, &m);
        assert!(mp_verts.len() > 600);
        assert_eq!(mp_verts.len() % 6, 0);

        m.screen = AppScreen::Options {
            return_to_game: false,
            tab: OptionsTab::Controls,
        };
        let opt_verts = build_menu_ui_vertices(1280.0, 720.0, &m);
        assert!(opt_verts.len() > 1000);
        assert_eq!(opt_verts.len() % 6, 0);
    }
}
