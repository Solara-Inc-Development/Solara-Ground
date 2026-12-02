# CHANGELOG.md — Solara-Ground Development History

All notable milestones, architectural additions, and verified changes in `Solara-Ground` are documented in this file.

---

## [Phase 13 — Interactive Recipe Book Sidebar & `PLACE_RECIPE` Auto-Fill] — 2026-12-02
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
