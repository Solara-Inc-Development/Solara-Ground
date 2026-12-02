//! Client-side clean-room generated Minecraft: Java Edition 26.3 (protocol 777) tables:
//! items (`1,658`), entity types (`161`) + hitboxes, sound events (`1,991`), particles (`128`), and effects (`40`).

pub mod generated_effects;
pub mod generated_entities;
pub mod generated_items;
pub mod generated_particles;
pub mod generated_sounds;

const _: () = {
    assert!(generated_items::TOTAL_ITEMS >= 1600);
    assert!(generated_sounds::TOTAL_SOUND_EVENTS >= 1900);
};

/// Returns `(width, height)` bounding-box dimensions in blocks for `entity_type`.
pub const fn entity_hitbox(entity_type: u32) -> (f32, f32) {
    match entity_type {
        generated_entities::id::PLAYER => (0.6, 1.8),
        generated_entities::id::ZOMBIE | generated_entities::id::SKELETON => (0.6, 1.95),
        generated_entities::id::CREEPER => (0.6, 1.7),
        generated_entities::id::PIG => (0.9, 0.9),
        generated_entities::id::COW => (0.9, 1.4),
        generated_entities::id::SHEEP => (0.9, 1.3),
        generated_entities::id::CHICKEN => (0.4, 0.7),
        generated_entities::id::SPIDER => (1.4, 0.9),
        generated_entities::id::ITEM => (0.25, 0.25),
        _ => (0.8, 1.5),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientToolCategory {
    None,
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Sword,
    Shears,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClientToolTier {
    None = 0,
    WoodOrGold = 1,
    Stone = 2,
    Iron = 3,
    Diamond = 4,
    Netherite = 5,
}

/// Official Vanilla MC `26.3` `minecraft:max_damage` durability cap for tools, weapons & armor.
pub fn item_max_durability(item_id: u32) -> Option<u16> {
    if item_id == 0 {
        return None;
    }
    let k = generated_items::by_id(item_id)?.key;
    let short = k.strip_prefix("minecraft:").unwrap_or(k);
    if short.ends_with("_pickaxe")
        || short.ends_with("_axe")
        || short.ends_with("_shovel")
        || short.ends_with("_hoe")
        || short.ends_with("_sword")
    {
        if short.starts_with("wooden_") {
            return Some(59);
        } else if short.starts_with("golden_") {
            return Some(32);
        } else if short.starts_with("stone_") {
            return Some(131);
        } else if short.starts_with("iron_") {
            return Some(250);
        } else if short.starts_with("diamond_") {
            return Some(1561);
        } else if short.starts_with("netherite_") {
            return Some(2031);
        }
    }
    match short {
        "shears" => Some(238),
        "flint_and_steel" | "fishing_rod" => Some(64),
        "bow" => Some(384),
        "shield" => Some(336),
        "crossbow" => Some(465),
        "trident" => Some(250),
        "mace" => Some(500),
        "leather_helmet" => Some(55),
        "leather_chestplate" => Some(80),
        "leather_leggings" => Some(75),
        "leather_boots" => Some(65),
        "golden_helmet" => Some(77),
        "golden_chestplate" => Some(112),
        "golden_leggings" => Some(105),
        "golden_boots" => Some(91),
        "chainmail_helmet" | "iron_helmet" => Some(165),
        "chainmail_chestplate" | "iron_chestplate" => Some(240),
        "chainmail_leggings" | "iron_leggings" => Some(225),
        "chainmail_boots" | "iron_boots" => Some(195),
        "diamond_helmet" => Some(363),
        "diamond_chestplate" => Some(528),
        "diamond_leggings" => Some(495),
        "diamond_boots" => Some(429),
        "netherite_helmet" => Some(407),
        "netherite_chestplate" => Some(592),
        "netherite_leggings" => Some(555),
        "netherite_boots" => Some(481),
        _ => None,
    }
}

/// Resolves `(ClientToolCategory, ClientToolTier, speed_multiplier)` for `item_id`.
pub fn item_tool_spec(item_id: u32) -> (ClientToolCategory, ClientToolTier, f32) {
    if item_id == 0 {
        return (ClientToolCategory::None, ClientToolTier::None, 1.0);
    }
    let Some(def) = generated_items::by_id(item_id) else {
        return (ClientToolCategory::None, ClientToolTier::None, 1.0);
    };
    let short = def.key.strip_prefix("minecraft:").unwrap_or(def.key);
    if short == "shears" {
        return (ClientToolCategory::Shears, ClientToolTier::Iron, 5.0);
    }
    let cat = if short.ends_with("_pickaxe") {
        ClientToolCategory::Pickaxe
    } else if short.ends_with("_axe") {
        ClientToolCategory::Axe
    } else if short.ends_with("_shovel") {
        ClientToolCategory::Shovel
    } else if short.ends_with("_hoe") {
        ClientToolCategory::Hoe
    } else if short.ends_with("_sword") {
        ClientToolCategory::Sword
    } else {
        return (ClientToolCategory::None, ClientToolTier::None, 1.0);
    };
    let (tier, speed) = if short.starts_with("wooden_") {
        (ClientToolTier::WoodOrGold, 2.0)
    } else if short.starts_with("stone_") {
        (ClientToolTier::Stone, 4.0)
    } else if short.starts_with("iron_") {
        (ClientToolTier::Iron, 6.0)
    } else if short.starts_with("diamond_") {
        (ClientToolTier::Diamond, 8.0)
    } else if short.starts_with("netherite_") {
        (ClientToolTier::Netherite, 9.0)
    } else if short.starts_with("golden_") {
        (ClientToolTier::WoodOrGold, 12.0)
    } else {
        (ClientToolTier::None, 1.0)
    };
    (cat, tier, speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_client_items_entities_hitboxes_and_durability_specs() {
        assert!(generated_items::by_key("diamond_sword").is_some());
        assert_eq!(entity_hitbox(generated_entities::id::PLAYER), (0.6, 1.8));
        assert_eq!(entity_hitbox(generated_entities::id::PIG), (0.9, 0.9));
        assert_eq!(
            item_max_durability(generated_items::id::WOODEN_PICKAXE),
            Some(59)
        );
        assert_eq!(
            item_max_durability(generated_items::id::IRON_PICKAXE),
            Some(250)
        );
        assert_eq!(
            item_max_durability(generated_items::id::DIAMOND_PICKAXE),
            Some(1561)
        );
        assert_eq!(
            item_tool_spec(generated_items::id::IRON_PICKAXE),
            (ClientToolCategory::Pickaxe, ClientToolTier::Iron, 6.0)
        );
    }
}
