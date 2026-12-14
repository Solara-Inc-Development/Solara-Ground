use crate::UiVertex;
use crate::font::{push_rect_px, push_text_px};

/// Quick-craftable recipes displayed inside the `E` Inventory & Crafting screen (`[1]..[9]`).
pub static QUICK_CRAFT_RECIPES: &[(&str, &str)] = &[
    ("oak_planks", "[1] OAK PLANKS X4   (1 LOG)"),
    ("stick", "[2] STICK X4        (2 PLANKS)"),
    ("crafting_table", "[3] CRAFTING TABLE  (4 PLANKS)"),
    ("wooden_pickaxe", "[4] WOOD PICKAXE    (3 PLK + 2 STK)"),
    ("wooden_sword", "[5] WOOD SWORD      (2 PLK + 1 STK)"),
    ("stone_pickaxe", "[6] STONE PICKAXE   (3 COB + 2 STK)"),
    ("stone_sword", "[7] STONE SWORD     (2 COB + 1 STK)"),
    ("torch", "[8] TORCH X4        (1 COAL + 1 STK)"),
    ("cooked_beef", "[9] COOKED BEEF     (1 BEEF + 1 COAL)"),
];

pub const MAX_UI_ENCHANTMENTS: usize = 6;
pub const MAX_UI_CUSTOM_NAME: usize = 32;

/// Formats a MC `26.3` `minecraft:enchantment` registry ID + level into uppercase HUD text (e.g. `EFFICIENCY IV`).
pub fn format_enchantment_line(ench_id: u8, level: u8) -> String {
    let name = match ench_id {
        0 => "AQUA AFFINITY",
        1 => "BANE OF ARTHROPODS",
        2 => "CURSE OF BINDING",
        3 => "BLAST PROTECTION",
        8 => "EFFICIENCY",
        9 => "FEATHER FALLING",
        10 => "FIRE ASPECT",
        11 => "FIRE PROTECTION",
        12 => "FLAME",
        13 => "FORTUNE",
        14 => "FROST WALKER",
        16 => "INFINITY",
        17 => "KNOCKBACK",
        18 => "LOOTING",
        23 => "MENDING",
        26 => "POWER",
        27 => "PROJECTILE PROT",
        28 => "PROTECTION",
        29 => "PUNCH",
        33 => "SHARPNESS",
        34 => "SILK TOUCH",
        35 => "SMITE",
        39 => "THORNS",
        40 => "UNBREAKING",
        41 => "CURSE OF VANISHING",
        _ => "ENCHANTMENT",
    };
    let roman = match level {
        0 | 1 if matches!(ench_id, 0 | 2 | 12 | 16 | 23 | 34 | 41) => "",
        1 => " I",
        2 => " II",
        3 => " III",
        4 => " IV",
        5 => " V",
        n => return format!("{name} {n}"),
    };
    format!("{name}{roman}")
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UiSlotDisplay {
    pub item_id: u32,
    pub count: u8,
    pub damage: u16,
    pub max_damage: u16,
    pub label: &'static str,
    pub top_color: [u8; 4],
    pub side_color: [u8; 4],
    pub enchanted: bool,
    pub potion_id: Option<u8>,
    pub ench_count: u8,
    pub enchants: [(u8, u8); MAX_UI_ENCHANTMENTS],
    pub custom_name_len: u8,
    pub custom_name: [u8; MAX_UI_CUSTOM_NAME],
}

impl UiSlotDisplay {
    pub fn set_enchantments(&mut self, list: &[(u8, u8)]) {
        self.enchants = [(0, 0); MAX_UI_ENCHANTMENTS];
        let n = list.len().min(MAX_UI_ENCHANTMENTS);
        self.enchants[..n].copy_from_slice(&list[..n]);
        self.ench_count = n as u8;
        if n > 0 {
            self.enchanted = true;
        }
    }

    pub fn enchantments_slice(&self) -> &[(u8, u8)] {
        &self.enchants[..usize::from(self.ench_count).min(MAX_UI_ENCHANTMENTS)]
    }

    pub fn set_custom_name(&mut self, name: Option<&str>) {
        self.custom_name = [0; MAX_UI_CUSTOM_NAME];
        self.custom_name_len = 0;
        if let Some(n) = name {
            let mut len = 0usize;
            for ch in n.chars() {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                if len + s.len() > MAX_UI_CUSTOM_NAME {
                    break;
                }
                self.custom_name[len..len + s.len()].copy_from_slice(s.as_bytes());
                len += s.len();
            }
            self.custom_name_len = len as u8;
        }
    }

    pub fn custom_name_str(&self) -> Option<&str> {
        let n = usize::from(self.custom_name_len).min(MAX_UI_CUSTOM_NAME);
        if n == 0 {
            None
        } else {
            std::str::from_utf8(&self.custom_name[..n]).ok()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContainerMenuKind {
    #[default]
    Player,
    Crafting,
    Chest,
    DoubleChest,
    Furnace,
    Smoker,
    BlastFurnace,
    BrewingStand,
    Enchantment,
    Anvil,
    Grindstone,
    Mount {
        columns: u8,
    },
}

impl ContainerMenuKind {
    pub const fn from_protocol_id(id: i32) -> Option<Self> {
        match id {
            2 => Some(Self::Chest),
            5 => Some(Self::DoubleChest),
            8 => Some(Self::Anvil),
            10 => Some(Self::BlastFurnace),
            11 => Some(Self::BrewingStand),
            12 => Some(Self::Crafting),
            13 => Some(Self::Enchantment),
            14 => Some(Self::Furnace),
            15 => Some(Self::Grindstone),
            22 => Some(Self::Smoker),
            _ => None,
        }
    }

    pub const fn total_slots(self) -> usize {
        match self {
            Self::Player | Self::Crafting => 46,
            Self::Chest => 63,
            Self::DoubleChest => 90,
            Self::Enchantment => 38,
            Self::BrewingStand => 41,
            Self::Anvil | Self::Grindstone | Self::Furnace | Self::Smoker | Self::BlastFurnace => {
                39
            }
            Self::Mount { columns } => 2 + (columns as usize) * 3 + 36,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerExtraHit {
    EnchantButton(usize),
    AnvilRenameBox,
}

#[derive(Debug, Clone)]
pub struct RecipeBookEntryUi {
    pub id: u32,
    pub category_id: u32,
    pub result_item_id: u32,
    pub result_label: &'static str,
    pub top_color: [u8; 4],
    pub side_color: [u8; 4],
    pub ingredients: Vec<Vec<u32>>,
    pub is_furnace: bool,
    pub width: u8,
    pub height: u8,
}

#[derive(Debug, Clone, Default)]
pub struct RecipeBookModel {
    pub open: bool,
    pub craftable_only: bool,
    pub search_query: String,
    pub active_tab: usize, // 0=All, 1=Equip, 2=Build, 3=Redstone, 4=Misc
    pub page: usize,
    pub entries: Vec<RecipeBookEntryUi>,
    pub ghost_slots: Vec<(usize, UiSlotDisplay)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecipeBookHitAction {
    ToggleOpen,
    ToggleCraftable,
    SelectTab(usize),
    PrevPage,
    NextPage,
    ClickRecipe(u32),
    FocusSearch,
}

impl RecipeBookModel {
    pub fn supports_menu(menu: ContainerMenuKind) -> bool {
        matches!(
            menu,
            ContainerMenuKind::Player
                | ContainerMenuKind::Crafting
                | ContainerMenuKind::Furnace
                | ContainerMenuKind::Smoker
                | ContainerMenuKind::BlastFurnace
        )
    }

    pub fn filtered_entries(
        &self,
        menu: ContainerMenuKind,
        slots: &[UiSlotDisplay],
    ) -> Vec<(usize, bool)> {
        let is_furnace_menu = matches!(
            menu,
            ContainerMenuKind::Furnace
                | ContainerMenuKind::Smoker
                | ContainerMenuKind::BlastFurnace
        );
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (idx, e) in self.entries.iter().enumerate() {
            if is_furnace_menu != e.is_furnace {
                continue;
            }
            if !is_furnace_menu
                && menu == ContainerMenuKind::Player
                && (e.width > 2 || e.height > 2)
            {
                continue;
            }
            let tab_ok = match self.active_tab {
                1 => e.category_id == 2, // equipment
                2 => e.category_id == 0, // building
                3 => e.category_id == 1, // redstone
                4 => e.category_id >= 3, // misc
                _ => true,
            };
            if !tab_ok {
                continue;
            }
            if !q.is_empty() && !e.result_label.to_ascii_lowercase().contains(&q) {
                continue;
            }
            let craftable = is_recipe_craftable(e, slots);
            if self.craftable_only && !craftable {
                continue;
            }
            out.push((idx, craftable));
        }
        out
    }
}

fn is_recipe_craftable(entry: &RecipeBookEntryUi, slots: &[UiSlotDisplay]) -> bool {
    let mut avail: Vec<(u32, u8)> = slots
        .iter()
        .filter(|s| s.count > 0 && s.item_id > 0)
        .map(|s| (s.item_id, s.count))
        .collect();
    for req in &entry.ingredients {
        if req.is_empty() {
            continue;
        }
        if let Some((_, cnt)) = avail
            .iter_mut()
            .find(|(id, cnt)| *cnt > 0 && req.contains(id))
        {
            *cnt -= 1;
        } else {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Default)]
pub struct ContainerWindowModel {
    pub open: bool,
    pub container_id: i32,
    pub state_id: i32,
    pub menu: ContainerMenuKind,
    pub title: String,
    pub slots: Vec<UiSlotDisplay>,
    pub carried: UiSlotDisplay,
    pub furnace_data: [i16; 4], // [burn_left, burn_max, cook_prog, cook_total]
    pub brewing_data: [i16; 4], // [brew_time, fuel, total_brew_time, total_fuel]
    pub enchant_costs: [i16; 3], // CONTAINER_SET_DATA 0..=2
    pub enchant_clue_ids: [i16; 3], // CONTAINER_SET_DATA 4..=6
    pub enchant_clue_lvls: [i16; 3], // CONTAINER_SET_DATA 7..=9
    pub anvil_cost: i16,        // CONTAINER_SET_DATA 0
    pub anvil_rename_text: String,
    pub anvil_rename_focused: bool,
    pub glint_time: f32,
    pub cursor_px: [f32; 2],
    pub hovered_slot: Option<usize>,
    pub recipe_book: RecipeBookModel,
}

fn container_panel_bounds(sw: f32, sh: f32, menu: ContainerMenuKind) -> [f32; 4] {
    let pw = 408.0f32;
    let ph = match menu {
        ContainerMenuKind::DoubleChest => 438.0,
        ContainerMenuKind::Chest => 332.0,
        _ => 328.0,
    };
    let px = ((sw * 0.5) - pw * 0.5).max(12.0);
    let py = ((sh * 0.5) - ph * 0.5 - 8.0).max(16.0);
    [px, py, pw, ph]
}

/// Computes exact `(slot_index, [x, y, size, size])` pixel rects for any open Vanilla container window.
pub fn container_slot_rects(sw: f32, sh: f32, menu: ContainerMenuKind) -> Vec<(usize, [f32; 4])> {
    let [px, py, _pw, _ph] = container_panel_bounds(sw, sh, menu);
    let cell = 36.0f32;
    let gap = 4.0f32;
    let gx = px + 24.0;
    let mut out = Vec::with_capacity(menu.total_slots());

    let inv_y = match menu {
        ContainerMenuKind::DoubleChest => {
            let cy = py + 36.0;
            for row in 0..6usize {
                for col in 0..9usize {
                    out.push((
                        row * 9 + col,
                        [
                            gx + (col as f32) * (cell + gap),
                            cy + (row as f32) * (cell + gap),
                            cell,
                            cell,
                        ],
                    ));
                }
            }
            cy + 6.0 * (cell + gap) + 12.0
        }
        ContainerMenuKind::Chest => {
            let cy = py + 36.0;
            for row in 0..3usize {
                for col in 0..9usize {
                    out.push((
                        row * 9 + col,
                        [
                            gx + (col as f32) * (cell + gap),
                            cy + (row as f32) * (cell + gap),
                            cell,
                            cell,
                        ],
                    ));
                }
            }
            cy + 3.0 * (cell + gap) + 12.0
        }
        ContainerMenuKind::Crafting => {
            let cy = py + 36.0;
            let crx = gx + 38.0;
            for row in 0..3usize {
                for col in 0..3usize {
                    out.push((
                        1 + row * 3 + col,
                        [
                            crx + (col as f32) * (cell + gap),
                            cy + (row as f32) * (cell + gap),
                            cell,
                            cell,
                        ],
                    ));
                }
            }
            out.push((
                0,
                [crx + 3.0 * (cell + gap) + 46.0, cy + cell + gap, cell, cell],
            ));
            cy + 3.0 * (cell + gap) + 12.0
        }
        ContainerMenuKind::Enchantment => {
            let cy = py + 76.0;
            out.push((0, [gx + 10.0, cy, cell, cell])); // item to enchant
            out.push((1, [gx + 54.0, cy, cell, cell])); // lapis lazuli
            py + 168.0
        }
        ContainerMenuKind::Anvil => {
            let cy = py + 88.0;
            out.push((0, [gx + 26.0, cy, cell, cell])); // left input
            out.push((1, [gx + 124.0, cy, cell, cell])); // right input
            out.push((2, [gx + 250.0, cy, cell, cell])); // output
            py + 168.0
        }
        ContainerMenuKind::Grindstone => {
            let cy = py + 42.0;
            out.push((0, [gx + 76.0, cy, cell, cell])); // top input
            out.push((1, [gx + 76.0, cy + 46.0, cell, cell])); // bottom input
            out.push((2, [gx + 224.0, cy + 23.0, cell, cell])); // output
            py + 168.0
        }
        ContainerMenuKind::BrewingStand => {
            out.push((0, [gx + 96.0, py + 98.0, cell, cell])); // left bottle
            out.push((1, [gx + 158.0, py + 114.0, cell, cell])); // center bottle
            out.push((2, [gx + 220.0, py + 98.0, cell, cell])); // right bottle
            out.push((3, [gx + 158.0, py + 36.0, cell, cell])); // top ingredient
            out.push((4, [gx + 28.0, py + 36.0, cell, cell])); // top-left fuel
            py + 168.0
        }
        ContainerMenuKind::Mount { columns } => {
            let cy = py + 38.0;
            out.push((0, [gx, cy, cell, cell])); // saddle slot
            out.push((1, [gx, cy + 44.0, cell, cell])); // horse armor slot
            let cols = (columns as usize).min(5);
            if cols > 0 {
                let cx0 = gx + 150.0;
                for row in 0..3usize {
                    for col in 0..cols {
                        out.push((
                            2 + row * cols + col,
                            [
                                cx0 + (col as f32) * (cell + gap),
                                cy + (row as f32) * (cell + gap),
                                cell,
                                cell,
                            ],
                        ));
                    }
                }
            }
            py + 168.0
        }
        ContainerMenuKind::Furnace
        | ContainerMenuKind::Smoker
        | ContainerMenuKind::BlastFurnace => {
            let cy = py + 44.0;
            let fx = gx + 80.0;
            out.push((0, [fx, cy, cell, cell])); // input
            out.push((1, [fx, cy + cell + 28.0, cell, cell])); // fuel
            out.push((2, [fx + 108.0, cy + (cell + 28.0) * 0.5, cell, cell])); // output
            py + 168.0
        }
        ContainerMenuKind::Player => {
            let cy = py + 36.0;
            // 4 armor slots (5=helmet..8=boots)
            for (i, sidx) in (5..=8usize).enumerate() {
                if i < 3 {
                    out.push((sidx, [gx, cy + (i as f32) * (cell + gap), cell, cell]));
                } else {
                    out.push((sidx, [gx + cell + gap, cy + 2.0 * (cell + gap), cell, cell]));
                }
            }
            // Offhand (45)
            out.push((45, [gx + cell + gap, cy + cell + gap, cell, cell]));
            // 2x2 craft grid (1..=4) + output (0)
            let crx = gx + 3.0 * (cell + gap) + 14.0;
            for row in 0..2usize {
                for col in 0..2usize {
                    out.push((
                        1 + row * 2 + col,
                        [
                            crx + (col as f32) * (cell + gap),
                            cy + (row as f32) * (cell + gap),
                            cell,
                            cell,
                        ],
                    ));
                }
            }
            out.push((
                0,
                [
                    crx + 2.0 * (cell + gap) + 32.0,
                    cy + (cell + gap) * 0.5,
                    cell,
                    cell,
                ],
            ));
            cy + 3.0 * (cell + gap) + 12.0
        }
    };

    let main_base = match menu {
        ContainerMenuKind::Player => 9usize,
        ContainerMenuKind::Crafting => 10,
        ContainerMenuKind::Chest => 27,
        ContainerMenuKind::DoubleChest => 54,
        ContainerMenuKind::Enchantment => 2,
        ContainerMenuKind::BrewingStand => 5,
        ContainerMenuKind::Anvil
        | ContainerMenuKind::Grindstone
        | ContainerMenuKind::Furnace
        | ContainerMenuKind::Smoker
        | ContainerMenuKind::BlastFurnace => 3,
        ContainerMenuKind::Mount { columns } => 2 + (columns as usize) * 3,
    };
    for row in 0..3usize {
        for col in 0..9usize {
            out.push((
                main_base + row * 9 + col,
                [
                    gx + (col as f32) * (cell + gap),
                    inv_y + (row as f32) * (cell + gap),
                    cell,
                    cell,
                ],
            ));
        }
    }
    let hot_y = inv_y + 3.0 * (cell + gap) + 10.0;
    for col in 0..9usize {
        out.push((
            main_base + 27 + col,
            [gx + (col as f32) * (cell + gap), hot_y, cell, cell],
        ));
    }
    out
}

pub fn hit_test_container_slot(
    sw: f32,
    sh: f32,
    menu: ContainerMenuKind,
    cursor: [f32; 2],
) -> Option<usize> {
    for (slot_idx, [x, y, w, h]) in container_slot_rects(sw, sh, menu) {
        if cursor[0] >= x && cursor[0] <= x + w && cursor[1] >= y && cursor[1] <= y + h {
            return Some(slot_idx);
        }
    }
    None
}

pub fn is_inside_container_panel(
    sw: f32,
    sh: f32,
    menu: ContainerMenuKind,
    cursor: [f32; 2],
) -> bool {
    let [px, py, pw, ph] = container_panel_bounds(sw, sh, menu);
    cursor[0] >= px && cursor[0] <= px + pw && cursor[1] >= py && cursor[1] <= py + ph
}

pub fn enchant_offer_rects(sw: f32, sh: f32) -> [[f32; 4]; 3] {
    let [px, py, _pw, _ph] = container_panel_bounds(sw, sh, ContainerMenuKind::Enchantment);
    let ox = px + 132.0;
    let ow = 250.0;
    let oh = 36.0;
    [
        [ox, py + 38.0, ow, oh],
        [ox, py + 78.0, ow, oh],
        [ox, py + 118.0, ow, oh],
    ]
}

pub fn anvil_rename_box_rect(sw: f32, sh: f32) -> [f32; 4] {
    let [px, py, pw, _ph] = container_panel_bounds(sw, sh, ContainerMenuKind::Anvil);
    [px + 84.0, py + 40.0, pw - 108.0, 28.0]
}

/// Hit-tests interactive Enchanting offer buttons (`0..=2`) and Anvil rename input box.
pub fn hit_test_container_extra(
    sw: f32,
    sh: f32,
    container: &ContainerWindowModel,
    cursor: [f32; 2],
) -> Option<ContainerExtraHit> {
    match container.menu {
        ContainerMenuKind::Enchantment => {
            for (idx, rect) in enchant_offer_rects(sw, sh).into_iter().enumerate() {
                if point_in_rect(cursor, rect) {
                    return Some(ContainerExtraHit::EnchantButton(idx));
                }
            }
            None
        }
        ContainerMenuKind::Anvil => {
            if point_in_rect(cursor, anvil_rename_box_rect(sw, sh)) {
                Some(ContainerExtraHit::AnvilRenameBox)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn recipe_book_toggle_rect(sw: f32, sh: f32, menu: ContainerMenuKind) -> [f32; 4] {
    let [px, py, pw, _ph] = container_panel_bounds(sw, sh, menu);
    [px + pw - 62.0, py + 8.0, 44.0, 22.0]
}

fn recipe_book_panel_bounds(sw: f32, sh: f32, menu: ContainerMenuKind) -> [f32; 4] {
    let [px, py, _pw, ph] = container_panel_bounds(sw, sh, menu);
    let rw = 216.0f32;
    let rx = (px - rw - 8.0).max(8.0);
    [rx, py, rw, ph]
}

fn point_in_rect(p: [f32; 2], r: [f32; 4]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

pub fn hit_test_recipe_book(
    sw: f32,
    sh: f32,
    container: &ContainerWindowModel,
    cursor: [f32; 2],
) -> Option<RecipeBookHitAction> {
    if !RecipeBookModel::supports_menu(container.menu) {
        return None;
    }
    if point_in_rect(cursor, recipe_book_toggle_rect(sw, sh, container.menu)) {
        return Some(RecipeBookHitAction::ToggleOpen);
    }
    if !container.recipe_book.open {
        return None;
    }
    let [rx, ry, rw, rh] = recipe_book_panel_bounds(sw, sh, container.menu);
    if !point_in_rect(cursor, [rx, ry, rw, rh]) {
        return None;
    }
    // Search box + Craftable toggle
    if point_in_rect(cursor, [rx + 10.0, ry + 32.0, 140.0, 24.0]) {
        return Some(RecipeBookHitAction::FocusSearch);
    }
    if point_in_rect(cursor, [rx + 156.0, ry + 32.0, 50.0, 24.0]) {
        return Some(RecipeBookHitAction::ToggleCraftable);
    }
    // 5 Category tabs
    for tab in 0..5usize {
        let tx = rx + 10.0 + (tab as f32) * 39.5;
        if point_in_rect(cursor, [tx, ry + 62.0, 36.0, 20.0]) {
            return Some(RecipeBookHitAction::SelectTab(tab));
        }
    }
    // Pagination footer
    if point_in_rect(cursor, [rx + 12.0, ry + rh - 30.0, 62.0, 20.0]) {
        return Some(RecipeBookHitAction::PrevPage);
    }
    if point_in_rect(cursor, [rx + rw - 74.0, ry + rh - 30.0, 62.0, 20.0]) {
        return Some(RecipeBookHitAction::NextPage);
    }
    // 4x5 Recipe Grid
    let filtered = container
        .recipe_book
        .filtered_entries(container.menu, &container.slots);
    let per_page = 20usize;
    let total_pages = filtered.len().max(1).div_ceil(per_page);
    let page = container
        .recipe_book
        .page
        .min(total_pages.saturating_sub(1));
    let start = page * per_page;
    let gx = rx + 16.0;
    let gy = ry + 90.0;
    for i in 0..per_page {
        let Some(&(entry_idx, _craftable)) = filtered.get(start + i) else {
            break;
        };
        let col = i % 4;
        let row = i / 4;
        let cell_r = [
            gx + (col as f32) * 46.0,
            gy + (row as f32) * 40.0,
            38.0,
            34.0,
        ];
        if point_in_rect(cursor, cell_r) {
            return Some(RecipeBookHitAction::ClickRecipe(
                container.recipe_book.entries[entry_idx].id,
            ));
        }
    }
    None
}

pub fn is_inside_recipe_book_panel(
    sw: f32,
    sh: f32,
    container: &ContainerWindowModel,
    cursor: [f32; 2],
) -> bool {
    container.recipe_book.open
        && RecipeBookModel::supports_menu(container.menu)
        && point_in_rect(cursor, recipe_book_panel_bounds(sw, sh, container.menu))
}

/// Computes Vanilla-style `(rgba, remaining_ratio)` for a damaged item's durability bar (`green -> yellow -> red`).
pub fn durability_bar_color_and_ratio(damage: u16, max_damage: u16) -> Option<([u8; 4], f32)> {
    if damage == 0 || max_damage == 0 {
        return None;
    }
    let rem =
        ((f32::from(max_damage.saturating_sub(damage))) / f32::from(max_damage)).clamp(0.0, 1.0);
    let color = if rem >= 0.5 {
        let t = (rem - 0.5) * 2.0; // 0 = yellow, 1 = green
        let r = (250.0 - 186.0 * t).round() as u8;
        let g = (232.0 + 13.0 * t).round() as u8;
        let b = (48.0 + 28.0 * t).round() as u8;
        [r, g, b, 255]
    } else {
        let t = rem * 2.0; // 0 = red, 1 = yellow
        let r = (245.0 + 5.0 * t).round() as u8;
        let g = (48.0 + 184.0 * t).round() as u8;
        [r, g, 48, 255]
    };
    Some((color, rem))
}

fn push_slot_durability_bar(
    out: &mut Vec<UiVertex>,
    screen: (f32, f32),
    slot_rect: [f32; 3],
    damage: u16,
    max_damage: u16,
) {
    let Some((color, rem)) = durability_bar_color_and_ratio(damage, max_damage) else {
        return;
    };
    let (sw, sh) = screen;
    let [sx, sy, slot_size] = slot_rect;
    let bar_w = (slot_size - 10.0).max(12.0);
    let bx = sx + 5.0;
    let by = sy + slot_size - 6.0;
    push_rect_px(out, sw, sh, [bx, by, bar_w, 3.5], [10, 12, 16, 245]);
    let fill_w = (bar_w * rem).max(1.5);
    push_rect_px(out, sw, sh, [bx, by, fill_w, 2.5], color);
}

#[derive(Debug, Clone)]
pub struct F3DebugInfo {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub sky_light: u8,
    pub block_light: u8,
    pub biome_name: String,
    pub targeted_block: Option<[i32; 3]>,
    pub targeted_block_name: String,
    pub targeted_block_props: Vec<String>,
    pub rendered_sections: usize,
    pub total_sections: usize,
    pub render_distance: u8,
    pub fov_deg: f32,
    pub vsync: bool,
    pub max_fps: u32,
    pub gui_scale: u8,
    pub server_label: String,
}

impl Default for F3DebugInfo {
    fn default() -> Self {
        Self {
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            sky_light: 15,
            block_light: 0,
            biome_name: "minecraft:plains".into(),
            targeted_block: None,
            targeted_block_name: String::new(),
            targeted_block_props: Vec::new(),
            rendered_sections: 0,
            total_sections: 0,
            render_distance: 8,
            fov_deg: 75.0,
            vsync: false,
            max_fps: 260,
            gui_scale: 1,
            server_label: "MULTIPLAYER".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HudModel {
    pub width: u32,
    pub height: u32,
    pub selected_slot: usize,
    pub hotbar_top_colors: [[u8; 4]; 9],
    pub hotbar_side_colors: [[u8; 4]; 9],
    pub inventory_slots: [UiSlotDisplay; 36],
    pub health: f32,
    pub food: i32,
    pub air_supply: i32,
    pub head_in_water: bool,
    pub head_in_lava: bool,
    pub on_fire: bool,
    pub anim_phase: f32,
    pub armor_points: u8,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub mount_jump_charge: Option<f32>,
    pub mount_hint: Option<String>,
    pub day_time_ticks: i64,
    pub hand_swing: f32,
    pub survival_physics: bool,
    pub sneaking: bool,
    pub paused: bool,
    pub inventory_open: bool,
    pub chat_open: bool,
    pub f3_open: bool,
    pub f3: F3DebugInfo,
    pub chat_input: String,
    pub tab_hint: String,
    pub fps: u32,
    pub frame_ms: f32,
    pub camera_pos: [f32; 3],
    pub chunk_count: usize,
    pub entity_count: usize,
    pub effect_badges: Vec<(String, [u8; 4])>,
    pub chat_lines: Vec<String>,
    pub container: ContainerWindowModel,
}

impl Default for HudModel {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            selected_slot: 0,
            hotbar_top_colors: [[128, 128, 128, 255]; 9],
            hotbar_side_colors: [[100, 100, 100, 255]; 9],
            inventory_slots: [UiSlotDisplay::default(); 36],
            health: 20.0,
            food: 20,
            air_supply: 300,
            head_in_water: false,
            head_in_lava: false,
            on_fire: false,
            anim_phase: 0.0,
            armor_points: 0,
            xp_level: 0,
            xp_progress: 0.0,
            mount_jump_charge: None,
            mount_hint: None,
            day_time_ticks: 1000,
            hand_swing: 0.0,
            survival_physics: true,
            sneaking: false,
            paused: false,
            inventory_open: false,
            chat_open: false,
            f3_open: false,
            f3: F3DebugInfo::default(),
            chat_input: String::new(),
            tab_hint: String::new(),
            fps: 0,
            frame_ms: 0.0,
            camera_pos: [8.0, -56.0, 8.0],
            chunk_count: 0,
            entity_count: 0,
            effect_badges: Vec::new(),
            chat_lines: Vec::new(),
            container: ContainerWindowModel::default(),
        }
    }
}

fn day_phase_label(day_ticks: i64) -> &'static str {
    let t = day_ticks.rem_euclid(24_000);
    if t < 4_500 {
        "MORNING"
    } else if t < 11_500 {
        "NOON"
    } else if t < 13_800 {
        "SUNSET"
    } else if t < 22_200 {
        "NIGHT"
    } else {
        "DAWN"
    }
}

/// Builds all 2D UI triangles (Telemetry + Crosshair + Hearts + Hunger + Hotbar w/ Stack Counts +
/// Held Item Banner + Chat Feed + Interactive `T` Chat Bar + `E` Inventory/Crafting + Death/Pause Menus).
pub fn build_full_ui_vertices(m: &HudModel) -> Vec<UiVertex> {
    let sw = m.width.max(1) as f32;
    let sh = m.height.max(1) as f32;
    let mut out = Vec::with_capacity(4096);

    // 0. Underwater / Lava Screen Tint & Animated On-Fire Screen Overlay
    if m.head_in_lava {
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [214, 58, 12, 118]);
    } else if m.head_in_water {
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [24, 78, 178, 58]);
    }
    if m.on_fire {
        let col_w = (sw / 12.0).max(40.0);
        for i in 0..12 {
            let phase = m.anim_phase * 9.0 + (i as f32) * 1.1;
            let bob = phase.sin() * 18.0 + (phase * 1.7).cos() * 10.0;
            let flame_h = (sh * 0.19 + bob).max(42.0);
            let fx = (i as f32) * col_w;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [fx, sh - flame_h, col_w + 2.0, flame_h],
                [248, 112, 18, 136],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [
                    fx + col_w * 0.18,
                    sh - flame_h * 0.62,
                    col_w * 0.64,
                    flame_h * 0.62,
                ],
                [255, 214, 52, 152],
            );
        }
    }

    // 1. Top-Left Crisp Telemetry or Full Vanilla-Style F3 Debug Screen
    if m.f3_open {
        let bx = m.camera_pos[0].floor() as i32;
        let by = m.camera_pos[1].floor() as i32;
        let bz = m.camera_pos[2].floor() as i32;
        let cx_ch = bx.div_euclid(16);
        let cy_ch = by.div_euclid(16);
        let cz_ch = bz.div_euclid(16);
        let rx = bx.rem_euclid(16);
        let ry = by.rem_euclid(16);
        let rz = bz.rem_euclid(16);
        let yaw_norm = ((m.f3.yaw_deg % 360.0) + 540.0) % 360.0 - 180.0;
        let facing = if (-45.0..45.0).contains(&yaw_norm) {
            "SOUTH (+Z)"
        } else if (45.0..135.0).contains(&yaw_norm) {
            "WEST (-X)"
        } else if (-135.0..-45.0).contains(&yaw_norm) {
            "EAST (+X)"
        } else {
            "NORTH (-Z)"
        };
        let fps_cap = if m.f3.max_fps >= 260 {
            "INF".to_string()
        } else {
            m.f3.max_fps.to_string()
        };
        let day_num = m.day_time_ticks.div_euclid(24_000);
        let day_ticks = m.day_time_ticks.rem_euclid(24_000);
        let left_lines = [
            format!("SOLARA-GROUND 26.3 (PROTOCOL 777 / {})", m.f3.server_label),
            format!(
                "{} FPS ({:.2} MS) | VSYNC: {} | CAP: {}",
                m.fps,
                m.frame_ms,
                if m.f3.vsync { "ON" } else { "OFF" },
                fps_cap
            ),
            format!(
                "C: {}/{} SECTIONS | CHUNKS: {} | E: {}",
                m.f3.rendered_sections, m.f3.total_sections, m.chunk_count, m.entity_count
            ),
            format!(
                "XYZ: {:.3} / {:.3} / {:.3}",
                m.camera_pos[0], m.camera_pos[1], m.camera_pos[2]
            ),
            format!("BLOCK: {} {} {} [{} {} {}]", bx, by, bz, rx, ry, rz),
            format!("CHUNK: {} {} {}", cx_ch, cy_ch, cz_ch),
            format!(
                "FACING: {} ({:.1} / {:.1})",
                facing, yaw_norm, m.f3.pitch_deg
            ),
            format!(
                "LIGHT: {} ({} SKY, {} BLOCK) | BIOME: {}",
                m.f3.sky_light.max(m.f3.block_light),
                m.f3.sky_light,
                m.f3.block_light,
                m.f3.biome_name.to_ascii_uppercase()
            ),
            format!(
                "DAY {} ({} {}) | MODE: {}",
                day_num,
                day_phase_label(m.day_time_ticks),
                day_ticks,
                if m.survival_physics {
                    "SURVIVAL"
                } else {
                    "FLY"
                }
            ),
        ];
        for (i, line) in left_lines.iter().enumerate() {
            let ly = 8.0 + (i as f32) * 18.0;
            let lw = (line.len() as f32 * 8.4 + 12.0).min(sw * 0.56);
            push_rect_px(
                &mut out,
                sw,
                sh,
                [6.0, ly - 2.0, lw, 16.0],
                [12, 16, 22, 178],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (12.0, ly + 1.0),
                1.4,
                line,
                if i == 0 {
                    [112, 242, 176, 255]
                } else {
                    [236, 242, 252, 255]
                },
            );
        }

        let mut right_lines = vec![
            format!(
                "RUST NATIVE WGPU | {}-{}",
                std::env::consts::OS.to_ascii_uppercase(),
                std::env::consts::ARCH.to_ascii_uppercase()
            ),
            format!(
                "DISPLAY: {}X{} | FOV: {:.0} | RD: {} | GUI: {}X",
                m.width, m.height, m.f3.fov_deg, m.f3.render_distance, m.f3.gui_scale
            ),
            format!(
                "ENV: {} | AIR: {}/300 | FIRE: {}",
                if m.head_in_lava {
                    "LAVA"
                } else if m.head_in_water {
                    "WATER"
                } else {
                    "AIR"
                },
                m.air_supply,
                if m.on_fire { "YES" } else { "NO" }
            ),
        ];
        if let Some(tb) = m.f3.targeted_block {
            right_lines.push(format!("TARGETED BLOCK: {}, {}, {}", tb[0], tb[1], tb[2]));
            if !m.f3.targeted_block_name.is_empty() {
                right_lines.push(m.f3.targeted_block_name.to_ascii_uppercase());
            }
            for prop in m.f3.targeted_block_props.iter().take(6) {
                right_lines.push(prop.to_ascii_uppercase());
            }
        }
        for (i, line) in right_lines.iter().enumerate() {
            let ly = 8.0 + (i as f32) * 18.0;
            let lw = (line.len() as f32 * 8.4 + 12.0).min(sw * 0.44);
            let rx_pos = (sw - lw - 6.0).max(sw * 0.52);
            push_rect_px(
                &mut out,
                sw,
                sh,
                [rx_pos, ly - 2.0, lw, 16.0],
                [12, 16, 22, 178],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (rx_pos + 6.0, ly + 1.0),
                1.4,
                line,
                if i == 0 {
                    [112, 242, 176, 255]
                } else {
                    [226, 236, 250, 255]
                },
            );
        }
    } else {
        push_rect_px(
            &mut out,
            sw,
            sh,
            [10.0, 10.0, 520.0, 60.0],
            [14, 16, 22, 172],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (18.0, 16.0),
            2.0,
            &format!(
                "SOLARA 26.3 | {} FPS ({:.1} MS) | {}",
                m.fps,
                m.frame_ms,
                day_phase_label(m.day_time_ticks)
            ),
            [110, 235, 165, 255],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (18.0, 34.0),
            1.8,
            &format!(
                "XYZ {:.0} {:.0} {:.0} | CHUNKS {} | ENT {} | {}",
                m.camera_pos[0],
                m.camera_pos[1],
                m.camera_pos[2],
                m.chunk_count,
                m.entity_count,
                if m.survival_physics {
                    if m.sneaking {
                        "SURVIVAL [CROUCH]"
                    } else {
                        "SURVIVAL"
                    }
                } else {
                    "FLY"
                }
            ),
            [228, 235, 248, 255],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (18.0, 52.0),
            1.5,
            "[F3] DEBUG  [E] INV  [T] CHAT  [F] WALK/FLY  [ESC] MENU",
            [176, 192, 218, 235],
        );
    }

    // 1b. Top-Right Active Status Potion Effect Badges
    for (idx, (label, accent)) in m.effect_badges.iter().take(6).enumerate() {
        let bx = (sw - 176.0).max(540.0);
        let by = 12.0 + (idx as f32) * 26.0;
        push_rect_px(&mut out, sw, sh, [bx, by, 164.0, 22.0], [16, 20, 28, 205]);
        push_rect_px(&mut out, sw, sh, [bx, by, 5.0, 22.0], *accent);
        push_text_px(
            &mut out,
            (sw, sh),
            (bx + 12.0, by + 5.0),
            1.6,
            label,
            [242, 246, 255, 250],
        );
    }

    // 2. Center Crosshair (when playing actively)
    let cx = (sw * 0.5).floor();
    let cy = (sh * 0.5).floor();
    let modal_open =
        m.paused || m.inventory_open || m.container.open || m.chat_open || m.health <= 0.0;
    if !modal_open {
        push_rect_px(
            &mut out,
            sw,
            sh,
            [cx - 9.0, cy - 2.0, 18.0, 4.0],
            [20, 20, 24, 180],
        );
        push_rect_px(
            &mut out,
            sw,
            sh,
            [cx - 2.0, cy - 9.0, 4.0, 18.0],
            [20, 20, 24, 180],
        );
        push_rect_px(
            &mut out,
            sw,
            sh,
            [cx - 8.0, cy - 1.0, 16.0, 2.0],
            [245, 248, 255, 235],
        );
        push_rect_px(
            &mut out,
            sw,
            sh,
            [cx - 1.0, cy - 8.0, 2.0, 16.0],
            [245, 248, 255, 235],
        );

        // First-Person Right-Hand / Held Block-Item View (never clips into walls!)
        let swing_arc = (m.hand_swing * std::f32::consts::PI).sin();
        let hx = sw - 185.0 - swing_arc * 52.0;
        let hy = sh - 148.0 + swing_arc * 34.0;
        let sel_disp = m.inventory_slots[m.selected_slot.min(8)];
        if sel_disp.count > 0 {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx, hy, 108.0, 28.0],
                [
                    sel_disp.top_color[0],
                    sel_disp.top_color[1],
                    sel_disp.top_color[2],
                    255,
                ],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx, hy + 28.0, 54.0, 96.0],
                [
                    sel_disp.side_color[0],
                    sel_disp.side_color[1],
                    sel_disp.side_color[2],
                    255,
                ],
            );
            let dark = [
                ((u16::from(sel_disp.side_color[0]) * 3) / 4) as u8,
                ((u16::from(sel_disp.side_color[1]) * 3) / 4) as u8,
                ((u16::from(sel_disp.side_color[2]) * 3) / 4) as u8,
                255,
            ];
            push_rect_px(&mut out, sw, sh, [hx + 54.0, hy + 28.0, 54.0, 96.0], dark);
        } else {
            // Bare right arm
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx + 24.0, hy + 10.0, 68.0, 22.0],
                [228, 182, 148, 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx + 24.0, hy + 32.0, 68.0, 118.0],
                [198, 152, 122, 255],
            );
        }
    }

    // 3. Bottom 9-Slot Hotbar + 10 Survival Hearts + 10 Hunger Icons + Stack Counts
    let slot_px = 44.0f32;
    let gap_px = 4.0f32;
    let total_w = 9.0 * slot_px + 8.0 * gap_px + 12.0;
    let bar_x = ((sw - total_w) * 0.5).floor();
    let bar_y = (sh - slot_px - 22.0).max(64.0);

    let hp_half_units = m.health.clamp(0.0, 20.0).ceil() as i32;
    let hearts_y = bar_y - 28.0;

    // 10 Silver Armor Chestplate Icons (when wearing armor!)
    if m.armor_points > 0 {
        let armor_y = hearts_y - 16.0;
        let ap = i32::from(m.armor_points.min(20));
        for a in 0..10i32 {
            let ax = bar_x + (a as f32) * 17.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [ax, armor_y, 14.0, 13.0],
                [22, 26, 34, 220],
            );
            let thresh = (a + 1) * 2;
            if ap >= thresh {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [ax + 2.0, armor_y + 2.0, 10.0, 9.0],
                    [208, 220, 236, 255],
                );
            } else if ap == thresh - 1 {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [ax + 2.0, armor_y + 2.0, 5.0, 9.0],
                    [208, 220, 236, 255],
                );
            }
        }
    }

    // Mount Jump Charge Bar (replaces XP bar while riding Horse/Donkey/Mule) or XP Bar
    let xp_bar_y = bar_y - 12.0;
    if let Some(jump_charge) = m.mount_jump_charge {
        push_rect_px(
            &mut out,
            sw,
            sh,
            [bar_x, xp_bar_y, total_w, 6.0],
            [24, 24, 34, 225],
        );
        let clamped = jump_charge.clamp(0.0, 1.0);
        let fill_w = (total_w * clamped).floor();
        if fill_w > 0.0 {
            let color = if clamped >= 0.85 {
                [246, 206, 62, 255]
            } else {
                [92, 232, 168, 255]
            };
            push_rect_px(&mut out, sw, sh, [bar_x, xp_bar_y, fill_w, 6.0], color);
        }
    } else {
        push_rect_px(
            &mut out,
            sw,
            sh,
            [bar_x, xp_bar_y, total_w, 5.0],
            [20, 32, 22, 215],
        );
        let fill_w = (total_w * m.xp_progress.clamp(0.0, 1.0)).floor();
        if fill_w > 0.0 {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [bar_x, xp_bar_y, fill_w, 5.0],
                [118, 246, 92, 255],
            );
        }
        if m.xp_level > 0 {
            let lvl_str = m.xp_level.to_string();
            let lx = cx - (lvl_str.len() as f32) * 5.5;
            push_text_px(
                &mut out,
                (sw, sh),
                (lx, xp_bar_y - 11.0),
                1.7,
                &lvl_str,
                [138, 255, 108, 255],
            );
        }
    }
    if let Some(ref hint) = m.mount_hint {
        let hx = (cx - (hint.len() as f32) * 3.8).max(16.0);
        push_text_px(
            &mut out,
            (sw, sh),
            (hx, xp_bar_y - 36.0),
            1.35,
            hint,
            [236, 246, 255, 245],
        );
    }
    for h in 0..10i32 {
        let hx = bar_x + (h as f32) * 17.0;
        push_rect_px(
            &mut out,
            sw,
            sh,
            [hx, hearts_y, 14.0, 13.0],
            [28, 18, 22, 220],
        );
        let full_thresh = (h + 1) * 2;
        if hp_half_units >= full_thresh {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx + 2.0, hearts_y + 2.0, 10.0, 9.0],
                [232, 46, 62, 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx + 3.0, hearts_y + 3.0, 3.0, 3.0],
                [255, 160, 170, 255],
            );
        } else if hp_half_units == full_thresh - 1 {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [hx + 2.0, hearts_y + 2.0, 5.0, 9.0],
                [232, 46, 62, 255],
            );
        }
    }

    let food_units = m.food.clamp(0, 20);
    for f in 0..10i32 {
        let fx = (bar_x + total_w - 14.0) - (f as f32) * 17.0;
        push_rect_px(
            &mut out,
            sw,
            sh,
            [fx, hearts_y, 14.0, 13.0],
            [28, 22, 16, 220],
        );
        let full_thresh = (f + 1) * 2;
        if food_units >= full_thresh {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [fx + 2.0, hearts_y + 2.0, 10.0, 9.0],
                [212, 136, 56, 255],
            );
        } else if food_units == full_thresh - 1 {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [fx + 2.0, hearts_y + 2.0, 5.0, 9.0],
                [212, 136, 56, 255],
            );
        }
    }

    // 10 Oxygen Air Bubbles above Hunger Bar when submerged or recovering air
    if m.head_in_water || m.air_supply < 300 {
        let air_y = hearts_y - 16.0;
        let bubbles = (m.air_supply.clamp(0, 300) * 10 + 299) / 300;
        for b in 0..10i32 {
            let bx = (bar_x + total_w - 14.0) - (b as f32) * 17.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [bx + 1.0, air_y + 1.0, 12.0, 12.0],
                [16, 36, 68, 210],
            );
            if b < bubbles {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [bx + 2.0, air_y + 2.0, 10.0, 10.0],
                    [78, 198, 252, 245],
                );
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [bx + 4.0, air_y + 4.0, 3.0, 3.0],
                    [225, 248, 255, 255],
                );
            }
        }
    }

    let sel = m.selected_slot.min(8);
    let held_disp = m.inventory_slots[sel];
    let held_label = held_disp.custom_name_str().unwrap_or(held_disp.label);
    if !held_label.is_empty() {
        let label_w = (held_label.len() as f32) * 9.6;
        let label_col = if held_disp.enchanted {
            [175, 224, 255, 255]
        } else {
            [248, 244, 186, 245]
        };
        push_text_px(
            &mut out,
            (sw, sh),
            (cx - label_w * 0.5, hearts_y - 18.0),
            1.6,
            held_label,
            label_col,
        );
    }

    push_rect_px(
        &mut out,
        sw,
        sh,
        [bar_x, bar_y - 6.0, total_w, slot_px + 12.0],
        [18, 20, 26, 196],
    );

    for i in 0..9usize {
        let sx = bar_x + 6.0 + (i as f32) * (slot_px + gap_px);
        let sy = bar_y;

        if i == sel {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [sx - 3.0, sy - 3.0, slot_px + 6.0, slot_px + 6.0],
                [248, 250, 255, 250],
            );
        }
        push_rect_px(
            &mut out,
            sw,
            sh,
            [sx, sy, slot_px, slot_px],
            [36, 40, 48, 230],
        );

        let slot_disp = m.inventory_slots[i];
        let (top_c, side_c, draw_icon) = if slot_disp.count > 0 {
            (slot_disp.top_color, slot_disp.side_color, true)
        } else if !m.survival_physics {
            (m.hotbar_top_colors[i], m.hotbar_side_colors[i], true)
        } else {
            ([0; 4], [0; 4], false)
        };

        if draw_icon {
            let shaded_side = [
                ((u16::from(side_c[0]) * 4) / 5) as u8,
                ((u16::from(side_c[1]) * 4) / 5) as u8,
                ((u16::from(side_c[2]) * 4) / 5) as u8,
                255,
            ];
            push_rect_px(
                &mut out,
                sw,
                sh,
                [sx + 8.0, sy + 8.0, slot_px - 16.0, 10.0],
                [top_c[0], top_c[1], top_c[2], 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [sx + 8.0, sy + 18.0, slot_px - 16.0, slot_px - 26.0],
                shaded_side,
            );
            if slot_disp.enchanted {
                push_slot_enchant_glint(
                    &mut out,
                    (sw, sh),
                    [sx + 6.0, sy + 6.0, slot_px - 12.0, slot_px - 12.0],
                    m.container.glint_time + (i as f32) * 0.35,
                );
            }
            if slot_disp.count > 1 {
                let cnt_txt = slot_disp.count.to_string();
                let tx = sx + slot_px - (cnt_txt.len() as f32) * 9.0 - 3.0;
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (tx, sy + slot_px - 13.0),
                    1.5,
                    &cnt_txt,
                    [255, 255, 255, 255],
                );
            }
            push_slot_durability_bar(
                &mut out,
                (sw, sh),
                [sx, sy, slot_px],
                slot_disp.damage,
                slot_disp.max_damage,
            );
        }
    }

    // 4. Recent Chat Feed (bottom-left above hotbar)
    if !m.chat_lines.is_empty() {
        let max_lines = if m.chat_open { 8 } else { 5 };
        let count = m.chat_lines.len().min(max_lines);
        let box_h = (count as f32) * 18.0 + 10.0;
        let box_y = (bar_y - 44.0 - box_h).max(76.0);
        push_rect_px(
            &mut out,
            sw,
            sh,
            [12.0, box_y, 500.0, box_h],
            [12, 14, 20, if m.chat_open { 215 } else { 150 }],
        );
        for (idx, line) in m.chat_lines.iter().rev().take(max_lines).rev().enumerate() {
            let clipped: String = line.chars().take(62).collect();
            push_text_px(
                &mut out,
                (sw, sh),
                (20.0, box_y + 6.0 + (idx as f32) * 18.0),
                1.7,
                &clipped,
                [240, 244, 255, 245],
            );
        }
    }

    // 5. Live Interactive Chat / Command Input Bar (`T` or `/`)
    if m.chat_open {
        let iy = sh - 22.0;
        push_rect_px(
            &mut out,
            sw,
            sh,
            [12.0, iy - 8.0, sw - 24.0, 24.0],
            [10, 12, 18, 235],
        );
        let shown: String = m.chat_input.chars().take(78).collect();
        push_text_px(
            &mut out,
            (sw, sh),
            (20.0, iy - 3.0),
            1.8,
            &format!("> {shown}_"),
            [120, 245, 178, 255],
        );
        if !m.tab_hint.is_empty() {
            push_text_px(
                &mut out,
                (sw, sh),
                (sw - 320.0, iy - 3.0),
                1.6,
                &format!("TAB: {}", m.tab_hint),
                [250, 224, 130, 245],
            );
        }
    }

    // 6. Interactive `E` Inventory & Quick-Crafting Overlay
    if m.inventory_open && !m.container.open {
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [8, 10, 16, 178]);
        let pw = 740.0f32;
        let ph = 340.0f32;
        let px = (cx - pw * 0.5).max(12.0);
        let py = (cy - ph * 0.5 - 16.0).max(20.0);

        push_rect_px(
            &mut out,
            sw,
            sh,
            [px - 3.0, py - 3.0, pw + 6.0, ph + 6.0],
            [110, 215, 158, 240],
        );
        push_rect_px(&mut out, sw, sh, [px, py, pw, ph], [22, 26, 34, 246]);

        push_text_px(
            &mut out,
            (sw, sh),
            (px + 20.0, py + 14.0),
            2.1,
            "INVENTORY & SURVIVAL CRAFTING",
            [110, 235, 165, 255],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (px + 20.0, py + 38.0),
            1.5,
            "[X] EQUIP NEXT BACKPACK ITEM TO HOTBAR   [E / ESC] CLOSE",
            [188, 202, 226, 240],
        );

        // 3x9 Backpack Grid (slots 9..36)
        let cell = 38.0f32;
        let cgap = 4.0f32;
        let gx = px + 20.0;
        let gy = py + 66.0;
        for row in 0..3usize {
            for col in 0..9usize {
                let idx = 9 + row * 9 + col;
                let sx = gx + (col as f32) * (cell + cgap);
                let sy = gy + (row as f32) * (cell + cgap);
                push_rect_px(&mut out, sw, sh, [sx, sy, cell, cell], [38, 44, 56, 240]);
                let s = m.inventory_slots[idx];
                if s.count > 0 {
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [sx + 7.0, sy + 7.0, cell - 14.0, 9.0],
                        [s.top_color[0], s.top_color[1], s.top_color[2], 255],
                    );
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [sx + 7.0, sy + 16.0, cell - 14.0, cell - 23.0],
                        [s.side_color[0], s.side_color[1], s.side_color[2], 255],
                    );
                    let cstr = s.count.to_string();
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (
                            sx + cell - (cstr.len() as f32) * 8.0 - 2.0,
                            sy + cell - 12.0,
                        ),
                        1.3,
                        &cstr,
                        [255, 255, 255, 255],
                    );
                    push_slot_durability_bar(
                        &mut out,
                        (sw, sh),
                        [sx, sy, cell],
                        s.damage,
                        s.max_damage,
                    );
                }
            }
        }

        // Hotbar mirror row inside Inventory (slots 0..9)
        let hy = gy + 3.0 * (cell + cgap) + 14.0;
        for (col, &s) in m.inventory_slots.iter().enumerate().take(9) {
            let sx = gx + (col as f32) * (cell + cgap);
            if col == sel {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [sx - 2.0, hy - 2.0, cell + 4.0, cell + 4.0],
                    [248, 250, 255, 245],
                );
            }
            push_rect_px(&mut out, sw, sh, [sx, hy, cell, cell], [38, 44, 56, 240]);
            if s.count > 0 {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [sx + 7.0, hy + 7.0, cell - 14.0, 9.0],
                    [s.top_color[0], s.top_color[1], s.top_color[2], 255],
                );
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [sx + 7.0, hy + 16.0, cell - 14.0, cell - 23.0],
                    [s.side_color[0], s.side_color[1], s.side_color[2], 255],
                );
                push_slot_durability_bar(
                    &mut out,
                    (sw, sh),
                    [sx, hy, cell],
                    s.damage,
                    s.max_damage,
                );
            }
        }

        // Right-hand Quick-Craft Panel (`[1]..[9]` keys craft instantly!)
        let rx = gx + 9.0 * (cell + cgap) + 22.0;
        push_text_px(
            &mut out,
            (sw, sh),
            (rx, py + 44.0),
            1.7,
            "QUICK CRAFT (PRESS 1-9):",
            [250, 224, 130, 255],
        );
        for (i, &(_key, desc)) in QUICK_CRAFT_RECIPES.iter().enumerate() {
            let ry = py + 68.0 + (i as f32) * 28.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [rx - 4.0, ry - 4.0, pw - (rx - px) - 16.0, 23.0],
                [34, 40, 52, 235],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (rx + 2.0, ry + 2.0),
                1.4,
                desc,
                [235, 242, 255, 255],
            );
        }
    }

    // 6b. Interactive Mouse Container Window (`OPEN_SCREEN` / `E` Player Inventory)
    if m.container.open {
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [8, 10, 16, 178]);
        let [px, py, pw, ph] = container_panel_bounds(sw, sh, m.container.menu);
        push_rect_px(
            &mut out,
            sw,
            sh,
            [px - 3.0, py - 3.0, pw + 6.0, ph + 6.0],
            [110, 215, 158, 240],
        );
        push_rect_px(&mut out, sw, sh, [px, py, pw, ph], [24, 28, 36, 248]);
        let title_str = if m.container.title.is_empty() {
            "CONTAINER"
        } else {
            m.container.title.as_str()
        };
        push_text_px(
            &mut out,
            (sw, sh),
            (px + 24.0, py + 12.0),
            1.9,
            title_str,
            [110, 235, 165, 255],
        );

        // Enchanting Table interactive 3-offer cards (`CONTAINER_SET_DATA 0..=9`)
        if m.container.menu == ContainerMenuKind::Enchantment {
            let lapis_count = m.container.slots.get(1).map(|s| s.count).unwrap_or(0);
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 34.0, py + 118.0),
                1.2,
                "ITEM   LAPIS",
                [148, 178, 232, 235],
            );
            let offer_rects = enchant_offer_rects(sw, sh);
            for (idx, rect) in offer_rects.into_iter().enumerate() {
                let cost = m.container.enchant_costs[idx];
                let clue_id = m.container.enchant_clue_ids[idx];
                let clue_lvl = m.container.enchant_clue_lvls[idx];
                let req_lapis = (idx as u8) + 1;
                let affordable =
                    cost > 0 && m.xp_level >= i32::from(cost) && lapis_count >= req_lapis;
                let hovered = point_in_rect(m.container.cursor_px, rect);
                let bg = if cost <= 0 {
                    [30, 32, 42, 225]
                } else if affordable {
                    if hovered {
                        [76, 62, 118, 248]
                    } else {
                        [56, 44, 88, 244]
                    }
                } else {
                    [44, 34, 48, 232]
                };
                push_rect_px(&mut out, sw, sh, rect, bg);
                if cost > 0 {
                    let clue_txt = if clue_id >= 0 && clue_lvl > 0 {
                        format!(
                            "{}...",
                            format_enchantment_line(clue_id as u8, clue_lvl as u8)
                        )
                    } else {
                        format!("TIER {} ENCHANT", idx + 1)
                    };
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (rect[0] + 10.0, rect[1] + 6.0),
                        1.3,
                        &clue_txt,
                        if affordable {
                            [228, 206, 255, 255]
                        } else {
                            [150, 128, 165, 220]
                        },
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (rect[0] + 10.0, rect[1] + 21.0),
                        1.15,
                        &format!("{req_lapis} LAPIS"),
                        [116, 166, 255, 235],
                    );
                    let cost_s = format!("LVL {cost}");
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (
                            rect[0] + rect[2] - (cost_s.len() as f32) * 8.5 - 8.0,
                            rect[1] + 11.0,
                        ),
                        1.45,
                        &cost_s,
                        if affordable {
                            [126, 248, 104, 255]
                        } else {
                            [226, 94, 94, 240]
                        },
                    );
                } else {
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (rect[0] + 10.0, rect[1] + 12.0),
                        1.25,
                        "PLACE ITEM & LAPIS",
                        [110, 118, 138, 200],
                    );
                }
            }
        }

        // Anvil editable rename text box + XP cost banner
        if m.container.menu == ContainerMenuKind::Anvil {
            let rbox = anvil_rename_box_rect(sw, sh);
            let border = if m.container.anvil_rename_focused {
                [120, 235, 170, 255]
            } else {
                [82, 92, 114, 240]
            };
            push_rect_px(
                &mut out,
                sw,
                sh,
                [rbox[0] - 2.0, rbox[1] - 2.0, rbox[2] + 4.0, rbox[3] + 4.0],
                border,
            );
            push_rect_px(&mut out, sw, sh, rbox, [14, 16, 22, 248]);
            let shown = if m.container.anvil_rename_text.is_empty() {
                if m.container.anvil_rename_focused {
                    "_".to_owned()
                } else {
                    "CLICK TO RENAME ITEM...".to_owned()
                }
            } else if m.container.anvil_rename_focused {
                format!("{}_", m.container.anvil_rename_text)
            } else {
                m.container.anvil_rename_text.clone()
            };
            let clipped: String = shown.chars().take(28).collect();
            push_text_px(
                &mut out,
                (sw, sh),
                (rbox[0] + 8.0, rbox[1] + 8.0),
                1.45,
                &clipped,
                if m.container.anvil_rename_text.is_empty() && !m.container.anvil_rename_focused {
                    [130, 140, 165, 220]
                } else {
                    [246, 250, 255, 255]
                },
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 102.0, py + 98.0),
                2.0,
                "+",
                [200, 210, 230, 240],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 206.0, py + 98.0),
                2.0,
                "->",
                [200, 210, 230, 240],
            );
            if m.container.anvil_cost > 0 {
                let too_exp = m.container.anvil_cost >= 40;
                let affordable = !too_exp && m.xp_level >= i32::from(m.container.anvil_cost);
                let banner = if too_exp {
                    "TOO EXPENSIVE!".to_owned()
                } else {
                    format!("ENCHANTMENT COST: {}", m.container.anvil_cost)
                };
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (px + 112.0, py + 140.0),
                    1.45,
                    &banner,
                    if affordable {
                        [126, 248, 104, 255]
                    } else {
                        [244, 96, 96, 255]
                    },
                );
            }
        }

        // Grindstone wheel emblem + output arrow
        if m.container.menu == ContainerMenuKind::Grindstone {
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px + 158.0, py + 58.0, 44.0, 44.0],
                [112, 116, 124, 240],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px + 170.0, py + 70.0, 20.0, 20.0],
                [66, 70, 80, 245],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 208.0, py + 74.0),
                1.9,
                "->",
                [205, 214, 235, 245],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 110.0, py + 140.0),
                1.25,
                "REPAIR & DISENCHANT FOR XP",
                [168, 224, 186, 235],
            );
        }

        // Brewing Stand fuel gauge + active brew arrow + bubbles (`SET_CONTAINER_DATA`)
        if m.container.menu == ContainerMenuKind::BrewingStand {
            let brew_left = f32::from(m.container.brewing_data[0].max(0));
            let fuel = f32::from(m.container.brewing_data[1].max(0));
            let total_brew = f32::from(m.container.brewing_data[2].max(1));
            let total_fuel = f32::from(m.container.brewing_data[3].max(1));
            let fuel_ratio = (fuel / total_fuel).clamp(0.0, 1.0);
            let brew_ratio = if brew_left > 0.0 {
                (1.0 - brew_left / total_brew).clamp(0.0, 1.0)
            } else {
                0.0
            };

            // Fuel bar next to blaze slot
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px + 96.0, py + 52.0, 36.0, 10.0],
                [16, 18, 24, 240],
            );
            if fuel_ratio > 0.0 {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [px + 96.0, py + 52.0, (36.0 * fuel_ratio).max(2.0), 10.0],
                    [250, 168, 42, 255],
                );
            }
            // Brew progress bar between reagent & bottles
            push_rect_px(
                &mut out,
                sw,
                sh,
                [px + 228.0, py + 44.0, 14.0, 44.0],
                [16, 18, 24, 240],
            );
            if brew_ratio > 0.0 {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [px + 228.0, py + 44.0, 14.0, (44.0 * brew_ratio).max(2.0)],
                    [102, 242, 198, 255],
                );
            }
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 28.0, py + 84.0),
                1.2,
                &format!(
                    "FUEL {}/{}",
                    m.container.brewing_data[1].max(0),
                    m.container.brewing_data[3].max(20)
                ),
                [248, 192, 92, 235],
            );
        }

        // Furnace burn flame & cook progress bars (`SET_CONTAINER_DATA`)
        if matches!(
            m.container.menu,
            ContainerMenuKind::Furnace
                | ContainerMenuKind::Smoker
                | ContainerMenuKind::BlastFurnace
        ) {
            let burn_left = f32::from(m.container.furnace_data[0].max(0));
            let burn_max = f32::from(m.container.furnace_data[1].max(1));
            let cook_prog = f32::from(m.container.furnace_data[2].max(0));
            let cook_tot = f32::from(m.container.furnace_data[3].max(1));
            let burn_ratio = (burn_left / burn_max).clamp(0.0, 1.0);
            let cook_ratio = (cook_prog / cook_tot).clamp(0.0, 1.0);
            let fx = px + 104.0;
            let fy = py + 84.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [fx + 6.0, fy, 24.0, 18.0],
                [16, 18, 24, 240],
            );
            if burn_ratio > 0.0 {
                let bh = (18.0 * burn_ratio).max(2.0);
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [fx + 6.0, fy + (18.0 - bh), 24.0, bh],
                    [248, 148, 42, 255],
                );
            }
            push_rect_px(
                &mut out,
                sw,
                sh,
                [fx + 46.0, fy - 4.0, 52.0, 12.0],
                [16, 18, 24, 240],
            );
            if cook_ratio > 0.0 {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [fx + 46.0, fy - 4.0, (52.0 * cook_ratio).max(2.0), 12.0],
                    [118, 246, 142, 255],
                );
            }
        }

        if let ContainerMenuKind::Mount { columns } = m.container.menu {
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 66.0, py + 48.0),
                1.25,
                "SADDLE",
                [198, 208, 222, 245],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (px + 66.0, py + 92.0),
                1.25,
                if columns > 0 { "ARMOR / --" } else { "ARMOR" },
                [198, 208, 222, 245],
            );
        }

        let rects = container_slot_rects(sw, sh, m.container.menu);
        for (slot_idx, [sx, sy, sw_px, sh_px]) in rects {
            let is_hov = m.container.hovered_slot == Some(slot_idx);
            let bg = if is_hov {
                [64, 74, 94, 245]
            } else {
                [40, 46, 58, 240]
            };
            push_rect_px(&mut out, sw, sh, [sx, sy, sw_px, sh_px], bg);
            if let Some(&s) = m.container.slots.get(slot_idx)
                && s.count > 0
            {
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [sx + 6.0, sy + 6.0, sw_px - 12.0, 9.0],
                    [s.top_color[0], s.top_color[1], s.top_color[2], 255],
                );
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [sx + 6.0, sy + 15.0, sw_px - 12.0, sh_px - 21.0],
                    [s.side_color[0], s.side_color[1], s.side_color[2], 255],
                );
                if s.enchanted {
                    push_slot_enchant_glint(
                        &mut out,
                        (sw, sh),
                        [sx + 4.0, sy + 4.0, sw_px - 8.0, sh_px - 8.0],
                        m.container.glint_time + (slot_idx as f32) * 0.27,
                    );
                }
                if s.count > 1 {
                    let cstr = s.count.to_string();
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (
                            sx + sw_px - (cstr.len() as f32) * 8.0 - 2.0,
                            sy + sh_px - 12.0,
                        ),
                        1.3,
                        &cstr,
                        [255, 255, 255, 255],
                    );
                }
                push_slot_durability_bar(
                    &mut out,
                    (sw, sh),
                    [sx, sy, sw_px],
                    s.damage,
                    s.max_damage,
                );
            }
        }

        // Hover tooltip (supports custom name + enchantment lines!)
        if let Some(hov) = m.container.hovered_slot
            && let Some(s) = m.container.slots.get(hov)
            && s.count > 0
            && (!s.label.is_empty() || s.custom_name_str().is_some())
        {
            let title_line = s
                .custom_name_str()
                .map(|c| c.to_ascii_uppercase())
                .unwrap_or_else(|| {
                    if let Some(pid) = s.potion_id {
                        let (_, pname) = ground_data::potion_color_and_name(pid);
                        if s.item_id == ground_data::generated_items::id::SPLASH_POTION {
                            format!("SPLASH POTION OF {pname}")
                        } else if s.item_id == ground_data::generated_items::id::LINGERING_POTION {
                            format!("LINGERING POTION OF {pname}")
                        } else if s.item_id == ground_data::generated_items::id::TIPPED_ARROW {
                            format!("ARROW OF {pname}")
                        } else if pid == 0 {
                            "WATER BOTTLE".to_owned()
                        } else {
                            format!("POTION OF {pname}")
                        }
                    } else {
                        s.label.to_ascii_uppercase()
                    }
                });
            let mut ench_lines: Vec<String> = s
                .enchantments_slice()
                .iter()
                .map(|&(eid, lvl)| format_enchantment_line(eid, lvl))
                .collect();
            if s.enchanted && ench_lines.is_empty() {
                ench_lines.push("ENCHANTED".to_owned());
            }
            let max_chars = title_line
                .len()
                .max(ench_lines.iter().map(|l| l.len()).max().unwrap_or(0));
            let tw = ((max_chars as f32) * 9.0 + 18.0).max(76.0);
            let th = 22.0 + (ench_lines.len() as f32) * 16.0;
            let tx = (m.container.cursor_px[0] + 14.0).min(sw - tw - 8.0);
            let ty = (m.container.cursor_px[1] - th - 4.0).max(8.0);
            push_rect_px(
                &mut out,
                sw,
                sh,
                [tx - 2.0, ty - 2.0, tw + 4.0, th + 4.0],
                if s.enchanted {
                    [138, 72, 224, 245]
                } else {
                    [62, 70, 92, 240]
                },
            );
            push_rect_px(&mut out, sw, sh, [tx, ty, tw, th], [14, 16, 26, 246]);
            push_text_px(
                &mut out,
                (sw, sh),
                (tx + 8.0, ty + 4.0),
                1.5,
                &title_line,
                if s.enchanted {
                    [165, 228, 255, 255]
                } else {
                    [245, 248, 255, 255]
                },
            );
            for (li, line) in ench_lines.iter().enumerate() {
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (tx + 8.0, ty + 22.0 + (li as f32) * 16.0),
                    1.3,
                    line,
                    [194, 146, 255, 255],
                );
            }
        }

        // Recipe Book Toggle Button + Sidebar (`Phase 13`)
        if RecipeBookModel::supports_menu(m.container.menu) {
            let rb_btn = recipe_book_toggle_rect(sw, sh, m.container.menu);
            let btn_bg = if m.container.recipe_book.open {
                [56, 132, 76, 245]
            } else {
                [66, 74, 96, 235]
            };
            push_rect_px(&mut out, sw, sh, rb_btn, btn_bg);
            push_text_px(
                &mut out,
                (sw, sh),
                (rb_btn[0] + 6.0, rb_btn[1] + 5.0),
                1.35,
                "[RB]",
                [245, 250, 255, 255],
            );

            // Ghost recipe overlays inside crafting slots
            let slot_rects = container_slot_rects(sw, sh, m.container.menu);
            for &(gslot, gs) in &m.container.recipe_book.ghost_slots {
                if let Some((_, rect)) = slot_rects.iter().find(|&&(idx, _)| idx == gslot) {
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [rect[0] + 4.0, rect[1] + 4.0, 28.0, 28.0],
                        [gs.top_color[0], gs.top_color[1], gs.top_color[2], 115],
                    );
                }
            }

            if m.container.recipe_book.open {
                let [rx, ry, rw, rh] = recipe_book_panel_bounds(sw, sh, m.container.menu);
                push_rect_px(&mut out, sw, sh, [rx, ry, rw, rh], [22, 26, 36, 238]);
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [rx + 3.0, ry + 3.0, rw - 6.0, 24.0],
                    [38, 44, 60, 255],
                );
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + 12.0, ry + 8.0),
                    1.5,
                    "RECIPE BOOK",
                    [235, 242, 255, 255],
                );

                // Search input + Craftable filter toggle
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [rx + 10.0, ry + 32.0, 140.0, 24.0],
                    [12, 14, 20, 245],
                );
                let q_disp = if m.container.recipe_book.search_query.is_empty() {
                    "SEARCH..."
                } else {
                    m.container.recipe_book.search_query.as_str()
                };
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + 15.0, ry + 38.0),
                    1.25,
                    q_disp,
                    if m.container.recipe_book.search_query.is_empty() {
                        [140, 150, 175, 255]
                    } else {
                        [245, 250, 255, 255]
                    },
                );
                let filt_col = if m.container.recipe_book.craftable_only {
                    [58, 145, 76, 255]
                } else {
                    [82, 88, 108, 255]
                };
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [rx + 156.0, ry + 32.0, 50.0, 24.0],
                    filt_col,
                );
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + 162.0, ry + 38.0),
                    1.2,
                    if m.container.recipe_book.craftable_only {
                        "CAN"
                    } else {
                        "ALL"
                    },
                    [245, 250, 255, 255],
                );

                // 5 Category Tabs
                let tab_labels = ["ALL", "EQP", "BLD", "RED", "MSC"];
                for (tab, lbl) in tab_labels.iter().enumerate() {
                    let tx = rx + 10.0 + (tab as f32) * 39.5;
                    let active = m.container.recipe_book.active_tab == tab;
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [tx, ry + 62.0, 36.0, 20.0],
                        if active {
                            [72, 114, 178, 255]
                        } else {
                            [42, 48, 66, 255]
                        },
                    );
                    push_text_px(
                        &mut out,
                        (sw, sh),
                        (tx + 5.0, ry + 67.0),
                        1.15,
                        lbl,
                        [240, 246, 255, 255],
                    );
                }

                // 4x5 Recipe Tiles
                let filtered = m
                    .container
                    .recipe_book
                    .filtered_entries(m.container.menu, &m.container.slots);
                let per_page = 20usize;
                let total_pages = filtered.len().max(1).div_ceil(per_page);
                let page = m
                    .container
                    .recipe_book
                    .page
                    .min(total_pages.saturating_sub(1));
                let start = page * per_page;
                let gx = rx + 16.0;
                let gy = ry + 90.0;
                for i in 0..per_page {
                    let Some(&(entry_idx, craftable)) = filtered.get(start + i) else {
                        break;
                    };
                    let entry = &m.container.recipe_book.entries[entry_idx];
                    let col = i % 4;
                    let row = i / 4;
                    let tx = gx + (col as f32) * 46.0;
                    let ty = gy + (row as f32) * 40.0;
                    let border = if craftable {
                        [76, 178, 92, 245]
                    } else {
                        [138, 64, 68, 225]
                    };
                    push_rect_px(&mut out, sw, sh, [tx, ty, 38.0, 34.0], border);
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [tx + 2.0, ty + 2.0, 34.0, 30.0],
                        [34, 38, 52, 255],
                    );
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [tx + 6.0, ty + 5.0, 26.0, 8.0],
                        [
                            entry.top_color[0],
                            entry.top_color[1],
                            entry.top_color[2],
                            255,
                        ],
                    );
                    push_rect_px(
                        &mut out,
                        sw,
                        sh,
                        [tx + 6.0, ty + 13.0, 26.0, 16.0],
                        [
                            entry.side_color[0],
                            entry.side_color[1],
                            entry.side_color[2],
                            255,
                        ],
                    );
                }

                // Footer pagination
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [rx + 12.0, ry + rh - 30.0, 62.0, 20.0],
                    [48, 54, 72, 255],
                );
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + 22.0, ry + rh - 25.0),
                    1.2,
                    "< PREV",
                    [240, 246, 255, 255],
                );
                let pg_txt = format!("{}/{}", page + 1, total_pages.max(1));
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + 90.0, ry + rh - 25.0),
                    1.2,
                    &pg_txt,
                    [210, 220, 240, 255],
                );
                push_rect_px(
                    &mut out,
                    sw,
                    sh,
                    [rx + rw - 74.0, ry + rh - 30.0, 62.0, 20.0],
                    [48, 54, 72, 255],
                );
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (rx + rw - 64.0, ry + rh - 25.0),
                    1.2,
                    "NEXT >",
                    [240, 246, 255, 255],
                );
            }
        }

        // Floating cursor carried stack
        if m.container.carried.count > 0 {
            let cs = m.container.carried;
            let sx = m.container.cursor_px[0] - 14.0;
            let sy = m.container.cursor_px[1] - 14.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [sx, sy, 28.0, 9.0],
                [cs.top_color[0], cs.top_color[1], cs.top_color[2], 255],
            );
            push_rect_px(
                &mut out,
                sw,
                sh,
                [sx, sy + 9.0, 28.0, 19.0],
                [cs.side_color[0], cs.side_color[1], cs.side_color[2], 255],
            );
            if cs.count > 1 {
                let cstr = cs.count.to_string();
                push_text_px(
                    &mut out,
                    (sw, sh),
                    (sx + 28.0 - (cstr.len() as f32) * 8.0, sy + 18.0),
                    1.3,
                    &cstr,
                    [255, 255, 255, 255],
                );
            }
        }
    }

    // 7. Death Screen Overlay (`health <= 0.0`)
    if m.health <= 0.0 {
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [120, 12, 18, 155]);
        push_text_px(
            &mut out,
            (sw, sh),
            (cx - 108.0, cy - 36.0),
            3.6,
            "YOU DIED!",
            [255, 236, 236, 255],
        );
        push_text_px(
            &mut out,
            (sw, sh),
            (cx - 162.0, cy + 12.0),
            2.0,
            "PRESS [R] TO RESPAWN AT SPAWN",
            [255, 224, 150, 255],
        );
    } else if m.paused {
        // 8. Esc Pause & Settings Overlay Menu (clickable + keyboard shortcuts)
        push_rect_px(&mut out, sw, sh, [0.0, 0.0, sw, sh], [8, 10, 16, 168]);
        let mw = 390.0f32;
        let mh = 282.0f32;
        let mx = cx - mw * 0.5;
        let my = cy - mh * 0.5;
        push_rect_px(
            &mut out,
            sw,
            sh,
            [mx - 3.0, my - 3.0, mw + 6.0, mh + 6.0],
            [96, 196, 142, 240],
        );
        push_rect_px(&mut out, sw, sh, [mx, my, mw, mh], [22, 26, 34, 245]);

        push_text_px(
            &mut out,
            (sw, sh),
            (mx + 100.0, my + 18.0),
            2.6,
            "SOLARA PAUSED",
            [110, 235, 165, 255],
        );

        let items = [
            "[ESC] RESUME GAME",
            "[O]   OPTIONS...",
            if m.survival_physics {
                "[F]   MODE: SURVIVAL WALKING"
            } else {
                "[F]   MODE: CREATIVE FLY"
            },
            "[M]   DISCONNECT TO TITLE",
            "[Q]   QUIT GAME",
        ];
        for (idx, label) in items.iter().enumerate() {
            let iy = my + 60.0 + (idx as f32) * 38.0;
            push_rect_px(
                &mut out,
                sw,
                sh,
                [mx + 28.0, iy, mw - 56.0, 30.0],
                [38, 44, 58, 240],
            );
            push_text_px(
                &mut out,
                (sw, sh),
                (mx + 42.0, iy + 8.0),
                1.7,
                label,
                [238, 242, 252, 255],
            );
        }
    }

    out
}

/// Renders an animated violet-magenta enchanted glint shimmer band across an item slot icon.
fn push_slot_enchant_glint(
    out: &mut Vec<UiVertex>,
    screen: (f32, f32),
    rect: [f32; 4],
    phase: f32,
) {
    let (sw, sh) = screen;
    let [x, y, w, h] = rect;
    let pulse = 0.5 + 0.5 * (phase * 3.2).sin();
    let alpha = (68.0 + pulse * 58.0) as u8;
    // Soft violet sheen tint over the entire item icon
    push_rect_px(out, sw, sh, [x, y, w, h], [176, 86, 255, alpha / 2]);
    // Scrolling bright diagonal glint stripe
    let band_t = (phase * 0.75).rem_euclid(1.0);
    let band_x = x + band_t * (w - 6.0).max(2.0);
    push_rect_px(
        out,
        sw,
        sh,
        [band_x, y, 5.0f32.min(w), h],
        [226, 152, 255, alpha],
    );
}
