# ROADMAP.md — Solara-Ground Long-Term Roadmap

`Solara-Ground` is built in **7 stages (`Stage 0` – `Stage 6`, `Phases 0–45`)** toward complete **Vanilla Minecraft: Java Edition `26.3` client parity** with native Rust + `wgpu` performance on Windows and Linux.

The roadmap is **playable-first**: Stage 1 makes the client a fully playable game. Later stages add more content on top of that base.

See [PHASES.md](./PHASES.md) for the per-phase table.

---

## Stage 0: Core Engine & Survival Foundation (`Phases 0–10`) — DONE
- Standard MC `26.3` (`777`) online-mode protocol (`SessionConfig`), `11` modular crates, `rayon` greedy mesher (`8`-byte vertices), single-VBO `wgpu` Mega-Buffer (`multi_draw_indexed_indirect`).
- Day/Night sky & fog, biome colors, live Torch/Glowstone light, `F5` camera, swimming, ladders, doors, `8` 3D mobs, arrows & drops, particles, pixel-font HUD (hearts, armor, hunger, XP, effects), `E` inventory/quick-craft, chat with `Tab` completion, WAV audio.

## Stage 1: Fully Playable Client (`Phases 11–18`) — DONE
- Mining timers, crack overlay, durability bars, sneak + ledge-guard.
- Real mouse container screens and a recipe book.
- Real block shapes and textures loaded at runtime from the player's official game files, biome tinting, smooth lighting.
- Flowing water/lava, oxygen HUD, buckets.
- `.ogg` 3D audio, player skins & capes.
- Title screen with Singleplayer (runs a local server) and Multiplayer, full options menu, `F3` debug screen.
- Enchanting/Anvil/Grindstone screens, glint shader, XP orbs, crop stages & baby mob scaling.

## Stage 2: Beat-the-Game Progression (`Phases 19–25`) — IN PROGRESS (`Phases 19–20` DONE)
- [x] **Phase 19:** Brewing UI, all `40` effect icons, splash/lingering potion clouds & tipped arrows.
- [x] **Phase 20:** Boats/Chest Boats, Minecarts & Rail meshes, Equine mounts/controls/jump bar/Chest UI, Leads & 3D Fishing Bobber + Line.
- [ ] **Phases 21–25:** Nether visuals, Wither, smithing & trims, beacon beams, End sky, **Ender Dragon**, shulkers, **Elytra flight**, Advancements, statistics, Hardcore & Spectator.

## Stage 3: Redstone Visuals (`Phases 26–29`)
- Redstone wire connections/tinting, component states, piston animation, hopper/dispenser/crafter screens, TNT & explosions, falling blocks, armor stands.

## Stage 4: Full World Visuals (`Phases 30–36`)
- All biome color maps & ambience, villager trading UI, raid visuals, ocean effects, **Warden** & darkness, trial chamber / **Mace** visuals, `26.3` additions.

## Stage 5: Complete Content (`Phases 37–42`)
- All `161` entity models & `128` particles, signs/books/maps/banners, creative inventory, scoreboards & tab list, resource packs & languages, server resource packs.

## Stage 6: Optimization & Launcher Release (`Phases 43–45`)
- Hi-Z occlusion culling, SIMD meshing, zero-allocation frame loop, server compatibility suite, and **Solara Launcher** integration.

---

> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
