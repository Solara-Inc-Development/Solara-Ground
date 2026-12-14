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
        generated_entities::id::SPLASH_POTION | generated_entities::id::LINGERING_POTION => {
            (0.25, 0.25)
        }
        generated_entities::id::AREA_EFFECT_CLOUD => (6.0, 0.5),
        generated_entities::id::ACACIA_BOAT
        | generated_entities::id::BIRCH_BOAT
        | generated_entities::id::CHERRY_BOAT
        | generated_entities::id::DARK_OAK_BOAT
        | generated_entities::id::JUNGLE_BOAT
        | generated_entities::id::MANGROVE_BOAT
        | generated_entities::id::OAK_BOAT
        | generated_entities::id::PALE_OAK_BOAT
        | generated_entities::id::POPLAR_BOAT
        | generated_entities::id::SPRUCE_BOAT
        | generated_entities::id::ACACIA_CHEST_BOAT
        | generated_entities::id::BIRCH_CHEST_BOAT
        | generated_entities::id::CHERRY_CHEST_BOAT
        | generated_entities::id::DARK_OAK_CHEST_BOAT
        | generated_entities::id::JUNGLE_CHEST_BOAT
        | generated_entities::id::MANGROVE_CHEST_BOAT
        | generated_entities::id::OAK_CHEST_BOAT
        | generated_entities::id::PALE_OAK_CHEST_BOAT
        | generated_entities::id::POPLAR_CHEST_BOAT
        | generated_entities::id::SPRUCE_CHEST_BOAT => (1.375, 0.5625),
        generated_entities::id::MINECART
        | generated_entities::id::CHEST_MINECART
        | generated_entities::id::FURNACE_MINECART
        | generated_entities::id::TNT_MINECART
        | generated_entities::id::HOPPER_MINECART
        | generated_entities::id::COMMAND_BLOCK_MINECART
        | generated_entities::id::SPAWNER_MINECART => (0.98, 0.7),
        generated_entities::id::HORSE
        | generated_entities::id::DONKEY
        | generated_entities::id::MULE
        | generated_entities::id::SKELETON_HORSE
        | generated_entities::id::ZOMBIE_HORSE => (1.3964844, 1.6),
        generated_entities::id::FISHING_BOBBER => (0.25, 0.25),
        generated_entities::id::LEASH_KNOT => (0.375, 0.5),
        _ => (0.8, 1.5),
    }
}

/// Returns `true` if `entity_type` is any wood Boat or Chest Boat variant.
#[inline]
pub const fn is_boat_entity_type(entity_type: u32) -> bool {
    matches!(
        entity_type,
        generated_entities::id::ACACIA_BOAT
            | generated_entities::id::BIRCH_BOAT
            | generated_entities::id::CHERRY_BOAT
            | generated_entities::id::DARK_OAK_BOAT
            | generated_entities::id::JUNGLE_BOAT
            | generated_entities::id::MANGROVE_BOAT
            | generated_entities::id::OAK_BOAT
            | generated_entities::id::PALE_OAK_BOAT
            | generated_entities::id::POPLAR_BOAT
            | generated_entities::id::SPRUCE_BOAT
            | generated_entities::id::ACACIA_CHEST_BOAT
            | generated_entities::id::BIRCH_CHEST_BOAT
            | generated_entities::id::CHERRY_CHEST_BOAT
            | generated_entities::id::DARK_OAK_CHEST_BOAT
            | generated_entities::id::JUNGLE_CHEST_BOAT
            | generated_entities::id::MANGROVE_CHEST_BOAT
            | generated_entities::id::OAK_CHEST_BOAT
            | generated_entities::id::PALE_OAK_CHEST_BOAT
            | generated_entities::id::POPLAR_CHEST_BOAT
            | generated_entities::id::SPRUCE_CHEST_BOAT
    )
}

/// Returns `true` if `entity_type` is a Chest Boat variant.
#[inline]
pub const fn is_chest_boat_entity_type(entity_type: u32) -> bool {
    matches!(
        entity_type,
        generated_entities::id::ACACIA_CHEST_BOAT
            | generated_entities::id::BIRCH_CHEST_BOAT
            | generated_entities::id::CHERRY_CHEST_BOAT
            | generated_entities::id::DARK_OAK_CHEST_BOAT
            | generated_entities::id::JUNGLE_CHEST_BOAT
            | generated_entities::id::MANGROVE_CHEST_BOAT
            | generated_entities::id::OAK_CHEST_BOAT
            | generated_entities::id::PALE_OAK_CHEST_BOAT
            | generated_entities::id::POPLAR_CHEST_BOAT
            | generated_entities::id::SPRUCE_CHEST_BOAT
    )
}

/// Returns `true` if `entity_type` is any Minecart variant.
#[inline]
pub const fn is_minecart_entity_type(entity_type: u32) -> bool {
    matches!(
        entity_type,
        generated_entities::id::MINECART
            | generated_entities::id::CHEST_MINECART
            | generated_entities::id::FURNACE_MINECART
            | generated_entities::id::TNT_MINECART
            | generated_entities::id::HOPPER_MINECART
            | generated_entities::id::COMMAND_BLOCK_MINECART
            | generated_entities::id::SPAWNER_MINECART
    )
}

/// Returns `true` if `entity_type` is an Equine mount (`Horse`, `Donkey`, `Mule`, `SkeletonHorse`, `ZombieHorse`).
#[inline]
pub const fn is_equine_entity_type(entity_type: u32) -> bool {
    matches!(
        entity_type,
        generated_entities::id::HORSE
            | generated_entities::id::DONKEY
            | generated_entities::id::MULE
            | generated_entities::id::SKELETON_HORSE
            | generated_entities::id::ZOMBIE_HORSE
    )
}

/// Returns `true` if `item_id` is a valid MC `26.3` Horse Armor item.
#[inline]
pub const fn is_horse_armor_item(item_id: u32) -> bool {
    matches!(
        item_id,
        generated_items::id::COPPER_HORSE_ARMOR
            | generated_items::id::IRON_HORSE_ARMOR
            | generated_items::id::GOLDEN_HORSE_ARMOR
            | generated_items::id::DIAMOND_HORSE_ARMOR
            | generated_items::id::NETHERITE_HORSE_ARMOR
            | generated_items::id::LEATHER_HORSE_ARMOR
    )
}

/// Canonical `(short_hud_tag, rgba_color)` for all `40` MC `26.3` `minecraft:mob_effect` IDs (`0..=39`).
pub const fn mob_effect_badge(effect_id: u32) -> (&'static str, [u8; 4]) {
    match effect_id {
        0 => ("SPEED", [51, 235, 255, 245]),
        1 => ("SLOWNESS", [139, 175, 224, 245]),
        2 => ("HASTE", [217, 192, 67, 245]),
        3 => ("FATIGUE", [110, 100, 42, 245]),
        4 => ("STRENGTH", [255, 199, 0, 245]),
        5 => ("INST HEAL", [248, 36, 35, 245]),
        6 => ("INST DMG", [169, 101, 106, 245]),
        7 => ("JUMP", [253, 255, 132, 245]),
        8 => ("NAUSEA", [138, 62, 128, 245]),
        9 => ("REGEN", [248, 126, 198, 245]),
        10 => ("RESIST", [176, 188, 208, 245]),
        11 => ("FIRE RES", [255, 153, 0, 245]),
        12 => ("WATER BR", [152, 218, 192, 245]),
        13 => ("INVIS", [235, 235, 242, 245]),
        14 => ("BLIND", [92, 92, 108, 245]),
        15 => ("NIGHT VIS", [194, 255, 102, 245]),
        16 => ("HUNGER", [118, 148, 104, 245]),
        17 => ("WEAKNESS", [122, 128, 122, 245]),
        18 => ("POISON", [135, 163, 99, 245]),
        19 => ("WITHER", [140, 118, 108, 245]),
        20 => ("HP BOOST", [248, 125, 35, 245]),
        21 => ("ABSORB", [82, 138, 232, 245]),
        22 => ("SATURAT", [248, 72, 72, 245]),
        23 => ("GLOWING", [178, 196, 112, 245]),
        24 => ("LEVITATE", [206, 255, 255, 245]),
        25 => ("LUCK", [89, 193, 6, 245]),
        26 => ("BAD LUCK", [192, 164, 77, 245]),
        27 => ("SLOW FALL", [243, 207, 185, 245]),
        28 => ("CONDUIT", [29, 194, 209, 245]),
        29 => ("DOLPHIN", [136, 163, 190, 245]),
        30 => ("BAD OMEN", [52, 164, 116, 245]),
        31 => ("HERO", [68, 255, 68, 245]),
        32 => ("DARKNESS", [82, 78, 92, 245]),
        33 => ("TRIAL OMN", [22, 166, 166, 245]),
        34 => ("RAID OMEN", [222, 64, 88, 245]),
        35 => ("WIND CHG", [189, 201, 255, 245]),
        36 => ("WEAVING", [156, 138, 120, 245]),
        37 => ("OOZING", [153, 255, 163, 245]),
        38 => ("INFESTED", [140, 155, 140, 245]),
        39 => ("NAUTILUS", [62, 178, 192, 245]),
        _ => ("EFFECT", [190, 168, 248, 245]),
    }
}

/// Returns `(rgba_tint, upper_display_name)` for all `46` MC `26.3` `minecraft:potion` IDs (`0..=45`).
pub const fn potion_color_and_name(potion_id: u8) -> ([u8; 4], &'static str) {
    match potion_id {
        0 => ([56, 93, 198, 255], "WATER"),
        1 => ([56, 93, 198, 255], "MUNDANE"),
        2 => ([56, 93, 198, 255], "THICK"),
        3 => ([56, 93, 198, 255], "AWKWARD"),
        4 | 5 => ([194, 255, 102, 255], "NIGHT VISION"),
        6 | 7 => ([240, 240, 246, 255], "INVISIBILITY"),
        8..=10 => ([253, 255, 132, 255], "LEAPING"),
        11 | 12 => ([255, 153, 0, 255], "FIRE RESISTANCE"),
        13..=15 => ([51, 235, 255, 255], "SWIFTNESS"),
        16..=18 => ([139, 175, 224, 255], "SLOWNESS"),
        19..=21 => ([168, 92, 232, 255], "TURTLE MASTER"),
        22 | 23 => ([152, 218, 192, 255], "WATER BREATHING"),
        24 | 25 => ([248, 36, 35, 255], "HEALING"),
        26 | 27 => ([169, 64, 72, 255], "HARMING"),
        28..=30 => ([135, 163, 99, 255], "POISON"),
        31..=33 => ([205, 92, 171, 255], "REGENERATION"),
        34..=36 => ([255, 199, 0, 255], "STRENGTH"),
        37 | 38 => ([120, 128, 120, 255], "WEAKNESS"),
        39 => ([89, 193, 6, 255], "LUCK"),
        40 | 41 => ([243, 207, 185, 255], "SLOW FALLING"),
        42 => ([189, 201, 255, 255], "WIND CHARGED"),
        43 => ([140, 122, 108, 255], "WEAVING"),
        44 => ([153, 255, 163, 255], "OOZING"),
        45 => ([140, 155, 140, 255], "INFESTED"),
        _ => ([56, 93, 198, 255], "POTION"),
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
            entity_hitbox(generated_entities::id::OAK_BOAT),
            (1.375, 0.5625)
        );
        assert_eq!(entity_hitbox(generated_entities::id::MINECART), (0.98, 0.7));
        assert!(is_boat_entity_type(generated_entities::id::OAK_BOAT));
        assert!(is_chest_boat_entity_type(
            generated_entities::id::OAK_CHEST_BOAT
        ));
        assert!(is_minecart_entity_type(generated_entities::id::MINECART));
        assert!(is_equine_entity_type(generated_entities::id::HORSE));
        assert!(is_horse_armor_item(
            generated_items::id::DIAMOND_HORSE_ARMOR
        ));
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
