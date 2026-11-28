# ROADMAP.md — Solara-Ground Long-Term Roadmap

`Solara-Ground` is engineered in four major stages to deliver **100% Vanilla Minecraft: Java Edition `26.3` client parity** with native Rust + `wgpu` performance on Windows and Linux.

---

## Completed Foundation (`Phases 0–10`) — DONE
- Standard MC `26.3` (`777`) online-mode protocol (`SessionConfig`), `11` modular crates, and `rayon` 2D greedy mesher (`8`-byte vertices) feeding a single-VBO `wgpu` Mega-Buffer (`multi_draw_indexed_indirect`).
- Dynamic Day/Sunset/Night sky & fog (`WorldClock`), `5`-biome block colors, live Torch/Glowstone light, `F5` third-person camera, water swimming, ladder climbing, open doors, `8` 3D mobs, `3D` arrows & drops, `3D` break/hit/rain particles, `5x7` pixel-font HUD (Hearts, Armor, Hunger, XP, Potion Effect badges), `E` Inventory/Quick-Crafting, `T`/`/` Chat + `Tab` completion, and WAV audio.

---

## Stage 1: Core Survival Fidelity, Real Mouse GUIs, Block Models & Fluids (`Phases 11–15`)
- Accurate Survival mining timers, `0..9` crack overlays, item durability bars, and `Shift` sneak camera + safe bridge ledge-guard.
- Full mouse drag/drop `OPEN_SCREEN` / `CONTAINER_CLICK` screens (Inventory, `3x3` Crafting Table, Chest/Double Chest, Furnace/Smoker/Blast Furnace, Shulker Box) compatible with Vanilla & Paper servers.
- Runtime JSON `blockstates`/`models` loader for non-cube blocks (stairs, slabs, fences, walls, trapdoors, signs, torches) + full local texture atlas, sloped flowing water/lava (`0..7`) + oxygen HUD, and Enchanting/Anvil/Grindstone screens + glint shader.

## Stage 2: Redstone Visuals, Recipe Book, Farming, Mounts & Brewing (`Phases 16–21`)
- Redstone wire connections/tinting (`0..15`), smooth Piston head animations, Hopper/Dispenser UIs, and TNT explosion particles.
- Full `1,200+` Recipe Book search/auto-fill UI, Stonecutter/Smithing Armor Trims, crops/fishing bobber rendering, Boats/Minecarts/Horses, **Elytra + Firework flight**, and Brewing Stand UI (`40` effect icons).

## Stage 3: Dimensions, Bosses, Biomes & Structures (`Phases 22–26`)
- Nether Portal & End Starfield shaders, **Wither** & **Ender Dragon** multi-part rigs + bossbars, Beacon & End Crystal beams, `50+` biome foliage/water color maps, Villager trading UI, `Totem of Undying` pop animation, Held Map canvas, **`Warden`** animations, and Trial Chamber / **`Mace`** visuals.

## Stage 4: Complete Entities, `.ogg` Audio, Options UI & Extreme GPU Optimization (`Phases 27–30`)
- All `161` animated entity models, `64x64` player Skins & Capes, `128` particle emitters, `.ogg` Vorbis streaming 3D sound engine, Advancements/Statistics/Scoreboard/Book/Sign UIs, `F3` frame-time profiler, Resource Pack switcher, and full Video/Audio/Keybind Options screen.
- Per-vertex Smooth Lighting (Ambient Occlusion), GPU Hi-Z occlusion culling, SIMD greedy meshing, and plug-and-play **Solara Launcher** integration.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
