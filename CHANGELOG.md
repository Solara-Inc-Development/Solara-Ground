# CHANGELOG.md — Solara-Ground Development History

All notable milestones, architectural additions, and verified changes in `Solara-Ground` are documented in this file.

---

## [Phase 20 — Boat, Minecart & Rail Meshes, Mount Controls/Jump Bar/Chest UI, Leads & 3D Fishing Bobber + Line] — 2026-12-15
### Added
- Extended `crates/ground-data/src/lib.rs` with `entity_hitbox` entries for all Boats/Chest Boats, Minecarts, Equine mounts (`HORSE`, `DONKEY`, `MULE`), `FISHING_BOBBER`, and `LEASH_KNOT` plus `is_boat_entity_type`, `is_chest_boat_entity_type`, `is_minecart_entity_type`, `is_equine_entity_type`, and `is_horse_armor_item`.
- Upgraded `crates/ground-protocol/src/config_play.rs` with MC `26.3` `MOUNT_SCREEN_OPEN` (`0x2A`), `MOVE_VEHICLE` (`s2c 0x3A`, `c2s 0x22`), `SET_ENTITY_LINK` (`0x66`), `SET_EQUIPMENT` (`0x68`), `SET_PASSENGERS` (`0x6D`), `PADDLE_BOAT` (`0x23`), `PLAYER_COMMAND` (`0x2A`: jump & open mount inventory), `InitialPlayBootstrap` initial links/equipment/passengers sync, and `EntityMetadataUpdate` Boat/FishingHook/Horse fields + round-trip tests.
- Added procedural 3D rail models (`rail`, `powered_rail`, `detector_rail`, `activator_rail` across straight, curved, and ascending shapes + powered tint) in `crates/ground-world/src/block_models.rs` and marked rails non-solid/passable in `physics.rs`.
- Added `ContainerMenuKind::Mount { columns }`, live **Mount Jump Charge Bar**, and riding control hints in `crates/ground-ui/src/hud_layout.rs`.
- Added 3D Boats (wood-tinted hull, animated oars, Chest Boat box), Minecarts (iron tub, wheels & Chest/Furnace/TNT/Hopper cargo), Equine models (`Horse` coat variants, `Donkey`/`Mule` long ears & saddlebags, leather saddle & copper..netherite horse armor), `FISHING_BOBBER`, `LEASH_KNOT`, and 3D `rope_target` fishing line / catenary leash ropes in `crates/ground-render/src/lib.rs` (`OpenMountScreen`, `MountHud`, `OpenMountInventory`).
- Wired interactive Boat paddling/steering, Equine jump charge (`Space`) + `E` mount chest + `Shift` dismount, Fishing Rod cast/reel even over air/water, and Phase 20 Section 13 live E2E assertions (`rail`+`detector_rail`+`Minecart`, `OakBoat`+`PADDLE_BOAT`, `FishingRod` cast/reel, `/spawnmob horse` tame + saddle/armor `SET_EQUIPMENT` + `MOUNT_SCREEN_OPEN` + `LEAD` `SET_ENTITY_LINK`) in `crates/ground-client/src/main.rs` (`41/41` tests + all 5 live E2E modes passing, `0` warnings across both feature sets).

---

## [Phase 19 — Brewing Stand GUI, All `40` Effect Icons, Splash/Lingering Clouds & Tipped Arrows] — 2026-12-15 (`a6bd223`)
### Added
- Expanded `crates/ground-data/src/lib.rs` with `mob_effect_badge` covering all `40/40` MC `26.3` `Registries.MOB_EFFECT` entries (`0..=39`), `potion_color_and_name` covering all `46/46` `Registries.POTION` definitions (`0..=45`), and `entity_hitbox` entries for `SPLASH_POTION`, `LINGERING_POTION`, and `AREA_EFFECT_CLOUD`.
- Expanded `crates/ground-effects/src/lib.rs` and wired into `ground-world` (`PlayerBody::step_with_effects`, `ClientMiningTracker::step_with_effect_mult`) & `ground-client` for `Speed`/`Slowness` movement scaling, `Jump Boost` jump velocity, `Slow Falling` reduced gravity, `Haste`/`Conduit Power`/`Mining Fatigue` mining speed, and `Blindness`/`Darkness` detection.
- Upgraded `crates/ground-protocol/src/config_play.rs` with `DATA_COMPONENT_POTION_CONTENTS_ID=53` (`potion_id`, `custom_potion_color`, potion glint), `skip_mob_effect_details`, and `EntityMetadataUpdate` serializers `3`/`7`/`8`/`9` (`cloud_radius`, `cloud_waiting`, `cloud_color`, `arrow_effect_color`, `item_potion`, `invisible`, `glowing`) with round-trip tests.
- Added procedural 3D `brewing_stand` model in `crates/ground-world/src/block_models.rs`, potion splash bursts & swirling area cloud emitters (`LEVEL_EVENT 2002`) in `crates/ground-particles/src/lib.rs`, interactive `ContainerMenuKind::BrewingStand` (`menu_type=11`, `5` station slots, Blaze Powder fuel bar, brewing progress arrow & potion tooltips) in `crates/ground-ui/src/hud_layout.rs`, and `SPLASH_POTION` / `LINGERING_POTION` / `AREA_EFFECT_CLOUD` / tinted `ARROW` 3D rendering in `crates/ground-render/src/lib.rs`.
- Wired `ContainerData` for Brewing Stand (`0..=3`), `LEVEL_EVENT(2002)` splash particles, effect physics/mining multipliers, potion drinking/throwing `USE_ITEM`, and Phase 19 Section 12 live E2E assertions in `crates/ground-client/src/main.rs` (`41/41` tests + all 5 live E2E modes passing, `0` warnings across both feature sets).

---

## [Phase 18 — Stage 1 Finale: Enchanting, Anvil & Grindstone Screens, Glint Shader, XP Orbs, Crop Stages & Baby Mob Models] — 2026-12-14 (`0dced4a`)
### Added
- Upgraded `crates/ground-protocol/src/config_play.rs` with `DecodedItemStack` (decoding MC `26.3` `DATA_COMPONENT_TYPE` `damage=3`, `custom_name=6`, `enchantments=13`, `repair_cost=19`, `glint_override=21`, `stored_enchantments=45`, `has_glint()`), `EntityMetadataUpdate` (`DATA_BABY_ID=16`, Sheep `DATA_WOOL_ID=18`, `EXPERIENCE_ORB` `DATA_VALUE=8`), `PlayServerEvent::EntityEvent`, and encoders `encode_container_button_click` (`0x11`), `encode_rename_item` (`0x31`), and `encode_interact_entity` (`0x1A`) with round-trip tests.
- Added procedural non-cube models in `crates/ground-world/src/block_models.rs` for all crop growth stages (`wheat`/`carrots`/`potatoes` `0..=7`, `beetroots` `0..=3`), `farmland` (`moisture=0..=7`), `enchanting_table`, `anvil`/`chipped_anvil`/`damaged_anvil`, and `grindstone`; marked crops passable in `physics.rs` and `0.0` hardness in `mining.rs`.
- Added `spawn_love_hearts` and `spawn_bonemeal_sparkles` in `crates/ground-particles/src/lib.rs`.
- Extended `crates/ground-ui/src/hud_layout.rs` with `ContainerMenuKind::{Enchantment, Anvil, Grindstone}`, `ContainerExtraHit::{EnchantButton, AnvilRenameBox}`, `UiSlotDisplay` inline enchantments/custom_name/glint, animated purple slot glint shimmer (`push_slot_enchant_glint`), multi-line enchantment tooltips (`format_enchantment_line`), interactive Enchanting 3-offer cards, editable Anvil rename box + XP cost banner, and Grindstone layout.
- Added GPU `glint_pipeline` (`crates/ground-render/src/glint.wgsl` scrolling dual-wave additive violet shimmer shader), glowing 3D `EXPERIENCE_ORB` entity (`entity_type=50`), baby mob scaling (`0.50x` body, `0.78x` head) for Pig/Cow/Sheep/Chicken, sheared Sheep rendering, `ContainerData` dispatch for Enchanting (`0..=9`)/Anvil (`0`)/Furnace (`0..=3`), Enchanting offer button clicks, and live Anvil rename input in `crates/ground-render/src/lib.rs`.
- Wired mob right-click `c2s::INTERACT`, `ContainerButtonClick`, `RenameItem`, `EntityEvent(18)`, `LevelEvent(1505)`, and Phase 18 Section 11 live E2E assertions (Enchanting Table -> Anvil Rename -> Grindstone XP Orb -> Hoe Tilling -> Crop Planting -> Bone Meal) in `crates/ground-client/src/main.rs` (`41/41` tests + all 5 live E2E modes passing).

---

## [Phase 17 — Title Screen, Singleplayer Local Server Launch, Multiplayer List, `options.txt` & Full `F3` Screen] — 2026-12-14 (`ee1dc46`)
### Added
- Added `crates/ground-ui/src/options.rs` implementing panic-free Minecraft-compatible `options.txt` (`key:value`) parsing/serialization (`renderDistance`, `fov`, `guiScale`, `enableVsync`, `maxFps`, `mouseSensitivity`, `soundCategory_*`, and `12` bindable `KeyAction`s), `servers.dat` local server list persistence, and `SingleplayerWorldEntry` metadata + safe folder sanitization.
- Added `crates/ground-ui/src/menus.rs` (`AppScreen`, `MenuState`, `MenuHitAction`, `OptionsTab`, `build_menu_ui_vertices`, `hit_test_menu`, `hit_test_pause_menu`) rendering the Title Screen, Singleplayer world list & Create World form, Multiplayer server list with live ping telemetry, Add/Edit Server & Direct Connect forms, tabbed Options (`VIDEO` / `AUDIO` / `CONTROLS` with interactive keybind rebinding), Connecting screen, and clickable `Esc` Pause menu.
- Added `F3DebugInfo` and a full two-column Vanilla-style `F3` Debug Overlay in `crates/ground-ui/src/hud_layout.rs` displaying FPS/frametime, VSync/FPS cap, visible/total sections, XYZ/block/chunk coords, cardinal facing + yaw/pitch, sky/block light, biome, day clock, display/FOV/render distance, and targeted block state properties (`state_properties_buf`).
- Added `crates/ground-client/src/local_server.rs` (`find_local_server_binary`, `scan_singleplayer_worlds`, `create_singleplayer_world`, `delete_singleplayer_world` with path-traversal guards, and `LocalServerProcess`) spawning a locally installed `solara-sky --singleplayer-local <port>` binary bound strictly to `127.0.0.1` with zero server code inside `solara-ground`.
- Wired live Options application (FOV, VSync `PresentMode`, Max FPS pacing, Mouse Sensitivity, Audio `CategoryVolumes`, and configurable Keybinds), async Multiplayer server pinging, and the interactive menu/session supervisor in `ground-render` and `ground-client` (`40/40` tests + all 5 live E2E modes passing).

---

## [Phase 16 — Pure-Rust `.ogg` Streaming 3D Audio (`sounds.json`) & `64x64` Skins/Capes] — 2026-12-07 (`d009390`..`c23ad23`)
### Added
- Added `SoundSource`, `SoundHolder`, `decode_sound_packet` (`0x77`), `decode_sound_entity_packet` (`0x76`), and `ProfileProperty` preservation inside `decode_player_info_update` (`0x47`) in `crates/ground-protocol/src/config_play.rs`.
- Upgraded `crates/ground-audio` with pure-Rust OGG Vorbis decoding (`lewton` via `catalog.rs`), `minecraft/sounds.json` catalog parser & weighted event picker, linear sample-rate resampling, polyphonic 32-voice spatial stereo mixer (`mixer.rs`), and `CategoryVolumes` (`Master`, `Music`, `Records`, `Weather`, `Blocks`, `Hostile`, `Neutral`, `Players`, `Ambient`, `Voice`, `Ui`) with clean-room 16-bit PCM fallback when Mojang assets are absent.
- Added `crates/ground-world/src/skins.rs` to decode Mojang base64 `textures` profile properties, enforce strict `https://textures.minecraft.net/texture/...` host allowlisting, asynchronously download and decode `64x64` skins (auto-upgrading legacy `64x32` skins) + `64x32` capes, and synthesize clean-room UUID-seeded default `64x64` skins.
- Added `crates/ground-render/src/{player_skin.rs,skin.wgsl}` (`skin_pipeline`) rendering `64x64` classic (`4px` arms) and slim (`3px` arms) player models with outer second layers (hat, jacket, sleeves, pants) and back `64x32` capes, and wired live `SOUND`/`SOUND_ENTITY` playback + non-blocking skin fetching in `ground-client` (`35/35` tests + all 4 live E2E smoke modes passing).

---

## [Phase 15 — Sloped Flowing Fluids, Translucent Pass, Underwater Fog, Oxygen HUD & Buckets] — 2026-12-07 (`60faeaa`)
### Added
- Added `LAYER_LAVA`, `LAYER_FIRE`, procedural animated lava frames, `fire_0` tile, and `water_still_tile` / `water_flow_tile` / `lava_still_tile` / `lava_flow_tile` helpers in `crates/ground-world/src/assets.rs`.
- Added `StateVisual::Fluid { is_lava, level }`, `FluidTileIds`, and crossed-plane `fire`/`soul_fire` fallback quads in `crates/ground-world/src/block_models.rs`.
- Upgraded `crates/ground-world/src/mesh.rs` with Pass 3 Sloped Cellular Fluid Mesher (`fluid_corner_height`, `fluid_flow_vector`, `rotated_fluid_top_uvs`, `waterlogged=true` fluid volume, emissive `lava`/`fire` `15` light, and separated `translucent_vertices`/`translucent_indices`).
- Added `translucent_pipeline` (`depth_write_enabled: false`, `cull_mode: None`) with per-frame back-to-front section sorting, underwater ocean-blue fog, and in-lava molten-orange fog in `crates/ground-render/src/lib.rs`.
- Added `10` Oxygen Air Bubbles (`air_supply`), underwater/lava screen tint, and animated on-fire flame screen overlay in `crates/ground-ui/src/hud_layout.rs`, plus `decode_entity_metadata_partial` (`on_fire` + `air_supply`) in `ground-protocol`, fluid-source bucket raycast (`raycast_blocks_with_fluids`), flowing water push, and lava drag/buoyancy in `ground-world/src/physics.rs` (`31/31` tests + all 4 live E2E smoke modes passing).

---

## [Phase 14 — Runtime JSON `blockstates`/`models` Mesher, Stitched `.mcmeta` Atlas, Biome Tinting & Smooth Lighting (AO)] — 2026-12-06 (`b12c695`)
### Added
- Extended `tools/mc-codegen` and `crates/ground-world/src/generated_blocks.rs` with `117` deduplicated alphabetical `PROPERTY_SCHEMAS` across all `1,286` blocks (`35,723` states) plus zero-allocation `state_property`, `state_properties_buf`, and `with_state_property`.
- Added `crates/ground-world/src/block_models.rs` (`BlockModelRegistry`, `StateVisual`) loading `assets/minecraft/blockstates/*.json` (`variants`, `multipart` `AND`/`OR`, weighted selectors, `x`/`y` rotations, `uvlock`) and `models/block/*.json` (parent inheritance, cuboids, `-45..+45°` axis rotations, UVs, `cullface`, `tintindex`) at runtime from `--assets-dir`, with clean-room procedural non-cube geometry fallback (stairs, slabs, fences, walls, panes, doors, trapdoors, standing/wall torches, hanging/standing lanterns, single/double chests, beds, ladders).
- Upgraded `crates/ground-world/src/assets.rs` with a stitched `256 x H` 2D `BlockTextureAtlas` (up to `2,048` `16x16` block tiles), multi-frame `.png.mcmeta` animation parser & tick scheduler (`step_animations`), and `BiomeColormaps` (`colormap/{grass,foliage}.png` + MC `26.3` `0..66` biome table + `4x4x4` chunk biome decoding).
- Upgraded `crates/ground-world/src/mesh.rs`, `crates/ground-render/src/voxel.wgsl`, and `crates/ground-render/src/lib.rs` to a `16`-byte cache-line-aligned `PackedVoxelVertex` (`Uint32x4`) dual-path 2D greedy full-cube + non-cube model mesher with 4-sample per-vertex smooth lighting, anisotropic corner AO, `textureLoad` stitched 2D atlas sampling, and live `TexelCopyTextureInfo` animated tile updates.
- Added sub-block DDA `hit_cursor` (`[f32; 3]`) in `ground-world/src/physics.rs` and `encode_use_item_on_cursor` in `ground-protocol/src/config_play.rs`, expanding automated tests to **`31/31`** passing (`0` warnings across default & `--all-features`) + live Phase 14 E2E verification.

---

## [Phase 13 — Interactive Recipe Book Sidebar & `PLACE_RECIPE` Auto-Fill] — 2026-12-02 (`0612982`)
### Added
- Added MC `26.3` (`777`) Recipe Book protocol codecs in `ground-protocol/src/config_play.rs`: `encode_place_recipe`, `encode_recipe_book_change_settings`, `encode_recipe_book_seen_recipe`, `read_slot_display`, `read_recipe_display`, and `PlayServerEvent::{RecipeBookSettings, RecipeBookAdd, RecipeBookRemove, PlaceGhostRecipe}` plus round-trip unit tests.
- Added `RecipeBookModel`, `RecipeBookEntryUi`, `RecipeBookHitAction`, `[RB]` toggle button, sidebar layout (search box, craftable toggle, 5 category tabs, `4x5` paginated recipe grid, ghost slot overlays) and hit-testing in `ground-ui/src/hud_layout.rs`.
- Wired Recipe Book events, mouse/keyboard search & click-to-fill actions in `ground-render/src/lib.rs` and `ground-client/src/main.rs`.
- Expanded `--multiplayer-smoke` with live `c2s::PLACE_RECIPE` auto-fill verification and confirmed **`28/28`** tests + `--ping`, `--headless-smoke`, `--gameplay-smoke`, and `--multiplayer-smoke` passing (`0` clippy warnings across default & `--all-features`).

---

## [Phase 12 — Interactive Mouse Container GUIs (`OPEN_SCREEN` / `CONTAINER_CLICK`)] — 2026-12-02 (`44c4738`)
### Added
- Added MC `26.3` (`777`) container protocol codecs in `ground-protocol/src/config_play.rs`: `encode_container_close`, `encode_container_click` (`PICKUP`, `QUICK_MOVE`, `SWAP`, `CLONE`, `THROW`, `QUICK_CRAFT`, `PICKUP_ALL`), `read_optional_item_stack`, and `PlayServerEvent::{OpenScreen, ContainerSetContent, ContainerSetSlot, ContainerSetData, ContainerClose}` plus round-trip unit tests.
- Added `ContainerMenuKind`, `ContainerWindowModel`, `container_slot_rects`, `hit_test_container_slot`, `is_inside_container_panel`, and section `6b` rendering (Furnace/Smoker/Blast Furnace flame & cook bars, slot hover highlight, tooltips, and floating cursor item) in `ground-ui/src/hud_layout.rs`.
- Added interactive container mouse/keyboard state machine in `ground-render/src/lib.rs` and wired `ClientWindowAction::{ContainerClick, ContainerClose}` + server `OpenScreen` / `ContainerSet*` / `ContainerClose` events in `ground-client/src/main.rs`.
- Expanded `--multiplayer-smoke` with live `OPEN_SCREEN` + `CONTAINER_CLICK` (`3x3` Crafting Table) + `CONTAINER_CLOSE` E2E verification and verified **`28/28`** tests + `--ping`, `--headless-smoke`, `--gameplay-smoke`, and `--multiplayer-smoke` passing (`0` clippy warnings across default & `--all-features`).

---

## [Phase 11 — Mining Progress, `0..=9` Crack Overlay, Durability Bars & `Shift` Ledge-Guard] — 2026-12-02 (`bea95e7`)
### Added
- Added `crates/ground-world/src/mining.rs` (`ClientMiningTracker`, block hardness, tool tier/speed multipliers, water/air penalties, and `0..=9` crack-stage calculation) wired into `ground-client` to emit `START_DESTROY_BLOCK` / `ABORT_DESTROY_BLOCK` / `STOP_DESTROY_BLOCK` while LMB is held (Creative remains instant).
- Added 3D progressive `0..=9` block crack overlay rendering in `ground-render` (`push_block_crack_overlay`) for both local mining and remote `s2c::BLOCK_DESTRUCTION` (`0x05`) events.
- Added `item_max_durability` & `item_tool_spec` in `ground-data`, `minecraft:damage` (`id = 3`) component decoding in `ground-protocol`, and `green -> yellow -> red` durability bars in `ground-ui` (`durability_bar_color_and_ratio`) across hotbar and `E` inventory slots.
- Added `ShiftLeft` Survival sneaking in `ground-world/src/physics.rs` (`1.5 m` crouch hitbox with ceiling check, smooth `1.62 -> 1.27 m` eye height, `0.30x` speed, `on_ground` ledge-guard) plus `c2s::PLAYER_INPUT` (`0x2B`) and `s2c::SET_ENTITY_DATA` (`0x65`) crouch pose rendering.
- Expanded test suite to **`28/28`** passing tests (`0` warnings across default online-only and `--all-features` clippy).

---

## [Unreleased — 45-Phase Playable-First Master Plan] — 2026-11-29
### Changed
- Re-planned the roadmap from `Phase 0–30` to `Phase 0–45`, grouped into `7` stages (`Stage 0`–`Stage 6`). Stage 1 (`Phases 11–18`) now targets a fully playable client first.
- Rewrote `PHASES.md` and `ROADMAP.md`; updated `README.md`, `FEATURES.md`, `TESTING.md`; added ADR-006 to ADR-008 in `DECISIONS.md`.
- Documentation only — no source code changes.

---

## [Unreleased — Phase 10 Baseline + Full Documentation Suite] — 2026-11-28
### Added
- Added complete public documentation suite (`ARCHITECTURE.md`, `DECISIONS.md`, `FEATURES.md`, `PHASES.md`, `ROADMAP.md`, `SECURITY.md`, `BRANDING.md`, `CHANGELOG.md`, `TESTING.md`) and updated `README.md` doc links.

---

## [Phase 10 — Potion Effect HUD, Speed Boost, Night Vision & Beds] — 2026-11-28 (`ab456e7`)
### Added
- Created crate #11 `crates/ground-effects` (`src/lib.rs`) tracking active `Speed`, `Strength`, `Regeneration`, `Resistance`, and `Night Vision` buffs (`s2c::UPDATE_MOB_EFFECT` `0x87` & `s2c::REMOVE_MOB_EFFECT` `0x4F`).
- Added top-right HUD potion effect badges with live countdown timers, `Speed` `1.20x` walk/sprint multiplier, `Night Vision` sky/sunlight shader boost, and `red_bed`/`white_wool` block colors.
- Expanded test suite to **`24/24`** passing tests; verified green on Linux & Windows CI (`Run 46103336962`).

---

## [Phase 9 — Armor HUD, XP Bar, 3D Flying Arrows, Ladders & Open Doors] — 2026-11-28 (`426505c`)
### Added
- Created crate #10 `crates/ground-progression` (`src/lib.rs`) for equipped Leather/Iron/Diamond armor defense (`SET_PLAYER_INVENTORY` slots `36..=39`) and player XP (`s2c::SET_EXPERIENCE` `0x69`).
- Rendered `10` Silver Armor HUD icons, green XP progress bar + level counter, and `3D` flying `ARROW` models.
- Added `ladder` climbing (`+3.6 m/s` / `-2.0 m/s`), open `oak_door` physics pass-through, and `BowShoot` / `LevelUp` WAV SFX (`23/23` tests).

---

## [Phase 8 — 3D Particles, Weather Rain, Water Swimming, 8 Mobs & `F5` Camera] — 2026-11-28 (`38beb39`)
### Added
- Created crate #9 `crates/ground-particles` (`3D` voxel block-break bursts, melee hit sparks & falling Rain streaks).
- Expanded 3D entity renderer to `8` Overworld mobs (`Pig`, `Cow`, `Sheep`, `Chicken`, `Zombie`, `Skeleton`, `Spider`, `Creeper`), added `5`-biome block colors, water buoyancy & `Space` swimming, and `F5` third-person camera toggle (`21/21` tests).

---

## [Phase 7 — Playable Survival Client, `E` Inventory GUI, `T` Chat Bar, Day/Night Sky & WAV Audio] — 2026-11-27 (`13b3d7a` / `8e0d23b`)
### Added
- Added interactive `E` `36`-slot Inventory & `[1..9]` Quick-Crafting overlay, live `T`/`/` Chat & Command typing bar with `Tab` server auto-complete, dynamic `26.3` `WorldClock` Day/Sunset/Night sky & fog shader, `3D` spinning `ITEM` drop cubes, first-person swinging hand/item, Survival walking (`F` fly toggle), Death/Respawn overlay, and `16`-bit RIFF/WAVE OS audio worker (`19/19` tests).

---

## [Phase 6 — Modular 8-Crate Client, Data Registries, Pixel-Font UI, 3D Mobs & Spatial Audio] — 2026-11-26 (`b1a9f4b`)
### Added
- Split client into modular crates (`ground-data`, `ground-ui`, `ground-audio`, `ground-render`), generated MC `26.3` registries (`1,658` items, `161` entities, `1,991` sounds, `128` particles, `40` effects), and added `5x7` ASCII pixel-font HUD, `10` Hearts, `10` Hunger icons, initial 3D mobs, 12-edge block outline box, and FPS mouse-look (`19/19` tests).

---

## [Phases 0–5 — Protocol `777`, Online Auth, Greedy Mesher & `wgpu` Mega-Buffer] — 2026-11-25 (`3fc3b23` → `e10a85c`)
### Added
- Initialized standalone `Solara-Ground` Cargo workspace, MC `26.3` (`777`) online-mode protocol (`SessionConfig`), `rayon` parallel chunk decoding + 2D greedy mesher (`8`-byte vertices), single-VBO GPU Mega-Buffer + `multi_draw_indexed_indirect`, `16x16` PNG/procedural 2D texture array, AABB physics, 3D DDA raycasting, atmospheric fog, and Linux/Windows GitHub Actions CI.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
