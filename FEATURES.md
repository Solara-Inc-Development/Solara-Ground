# FEATURES.md — Solara-Ground Feature Matrix

> **Target Minecraft Version:** Java Edition **`26.3`** (*Wilderness Bound*, Protocol **`777`**)  
> **Current Baseline:** `Stage 2 — Phase 19 Complete (Phases 0–19)`

---

## 1. Implemented & Verified Features (`Phases 0–19`)

### Protocol, Authentication & Asset Safety
- [x] Connects to standard MC `26.3` (`777`) servers (Vanilla, Paper, Purpur, Velocity/BungeeCord, `Solara-Sky`)
- [x] Server List Ping CLI mode (`--ping <host:port>`)
- [x] Online-mode authentication (`SessionConfig` with redacted token debug, RSA key exchange, Mojang `sessionserver` join, `AES-128-CFB8` stream cipher)
- [x] `Configuration` state (`minecraft:core` `26.3` known-pack negotiation, registry & tag sync)
- [x] Runtime local Mojang `16x16` PNG texture resolver (`--assets-dir`) + clean-room procedural color fallback

### Voxel GPU Renderer, Sky & Lighting
- [x] **Phase 14 Runtime JSON Block Models, Stitched `.mcmeta` Atlas, Biome Tinting & Smooth Lighting (AO):** Loads `assets/minecraft/blockstates/*.json` (`variants` + `multipart` `AND`/`OR` + weighted lists + `x`/`y`/`uvlock`) and `models/block/*.json` (parent inheritance, cuboids, `-45..+45°` axis rotations, UVs, `cullface`, `tintindex`) from `--assets-dir` with full procedural non-cube fallback (stairs, slabs, fences, walls, panes, doors, trapdoors, standing/wall torches, hanging/standing lanterns, single/double chests, beds, ladders); stitches up to `2,048` `16x16` block PNGs into a `256 x H` 2D `BlockTextureAtlas` with live `.png.mcmeta` frame animation updates; samples `grass.png`/`foliage.png`/water `BiomeColormaps` from `4x4x4` chunk biomes; and renders dual-path 2D greedy full-cube + non-cube meshes with 4-sample per-vertex smooth lighting & anisotropic corner AO (`16`-byte `PackedVoxelVertex` + `voxel.wgsl`) plus sub-block DDA `hit_cursor` in `c2s::USE_ITEM_ON`
- [x] **Phase 15 Sloped Flowing Fluids, Translucent Pass, Underwater Fog, Oxygen Bubbles & Buckets:** Renders sloped `water`/`lava` (`0..7` & falling `8`) and `waterlogged=true` fluid volumes with 4-corner Vanilla height averaging, flow-direction UV rotation, animated `water`/`lava` tiles, emissive `lava`/`fire` light (`15`), and a back-to-front sorted translucent `Mega-Buffer` pass (`depth_write_enabled: false`, `cull_mode: None`); switches fog to ocean-blue underwater / molten-orange in-lava; renders `10` oxygen air bubbles (`DATA_AIR_SUPPLY_ID`) and animated on-fire screen flames (`FLAG_ON_FIRE`); and supports fluid-source bucket raycasting (`raycast_blocks_with_fluids`), flowing water push, and lava drag/buoyancy
- [x] Single-VBO GPU `Mega-Buffer` + camera frustum culling + `multi_draw_indexed_indirect`
- [x] Dynamic Overworld Day / Sunset / Night sky, horizon fog & sunlight transitions (`26.3` `WorldClock` `SET_TIME`)
- [x] `4`-bit Sky Light + warm Block Light (`torch`, `glowstone`) + live chunk light updates
- [x] `5`-biome block color palette (`Plains`, `Forest`, `Desert`, `Snowy Taiga`, `Rocky Peaks`) + `red_bed` & `white_wool`

### Physics, Camera, 3D Entities & Particles
- [x] FPS mouse-look, Survival `WASD` walking/sprinting, `Space` jumping, `F` fly toggle & `F5` third-person camera
- [x] AABB collision physics, water buoyancy & `Space` swimming, `ladder` climbing/descent & open `oak_door` pass-through
- [x] `3D` DDA block raycasting + `12`-edge block target wireframe box + first-person swinging hand/item
- [x] **Phase 11 Mining, Durability & Sneak:** Survival block-hardness hold timer (`START_DESTROY_BLOCK` / `ABORT_DESTROY_BLOCK` / `STOP_DESTROY_BLOCK`), `0..=9` local & remote (`s2c::BLOCK_DESTRUCTION` `0x05`) 3D crack overlay, `minecraft:damage` (`id = 3`) durability bars (`green -> yellow -> red`) in hotbar & inventory, and `ShiftLeft` sneaking (`1.5 m` crouch hitbox, `1.27 m` eye height, `0.30x` speed, `on_ground` ledge-guard & `c2s::PLAYER_INPUT` `0x2B` sync)
- [x] `3D` multiplayer players, `8` Overworld mob models (`Pig`, `Cow`, `Sheep`, `Chicken`, `Zombie`, `Skeleton`, `Spider`, `Creeper`), spinning `3D` dropped items & flying `3D` Arrows
- [x] `3D` voxel block-break particle bursts (`LEVEL_EVENT` `2001`), melee hit sparks & Overworld falling Rain streaks

### Pixel-Font HUD, Inventory, Chat & Audio
- [x] Clean-room `5x7` ASCII pixel-font HUD (`10` Hearts, `10` Silver Armor icons, `10` Hunger icons, green XP bar + level counter, `9`-slot hotbar with stack counts, crosshair & F3-lite telemetry)
- [x] Top-right Status Potion Effect badges with countdown timers, `Speed` (`1.20x`) movement boost & `Night Vision` bright night shader
- [x] Interactive `E` `36`-slot Inventory + `[X]` hotbar equip + `[1..9]` one-press Survival Quick-Crafting
- [x] **Phase 12 Interactive Mouse Container GUIs:** Decodes `s2c::OPEN_SCREEN` (`0x3C`), `CONTAINER_SET_CONTENT` (`0x12`), `CONTAINER_SET_SLOT` (`0x14`), `CONTAINER_SET_DATA` (`0x13`), and `CONTAINER_CLOSE` (`0x11`); renders interactive pixel-art slots, tooltips, Furnace flame/cook progress bars, and floating cursor stacks for `3x3` Crafting Table, `27`/`54`-slot Chest/Double Chest, Furnace, Smoker, and Blast Furnace, sending `c2s::CONTAINER_CLICK` (`0x12`) (`PICKUP`, `QUICK_MOVE`, `PICKUP_ALL` double-click, `QUICK_CRAFT` drag-split, `THROW`, `SWAP`) and `c2s::CONTAINER_CLOSE` (`0x13`)
- [x] **Phase 13 Interactive Recipe Book Sidebar:** Decodes `s2c::RECIPE_BOOK_SETTINGS` (`0x4D`), `RECIPE_BOOK_ADD` (`0x4B`), `RECIPE_BOOK_REMOVE` (`0x4C`), and `PLACE_GHOST_RECIPE` (`0x40`); renders `[RB]` toggle button + sidebar with search input, craftable-only toggle, 5 category tabs (`ALL`, `EQP`, `BLD`, `RED`, `MSC`), `4x5` paginated recipe grid with craftability borders, ghost slot overlays, and click-to-fill via `c2s::PLACE_RECIPE` (`0x27`) & `c2s::RECIPE_BOOK_CHANGE_SETTINGS` (`0x2F`)
- [x] Live `T`/`/` Chat & Command typing bar with `Tab` server auto-completion, Death/Respawn overlay (`R`), `Esc` Pause menu & pure-Rust `.ogg` Vorbis (`lewton`) + `sounds.json` stereo spatial audio mixer with per-category volumes (`ground-audio`), falling back cleanly to 16-bit PCM synthesis when local Mojang assets are absent
- [x] **Phase 16 Pure-Rust `.ogg` Audio & `64x64` Mojang Skins/Capes:** Decodes MC `26.3` `s2c::SOUND` (`0x77`), `s2c::SOUND_ENTITY` (`0x76`), and `PLAYER_INFO_UPDATE` (`0x47`) `textures` profile properties; resolves weighted `minecraft/sounds.json` events through `LocalMojangAssets`, decodes mono/stereo `.ogg` Vorbis streams cleanly in pure Rust with linear resampling, 3D stereo panning, and `Master`/`Music`/`Ambient`/`Blocks`/`Players`/`Hostile`/`Ui` volume controls; parses base64 Mojang `textures` JSON, enforces strict `https://textures.minecraft.net/texture/...` host allowlisting, upgrades legacy `64x32` skins, and renders `64x64` classic (`4px` arms) and slim (`3px` arms) 3D player models + outer hat/jacket/sleeve/pants layers + `64x32` capes via `skin.wgsl`
- [x] **Phase 17 Title Screen, Singleplayer Local Server Launch, Multiplayer Server List, Options/Keybinds (`options.txt`) & Full `F3` Debug Screen:** Launching `solara-ground` without `--connect` (or with `--menu`) opens the interactive Title Screen (`SINGLEPLAYER`, `MULTIPLAYER`, `OPTIONS...`, `QUIT GAME`); Multiplayer manages a persistent `servers.dat` list with Add/Edit/Delete, Direct Connect, and live async MC `26.3` Status pings (MOTD, player count, latency); Singleplayer manages local `worlds/` (Create/Load/Delete with safe path-traversal guards) and spawns a locally installed `solara-sky` binary bound strictly to `127.0.0.1` (`--singleplayer-local`) with graceful save & shutdown on disconnect; Options persists Video (Render Distance, FOV, GUI Scale, VSync, Max FPS), Audio (Master + 8 category sliders wired live into `ground-audio::CategoryVolumes`), and Controls (Mouse Sensitivity + interactive 12-action keybind remapping) to `options.txt`; clickable `Esc` Pause menu (`Resume`, `Options`, `Mode`, `Disconnect to Title`, `Quit`); and full two-column Vanilla-style `F3` Debug Overlay displaying FPS/frametime, VSync/cap, section culling stats, XYZ/block/chunk coords, facing yaw/pitch, light/biome, day clock, display/FOV/RD, and targeted block state properties
- [x] **Phase 18 Enchanting, Anvil & Grindstone Screens, Glint Shader, XP Orbs, Crop Stages & Baby Mob Models:** Decodes full MC `26.3` `DATA_COMPONENT_TYPE` item components (`damage=3`, `custom_name=6`, `enchantments=13`, `repair_cost=19`, `glint_override=21`, `stored_enchantments=45`), `EntityMetadataUpdate` (`DATA_BABY_ID=16`, Sheep `DATA_WOOL_ID=18`, `EXPERIENCE_ORB` `DATA_VALUE=8`), and `ENTITY_EVENT` (`0x22`), and encodes `CONTAINER_BUTTON_CLICK` (`0x11`), `RENAME_ITEM` (`0x31`), and `INTERACT` (`0x1A`); renders interactive Enchanting Table (`menu_type=13` with 3 clickable offer cards, level badges & enchantment clues), Anvil (`menu_type=8` with editable rename box & green/red XP cost banner), and Grindstone (`menu_type=15`) screens; renders animated purple glint shimmer on hotbar/container slots + multi-line enchantment/custom-name tooltips in `ground-ui` and a dedicated GPU scrolling additive glint shader (`glint.wgsl`) for 3D enchanted held/dropped items; adds procedural non-cube models for all crop stages (`wheat`/`carrots`/`potatoes` `0..=7`, `beetroots` `0..=3`), `farmland` (`moisture=0..=7`), `enchanting_table`, `anvil`/`chipped_anvil`/`damaged_anvil`, and `grindstone`; renders glowing 3D `EXPERIENCE_ORB`s, `0.50x` baby mobs with `0.78x` heads, sheared Sheep models, and love hearts (`ENTITY_EVENT(18)`) + Bone Meal sparkles (`LEVEL_EVENT(1505)`)
- [x] **Phase 19 Brewing Stand GUI, All `40` Effect Icons, Splash/Lingering Clouds & Tipped Arrows:** Full `40`-effect `mob_effect_badge` & `46`-potion `potion_color_and_name` lookup tables in `ground-data`; movement (`Speed`/`Slowness`), jump (`Jump Boost`), fall (`Slow Falling`), mining (`Haste`/`Conduit Power`/`Mining Fatigue`), and vision (`Night Vision`, `Blindness`/`Darkness`) modifiers in `ground-effects`, `ground-world` (`physics.rs` / `mining.rs`), and `ground-client`; interactive `ContainerMenuKind::BrewingStand` (`menu_type=11`, `5` station slots + Blaze Powder fuel bar + brewing countdown progress arrow + dynamic potion tooltips) in `ground-ui` & `ground-render`; `DATA_COMPONENT_POTION_CONTENTS_ID=53` and `EntityMetadataUpdate` serializers (`3`/`7`/`8`/`9`: cloud radius/waiting/color, tipped arrow color, thrown potion item stack, invisible & glowing shared flags) in `ground-protocol`; procedural 3D `brewing_stand` model in `ground-world`; potion splash bursts & swirling area clouds (`LEVEL_EVENT 2002`) in `ground-particles`; and `SPLASH_POTION` / `LINGERING_POTION` / `AREA_EFFECT_CLOUD` / tinted `ARROW` 3D rendering in `ground-render`

---

## 2. Partially Implemented Mechanics (Scoped for Upcoming Phases)

- **Vehicles, Mounts, Dimensions & Launcher Integration:** Boats/minecarts/horses/fishing arrive in **Phase 20**; **Solara Launcher** wiring remains intentionally deferred until **Phase 45**.

---

## 3. Planned Features (`Phases 20–45`)

See [PHASES.md](./PHASES.md) and [ROADMAP.md](./ROADMAP.md) for the complete `46`-phase, 7-stage plan to reach **100% Vanilla `26.3` client parity** and extreme Rust/GPU optimization. **Stage 0 (`Phases 0–10`)**, **Stage 1 (`Phases 11–18`)**, and **Stage 2 Phase 19 (Brewing UI & `40` Effects)** are now **complete**. Remaining **Stage 2 (`Phases 20–25`)** covers Boats/Minecarts/Mounts/Fishing, Nether/End visuals + Wither/Ender Dragon/Elytra, and Advancements/Hardcore/Spectator.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
