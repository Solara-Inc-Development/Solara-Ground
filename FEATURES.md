# FEATURES.md — Solara-Ground Feature Matrix

> **Target Minecraft Version:** Java Edition **`26.3`** (*Wilderness Bound*, Protocol **`777`**)  
> **Current Baseline:** `Phase 16 Complete`

---

## 1. Implemented & Verified Features (`Phases 0–16`)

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

---

## 2. Partially Implemented Mechanics (Scoped for Upcoming Phases)

- **Main Menu & Options GUI:** Interactive audio sliders (`CategoryVolumes` API) and server persistence work cleanly in backend crates; visual Title Screen, Multiplayer server list UI, Options sliders screen, and Singleplayer local-server launch arrive in **Phase 17**.

---

## 3. Planned Features (`Phases 17–45`)

See [PHASES.md](./PHASES.md) and [ROADMAP.md](./ROADMAP.md) for the complete `35`-phase, 6-stage plan to reach **100% Vanilla `26.3` client parity** and extreme Rust/GPU optimization. **Stage 1 (`Phases 11–18`)** makes the client fully playable first: mining & durability, mouse container screens, recipe book, real block models + smooth lighting, fluids, `.ogg` audio & skins, title screen with Singleplayer/Multiplayer, options menu, and enchanting/farming visuals.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
