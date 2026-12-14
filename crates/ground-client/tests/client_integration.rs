use ground_audio::{
    SAMPLE_RATE_HZ, SfxEvent, SoundTriggerQueue, encode_wav_16bit_mono, synthesize_clean_room_pcm,
};
use ground_data::{
    ClientToolCategory, ClientToolTier, entity_hitbox, generated_entities, generated_items,
    item_max_durability, item_tool_spec,
};
use ground_effects::ClientEffects;
use ground_particles::ParticleWorld;
use ground_progression::ProgressionState;
use ground_ui::{HudModel, UiSlotDisplay, build_full_ui_vertices, durability_bar_color_and_ratio};
use ground_world::ChunkSection;
use ground_world::mesh::mesh_section;
use ground_world::mining::{MiningTier, MiningTool, crack_stage, mining_progress_per_tick};

#[test]
fn cross_crate_client_data_ui_audio_particles_and_greedy_mesher_integration() {
    assert!(generated_items::by_key("netherite_pickaxe").is_some());
    assert_eq!(entity_hitbox(generated_entities::id::ZOMBIE), (0.6, 1.95));
    assert_eq!(entity_hitbox(generated_entities::id::SPIDER), (1.4, 0.9));
    assert_eq!(
        item_max_durability(generated_items::id::IRON_PICKAXE),
        Some(250)
    );
    assert_eq!(
        item_tool_spec(generated_items::id::DIAMOND_PICKAXE),
        (ClientToolCategory::Pickaxe, ClientToolTier::Diamond, 8.0)
    );
    assert_eq!(crack_stage(0.73), Some(7));
    assert!(
        mining_progress_per_tick(
            ground_world::generated_blocks::default_state::STONE,
            MiningTool::Pickaxe,
            MiningTier::Iron,
            6.0,
            true,
            false,
        )
        .unwrap()
            > 0.10
    );
    assert!(durability_bar_color_and_ratio(40, 250).is_some());

    let mut pw = ParticleWorld::new();
    pw.spawn_block_break([0, -60, 0], [120, 120, 120, 255]);
    assert_eq!(pw.particles().len(), 18);

    let mut prog = ProgressionState::default();
    prog.set_armor_slot(2, generated_items::id::DIAMOND_CHESTPLATE);
    assert_eq!(prog.total_armor_points(), 8);

    let mut fx = ClientEffects::new();
    fx.apply_or_refresh(ground_data::generated_effects::id::SPEED, 0, 200);
    assert!((fx.speed_multiplier() - 1.20).abs() < 1e-5);

    let mut sec = ChunkSection::new_air();
    for z in 0..16 {
        for x in 0..16 {
            sec.set(
                x,
                0,
                z,
                ground_world::generated_blocks::default_state::GRASS_BLOCK,
            );
        }
    }
    assert_eq!(mesh_section(&sec).quad_count(), 6);

    let pcm = synthesize_clean_room_pcm(SfxEvent::ItemPickup, 0.9);
    let wav = encode_wav_16bit_mono(&pcm, SAMPLE_RATE_HZ);
    assert_eq!(&wav[..4], b"RIFF");

    let mut sfx = SoundTriggerQueue::new("./assets");
    assert!(sfx.trigger_spatial(SfxEvent::Footstep, [0.0; 3], [1.0, 0.0, 0.0]) > 900);

    let mut hud = HudModel {
        width: 1920,
        height: 1080,
        selected_slot: 0,
        health: 20.0,
        food: 20,
        sneaking: true,
        inventory_open: true,
        chat_open: true,
        chat_input: "/craft wooden_pickaxe".into(),
        fps: 320,
        frame_ms: 3.1,
        camera_pos: [0.0, -58.0, 0.0],
        chunk_count: 81,
        entity_count: 4,
        chat_lines: vec!["Solara-Ground playable integration test".into()],
        ..Default::default()
    };
    hud.inventory_slots[0] = UiSlotDisplay {
        item_id: generated_items::id::IRON_PICKAXE,
        count: 1,
        damage: 12,
        max_damage: 250,
        label: "iron_pickaxe",
        top_color: [228, 232, 238, 255],
        side_color: [178, 184, 192, 255],
        ..Default::default()
    };
    let ui = build_full_ui_vertices(&hud);
    assert!(ui.len() > 1000);

    // Phase 14: Stitched 2D block atlas, non-cube models, and per-vertex smooth AO meshing
    let atlas = ground_world::assets::BlockTextureAtlas::default();
    assert_eq!(atlas.width, 256);
    let lantern_hanging = ground_world::generated_blocks::with_state_property(
        ground_world::generated_blocks::default_state_by_name("lantern").unwrap(),
        "hanging",
        "true",
    )
    .unwrap();
    sec.set(8, 2, 8, lantern_hanging);
    assert!(mesh_section(&sec).quad_count() >= 18);

    // Phase 15: Sloped water translucent meshing, underwater bubbles & on-fire HUD overlay
    let water_flow = ground_world::generated_blocks::with_state_property(
        ground_world::generated_blocks::default_state::WATER,
        "level",
        "2",
    )
    .unwrap();
    sec.set(4, 2, 4, water_flow);
    let fluid_mesh = mesh_section(&sec);
    assert!(!fluid_mesh.translucent_indices.is_empty());

    let ui_base = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        ..Default::default()
    });
    let ui_fluid = build_full_ui_vertices(&HudModel {
        width: 1280,
        height: 720,
        head_in_water: true,
        air_supply: 150,
        on_fire: true,
        ..Default::default()
    });
    assert!(
        ui_fluid.len() > ui_base.len(),
        "fluid overlay + oxygen bubbles + fire flames should add HUD vertices"
    );

    // Phase 16: sounds.json catalog, category volumes, and 64x64 classic/slim skins + cape geometry
    sfx.load_catalog_from_sounds_json(
        r#"{"block.oak_door.open":{"sounds":[{"name":"random/door_open","volume":1.0}]}}"#,
    )
    .expect("sounds.json catalog");
    assert_eq!(sfx.catalog_event_count(), 1);
    let classic = ground_render::player_skin::build_textured_player_mesh(
        glam::Vec3::ZERO,
        0.0,
        false,
        ground_world::skins::SkinModel::Classic,
    );
    let cape = ground_render::player_skin::build_player_cape_mesh(glam::Vec3::ZERO, 0.0, false);
    assert_eq!(classic.verts.len(), 288);
    assert_eq!(cape.indices.len(), 36);

    // Phase 17: options.txt, servers.dat, full F3 debug overlay, and Title/Singleplayer/Multiplayer/Options UI
    let mut opts = ground_ui::ClientOptions {
        render_distance: 12,
        fov_deg: 85.0,
        vsync: true,
        max_fps: 144,
        ..Default::default()
    };
    opts.keybinds
        .set(ground_ui::KeyAction::DebugScreen, "key.keyboard.f4".into());
    let reparsed = ground_ui::ClientOptions::parse_options_txt(&opts.to_options_txt());
    assert_eq!(reparsed.render_distance, 12);
    assert!((reparsed.fov_deg - 85.0).abs() < 0.01);
    assert!(reparsed.vsync);
    assert_eq!(reparsed.keybinds.debug_screen, "key.keyboard.f4");

    let servers = vec![ground_ui::ServerListEntry::new(
        "Solara-Sky Test",
        "127.0.0.1:25565",
    )];
    let parsed_srvs = ground_ui::parse_server_list(&ground_ui::serialize_server_list(&servers));
    assert_eq!(parsed_srvs.len(), 1);
    assert_eq!(parsed_srvs[0].address, "127.0.0.1:25565");

    let mut f3_hud = HudModel {
        width: 1280,
        height: 720,
        f3_open: true,
        ..Default::default()
    };
    f3_hud.f3.targeted_block = Some([10, -58, 12]);
    f3_hud.f3.targeted_block_name = "minecraft:oak_stairs".into();
    f3_hud.f3.targeted_block_props = vec!["facing=north".into(), "half=bottom".into()];
    let f3_verts = build_full_ui_vertices(&f3_hud);
    assert!(
        f3_verts.len() > ui_base.len(),
        "full F3 debug screen should emit two-column telemetry vertices"
    );

    let menu = ground_ui::MenuState {
        screen: ground_ui::AppScreen::Title,
        singleplayer_server_found: true,
        ..Default::default()
    };
    let menu_verts = ground_ui::build_menu_ui_vertices(1280.0, 720.0, &menu);
    assert!(menu_verts.len() > 600);
    assert_eq!(
        ground_ui::hit_test_menu(1280.0, 720.0, &menu, [640.0, 335.0]),
        Some(ground_ui::MenuHitAction::OpenSingleplayer)
    );
    assert_eq!(
        ground_ui::hit_test_pause_menu(1280.0, 720.0, [640.0, 330.0]),
        Some(ground_ui::MenuHitAction::PauseOptions)
    );
}
