//! Clean-room Vanilla MC `26.3` client block hardness, tool harvest gating,
//! per-tick mining progress math, and `0..=9` crack-stage state machine.

use crate::generated_blocks;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiningTool {
    None,
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Sword,
    Shears,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MiningTier {
    None = 0,
    WoodOrGold = 1,
    Stone = 2,
    Iron = 3,
    Diamond = 4,
    Netherite = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockMiningSpec {
    pub preferred_tool: MiningTool,
    pub min_tier: MiningTier,
    pub requires_correct_tool_for_drops: bool,
}

/// Returns `Some(hardness)` for breakable blocks (`0.0` = instant), or `None` if unbreakable in Survival (`bedrock`, `barrier`, etc.).
pub fn block_hardness(state_id: u32) -> Option<f32> {
    let b = generated_blocks::block_by_state_id(state_id)?;
    let short = b.name.strip_prefix("minecraft:").unwrap_or(b.name);
    match short {
        "air" | "cave_air" | "void_air" | "water" | "lava" => None,
        "bedrock" | "barrier" | "end_portal_frame" | "command_block" | "structure_block" => None,
        "torch" | "wall_torch" | "short_grass" | "tall_grass" | "dandelion" | "poppy"
        | "sugar_cane" | "dead_bush" | "fire" | "wheat" | "carrots" | "potatoes" | "beetroots" => {
            Some(0.0)
        }
        "oak_leaves" | "spruce_leaves" | "birch_leaves" | "red_bed" | "white_bed" => Some(0.2),
        "glass" | "glowstone" => Some(0.3),
        "ladder" | "cactus" => Some(0.4),
        "dirt" | "sand" | "red_sand" | "snow_block" | "coarse_dirt" => Some(0.5),
        "grass_block" | "gravel" | "clay" | "farmland" => Some(0.6),
        "white_wool" | "red_wool" | "sandstone" => Some(0.8),
        "stone" | "granite" | "diorite" | "andesite" | "bookshelf" => Some(1.5),
        "cobblestone" | "mossy_cobblestone" | "oak_planks" | "spruce_planks" | "birch_planks"
        | "oak_log" | "spruce_log" | "birch_log" | "oak_fence" | "grindstone" => Some(2.0),
        "crafting_table" | "chest" => Some(2.5),
        "deepslate" | "coal_ore" | "iron_ore" | "gold_ore" | "diamond_ore" | "lapis_ore"
        | "redstone_ore" | "emerald_ore" | "copper_ore" | "oak_door" => Some(3.0),
        "furnace" | "blast_furnace" | "smoker" => Some(3.5),
        "deepslate_coal_ore"
        | "deepslate_iron_ore"
        | "deepslate_gold_ore"
        | "deepslate_diamond_ore"
        | "deepslate_lapis_ore"
        | "deepslate_redstone_ore"
        | "deepslate_emerald_ore"
        | "deepslate_copper_ore" => Some(4.5),
        "iron_block" | "diamond_block" | "raw_iron_block" | "raw_gold_block"
        | "enchanting_table" | "anvil" | "chipped_anvil" | "damaged_anvil" => Some(5.0),
        "obsidian" | "crying_obsidian" | "netherite_block" => Some(50.0),
        _ => {
            if short.contains("deepslate_") && short.ends_with("_ore") {
                Some(4.5)
            } else if short.ends_with("_ore") {
                Some(3.0)
            } else if short.ends_with("_leaves") || short.ends_with("_bed") {
                Some(0.2)
            } else if short.ends_with("_log") || short.ends_with("_planks") {
                Some(2.0)
            } else {
                Some(1.5)
            }
        }
    }
}

/// Resolves preferred tool category and minimum harvest tier for `state_id`.
pub fn block_mining_spec(state_id: u32) -> BlockMiningSpec {
    let Some(b) = generated_blocks::block_by_state_id(state_id) else {
        return BlockMiningSpec {
            preferred_tool: MiningTool::None,
            min_tier: MiningTier::None,
            requires_correct_tool_for_drops: false,
        };
    };
    let short = b.name.strip_prefix("minecraft:").unwrap_or(b.name);

    let min_tier = if matches!(
        short,
        "obsidian" | "crying_obsidian" | "netherite_block" | "ancient_debris"
    ) {
        MiningTier::Diamond
    } else if matches!(
        short,
        "diamond_ore"
            | "deepslate_diamond_ore"
            | "gold_ore"
            | "deepslate_gold_ore"
            | "redstone_ore"
            | "deepslate_redstone_ore"
            | "emerald_ore"
            | "deepslate_emerald_ore"
            | "diamond_block"
            | "gold_block"
            | "raw_gold_block"
    ) {
        MiningTier::Iron
    } else if matches!(
        short,
        "iron_ore"
            | "deepslate_iron_ore"
            | "copper_ore"
            | "deepslate_copper_ore"
            | "lapis_ore"
            | "deepslate_lapis_ore"
            | "iron_block"
            | "raw_iron_block"
    ) {
        MiningTier::Stone
    } else {
        MiningTier::None
    };

    let preferred_tool = if min_tier >= MiningTier::Stone
        || short.ends_with("_ore")
        || matches!(
            short,
            "stone"
                | "cobblestone"
                | "mossy_cobblestone"
                | "deepslate"
                | "sandstone"
                | "granite"
                | "diorite"
                | "andesite"
                | "furnace"
                | "blast_furnace"
                | "smoker"
        ) {
        MiningTool::Pickaxe
    } else if short.ends_with("_log")
        || short.ends_with("_planks")
        || matches!(
            short,
            "crafting_table" | "chest" | "oak_door" | "oak_fence" | "ladder"
        )
    {
        MiningTool::Axe
    } else if matches!(
        short,
        "dirt"
            | "grass_block"
            | "coarse_dirt"
            | "sand"
            | "red_sand"
            | "gravel"
            | "clay"
            | "snow_block"
            | "farmland"
    ) {
        MiningTool::Shovel
    } else if short.ends_with("_wool") || short.ends_with("_leaves") {
        MiningTool::Shears
    } else {
        MiningTool::None
    };

    let effective_min_tier =
        if preferred_tool == MiningTool::Pickaxe && min_tier == MiningTier::None {
            MiningTier::WoodOrGold
        } else {
            min_tier
        };

    let requires_correct_tool_for_drops =
        effective_min_tier >= MiningTier::Stone || preferred_tool == MiningTool::Pickaxe;

    BlockMiningSpec {
        preferred_tool,
        min_tier: effective_min_tier,
        requires_correct_tool_for_drops,
    }
}

/// Computes Vanilla per-tick (`50 ms`) mining progress increment (`0.0..=1.0+`).
pub fn mining_progress_per_tick(
    state_id: u32,
    held_tool: MiningTool,
    held_tier: MiningTier,
    tool_speed: f32,
    on_ground: bool,
    in_water: bool,
) -> Option<f32> {
    let hardness = block_hardness(state_id)?;
    if hardness <= 0.0 {
        return Some(1.0);
    }
    let spec = block_mining_spec(state_id);
    let mut speed = if spec.preferred_tool != MiningTool::None && held_tool == spec.preferred_tool {
        tool_speed.max(1.0)
    } else if held_tool == MiningTool::Sword
        && generated_blocks::block_by_state_id(state_id)
            .is_some_and(|b| b.name.ends_with("_leaves"))
    {
        1.5
    } else {
        1.0
    };
    if in_water {
        speed *= 0.2;
    }
    if !on_ground {
        speed *= 0.2;
    }
    let harvestable = !spec.requires_correct_tool_for_drops
        || (held_tool == spec.preferred_tool && held_tier >= spec.min_tier);
    let divisor = if harvestable { 30.0 } else { 100.0 };
    Some(speed / hardness / divisor)
}

/// Converts normalized mining progress (`0.0..1.0`) into Vanilla crack stage `0..=9`.
#[inline]
pub fn crack_stage(progress: f32) -> Option<u8> {
    if progress <= 0.0 || progress >= 1.0 {
        None
    } else {
        Some(((progress * 10.0).floor() as u8).min(9))
    }
}

/// Client-side per-frame/per-tick Survival mining tracker emitting protocol actions + crack stage!
#[derive(Debug, Clone, Copy, Default)]
pub struct ClientMiningTracker {
    active_target: Option<((i32, i32, i32), u8)>,
    progress: f32,
    cooldown_secs: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiningNetworkEvent {
    Start { pos: (i32, i32, i32), face: u8 },
    Abort { pos: (i32, i32, i32), face: u8 },
    InstantBreak { pos: (i32, i32, i32), face: u8 },
    Finish { pos: (i32, i32, i32), face: u8 },
}

impl ClientMiningTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_crack(&self) -> Option<([i32; 3], u8)> {
        let ((bx, by, bz), _) = self.active_target?;
        let stg = crack_stage(self.progress)?;
        Some(([bx, by, bz], stg))
    }

    /// Steps client mining for `dt_secs`. Returns any network packets to dispatch (`Start`, `Abort`, `Finish`).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        holding_attack: bool,
        creative_mode: bool,
        ray_target: Option<((i32, i32, i32), u8, u32)>,
        held_tool: MiningTool,
        held_tier: MiningTier,
        tool_speed: f32,
        on_ground: bool,
        in_water: bool,
        dt_secs: f32,
    ) -> Vec<MiningNetworkEvent> {
        self.step_with_effect_mult(
            holding_attack,
            creative_mode,
            ray_target,
            held_tool,
            held_tier,
            tool_speed,
            on_ground,
            in_water,
            1.0,
            dt_secs,
        )
    }

    /// Steps client mining with potion mining speed modifiers (`Haste`, `Conduit Power`, `Mining Fatigue`).
    #[allow(clippy::too_many_arguments)]
    pub fn step_with_effect_mult(
        &mut self,
        holding_attack: bool,
        creative_mode: bool,
        ray_target: Option<((i32, i32, i32), u8, u32)>,
        held_tool: MiningTool,
        held_tier: MiningTier,
        tool_speed: f32,
        on_ground: bool,
        in_water: bool,
        effect_speed_mult: f32,
        dt_secs: f32,
    ) -> Vec<MiningNetworkEvent> {
        let mut out = Vec::new();
        if self.cooldown_secs > 0.0 {
            self.cooldown_secs = (self.cooldown_secs - dt_secs).max(0.0);
        }

        if !holding_attack {
            if let Some((old_pos, old_face)) = self.active_target.take() {
                out.push(MiningNetworkEvent::Abort {
                    pos: old_pos,
                    face: old_face,
                });
            }
            self.progress = 0.0;
            return out;
        }

        let Some((pos, face, state_id)) = ray_target else {
            if let Some((old_pos, old_face)) = self.active_target.take() {
                out.push(MiningNetworkEvent::Abort {
                    pos: old_pos,
                    face: old_face,
                });
            }
            self.progress = 0.0;
            return out;
        };

        if let Some((old_pos, old_face)) = self.active_target
            && old_pos != pos
        {
            out.push(MiningNetworkEvent::Abort {
                pos: old_pos,
                face: old_face,
            });
            self.active_target = None;
            self.progress = 0.0;
        }

        if self.cooldown_secs > 0.0 {
            return out;
        }

        if creative_mode {
            self.cooldown_secs = 0.25;
            out.push(MiningNetworkEvent::InstantBreak { pos, face });
            return out;
        }

        let Some(inc_per_tick) = mining_progress_per_tick(
            state_id, held_tool, held_tier, tool_speed, on_ground, in_water,
        ) else {
            // Unbreakable block (e.g., bedrock)
            return out;
        };
        let inc_per_tick = inc_per_tick * effect_speed_mult.max(0.0);

        if inc_per_tick >= 1.0 {
            self.cooldown_secs = 0.15;
            out.push(MiningNetworkEvent::InstantBreak { pos, face });
            return out;
        }

        if self.active_target.is_none() {
            self.active_target = Some((pos, face));
            self.progress = 0.0;
            out.push(MiningNetworkEvent::Start { pos, face });
        }

        self.progress += inc_per_tick * (dt_secs * 20.0);
        if self.progress >= 1.0 {
            self.active_target = None;
            self.progress = 0.0;
            self.cooldown_secs = 0.25;
            out.push(MiningNetworkEvent::Finish { pos, face });
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mining_speed_scales_with_tool_tier_and_tracker_emits_start_crack_finish() {
        let stone = generated_blocks::default_state::STONE;
        let hand_inc =
            mining_progress_per_tick(stone, MiningTool::None, MiningTier::None, 1.0, true, false)
                .unwrap();
        let wood_inc = mining_progress_per_tick(
            stone,
            MiningTool::Pickaxe,
            MiningTier::WoodOrGold,
            2.0,
            true,
            false,
        )
        .unwrap();
        let diamond_inc = mining_progress_per_tick(
            stone,
            MiningTool::Pickaxe,
            MiningTier::Diamond,
            8.0,
            true,
            false,
        )
        .unwrap();
        assert!(diamond_inc > wood_inc * 3.9);
        assert!(wood_inc > hand_inc * 6.0);

        let mut tracker = ClientMiningTracker::new();
        let ev1 = tracker.step(
            true,
            false,
            Some(((4, -60, 4), 1, stone)),
            MiningTool::Pickaxe,
            MiningTier::Diamond,
            8.0,
            true,
            false,
            0.15,
        );
        assert_eq!(
            ev1,
            vec![MiningNetworkEvent::Start {
                pos: (4, -60, 4),
                face: 1
            }]
        );
        let (_, stg) = tracker.active_crack().expect("mid-break crack stage");
        assert!((4..=6).contains(&stg));

        let ev2 = tracker.step(
            true,
            false,
            Some(((4, -60, 4), 1, stone)),
            MiningTool::Pickaxe,
            MiningTier::Diamond,
            8.0,
            true,
            false,
            0.20,
        );
        assert_eq!(
            ev2,
            vec![MiningNetworkEvent::Finish {
                pos: (4, -60, 4),
                face: 1
            }]
        );
        assert!(tracker.active_crack().is_none());
    }
}
