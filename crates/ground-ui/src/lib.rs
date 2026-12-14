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
    ContainerMenuKind, ContainerWindowModel, F3DebugInfo, HudModel, QUICK_CRAFT_RECIPES,
    RecipeBookEntryUi, RecipeBookHitAction, RecipeBookModel, UiSlotDisplay, build_full_ui_vertices,
    container_slot_rects, durability_bar_color_and_ratio, hit_test_container_slot,
    hit_test_recipe_book, is_inside_container_panel, is_inside_recipe_book_panel,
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
    }
}
