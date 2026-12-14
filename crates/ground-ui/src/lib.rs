//! Clean-room 2D UI layout, 5x7 bitmap pixel font, Survival Hearts/Hunger bars,
//! Inventory & Quick-Crafting overlay, Interactive Chat Bar, and Esc Pause menu for Solara-Ground.

pub mod font;
pub mod hud_layout;
pub mod menus;
pub mod options;

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct UiVertex {
    pub pos_ndc: [f32; 2],
    pub color: [u8; 4],
}

pub use hud_layout::{
    ContainerExtraHit, ContainerMenuKind, ContainerWindowModel, F3DebugInfo, HudModel,
    QUICK_CRAFT_RECIPES, RecipeBookEntryUi, RecipeBookHitAction, RecipeBookModel, UiSlotDisplay,
    anvil_rename_box_rect, build_full_ui_vertices, container_slot_rects,
    durability_bar_color_and_ratio, enchant_offer_rects, format_enchantment_line,
    hit_test_container_extra, hit_test_container_slot, hit_test_recipe_book,
    is_inside_container_panel, is_inside_recipe_book_panel,
};
pub use menus::{
    AppScreen, MenuHitAction, MenuState, OptionsTab, build_menu_ui_vertices, hit_test_menu,
    hit_test_pause_menu,
};
pub use options::{
    AudioOptions, ClientOptions, KeyAction, KeyBindings, ServerListEntry, ServerPingState,
    SingleplayerWorldEntry, parse_server_list, sanitize_world_folder_name, serialize_server_list,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_font_inventory_chat_durability_bars_and_survival_hud_emit_valid_triangles() {
        let mut model = HudModel {
            selected_slot: 2,
            health: 15.0,
            food: 18,
            sneaking: true,
            inventory_open: true,
            chat_open: true,
            chat_input: "/craft wooden_sword".into(),
            tab_hint: "wooden_sword".into(),
            fps: 280,
            frame_ms: 3.5,
            chunk_count: 81,
            entity_count: 5,
            chat_lines: vec!["Welcome to Solara-Sky!".into()],
            container: ContainerWindowModel {
                open: true,
                menu: ContainerMenuKind::Crafting,
                recipe_book: RecipeBookModel {
                    open: true,
                    entries: vec![RecipeBookEntryUi {
                        id: 1,
                        category_id: 3,
                        result_item_id: 1,
                        result_label: "OAK PLANKS",
                        top_color: [184, 148, 95, 255],
                        side_color: [160, 125, 76, 255],
                        ingredients: vec![vec![10]],
                        is_furnace: false,
                        width: 1,
                        height: 1,
                    }],
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        model.inventory_slots[0] = UiSlotDisplay {
            item_id: 1,
            count: 1,
            damage: 15,
            max_damage: 59,
            label: "wooden_pickaxe",
            top_color: [182, 142, 86, 255],
            side_color: [138, 102, 58, 255],
            ..Default::default()
        };
        let (green, r_high) = durability_bar_color_and_ratio(5, 100).unwrap();
        let (red, r_low) = durability_bar_color_and_ratio(92, 100).unwrap();
        assert!(r_high > 0.9 && green[1] > green[0]);
        assert!(r_low < 0.1 && red[0] > red[1]);

        let verts = build_full_ui_vertices(&model);
        assert!(verts.len() > 1200);
        assert_eq!(verts.len() % 6, 0);

        // Phase 12: ContainerWindowModel hit-testing & furnace/chest/crafting rendering
        let rects = container_slot_rects(1280.0, 720.0, ContainerMenuKind::Crafting);
        assert_eq!(rects.len(), 46);
        let (slot0, r0) = rects[0];
        assert_eq!(
            hit_test_container_slot(
                1280.0,
                720.0,
                ContainerMenuKind::Crafting,
                [r0[0] + 4.0, r0[1] + 4.0]
            ),
            Some(slot0)
        );
        model.inventory_open = false;
        model.container = ContainerWindowModel {
            open: true,
            container_id: 2,
            state_id: 1,
            menu: ContainerMenuKind::Furnace,
            title: "Furnace".into(),
            slots: vec![model.inventory_slots[0]; 39],
            carried: model.inventory_slots[0],
            furnace_data: [100, 600, 30, 60],
            cursor_px: [r0[0] + 4.0, r0[1] + 4.0],
            hovered_slot: Some(0),
            ..Default::default()
        };
        let cverts = build_full_ui_vertices(&model);
        assert!(cverts.len() > 2400);
        assert_eq!(cverts.len() % 6, 0);

        // Phase 18: Enchanting, Anvil & Grindstone screens + Enchantment tooltips & hit-testing
        let mut ench_pick = model.inventory_slots[0];
        ench_pick.set_enchantments(&[(8, 4), (23, 1)]);
        ench_pick.set_custom_name(Some("Solara Pick"));
        assert!(ench_pick.enchanted);
        assert_eq!(format_enchantment_line(8, 4), "EFFICIENCY IV");
        assert_eq!(format_enchantment_line(23, 1), "MENDING");

        let e_rects = enchant_offer_rects(1280.0, 720.0);
        model.xp_level = 30;
        model.container = ContainerWindowModel {
            open: true,
            container_id: 3,
            state_id: 1,
            menu: ContainerMenuKind::Enchantment,
            title: "Enchant".into(),
            slots: vec![ench_pick; 38],
            enchant_costs: [5, 14, 30],
            enchant_clue_ids: [8, 40, 13],
            enchant_clue_lvls: [1, 2, 3],
            glint_time: 1.5,
            cursor_px: [e_rects[2][0] + 10.0, e_rects[2][1] + 10.0],
            hovered_slot: Some(0),
            ..Default::default()
        };
        assert_eq!(
            hit_test_container_extra(1280.0, 720.0, &model.container, model.container.cursor_px),
            Some(ContainerExtraHit::EnchantButton(2))
        );
        assert!(build_full_ui_vertices(&model).len() > 1000);

        let a_box = anvil_rename_box_rect(1280.0, 720.0);
        model.container.menu = ContainerMenuKind::Anvil;
        model.container.slots = vec![ench_pick; 39];
        model.container.anvil_cost = 6;
        model.container.anvil_rename_text = "Star Drill".into();
        model.container.anvil_rename_focused = true;
        assert_eq!(
            hit_test_container_extra(
                1280.0,
                720.0,
                &model.container,
                [a_box[0] + 8.0, a_box[1] + 8.0]
            ),
            Some(ContainerExtraHit::AnvilRenameBox)
        );
        assert!(build_full_ui_vertices(&model).len() > 1000);

        model.container.menu = ContainerMenuKind::Grindstone;
        assert_eq!(
            container_slot_rects(1280.0, 720.0, ContainerMenuKind::Grindstone).len(),
            39
        );
        assert_eq!(
            container_slot_rects(1280.0, 720.0, ContainerMenuKind::Mount { columns: 0 }).len(),
            38
        );
        assert_eq!(
            container_slot_rects(1280.0, 720.0, ContainerMenuKind::Mount { columns: 5 }).len(),
            53
        );
        model.mount_jump_charge = Some(0.8);
        model.mount_hint = Some("Riding Horse".into());
        assert!(build_full_ui_vertices(&model).len() > 900);
    }
}
