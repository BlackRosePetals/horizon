//! A shulker box broken in survival into an item whose id is not the block's,
//! and placed again. A content mod's own shulker block has no collision shape
//! yet, so the item here is a mod's second item for the vanilla box.
use crate::game::{Game, Hit, native_entity_refs::tests::with_game_at};
use horizon_client::{
    command::args::GameMode, containers::BlockEntity, items::ItemStack, motion::PlayerMotion,
};
use horizon_core::geometry::Vec3;
use std::{path::Path, sync::Arc};

const FLOOR: [i32; 3] = [8, 63, 8];
const POS: [i32; 3] = [8, 64, 8];

fn resources(scratch: &Path) -> std::path::PathBuf {
    let base = std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let module = scratch.join("boxes");
    let write = |name: &str, text: &str| {
        let path = module.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "horizon-mod.toml",
        "id = 'test'\nname = 'Boxes'\nversion = '1.0'\napi = '0.2'\ncapabilities = ['registries']\n",
    );
    // Another item for the vanilla box.
    write(
        "data/test/horizon/item/pocket.json",
        r#"{"template": "minecraft:shulker_box", "block": "minecraft:shulker_box"}"#,
    );
    let package = horizon_mod_package::Package::read(&module).unwrap();
    let mods = [horizon_client::mod_content::ContentMod {
        id: "test".into(),
        content: horizon_mod_package::Content::read(&module, &package.manifest).unwrap(),
        jars: vec![],
    }];
    horizon_client::mod_content::resource_root(
        &base,
        Path::new(""),
        &mods,
        &scratch.join("cache"),
        &horizon_mod_package::enabled::EnabledMods::new([("test".into(), mod_api::Side::Both)]),
    )
    .unwrap()
}

/// `useItemOn` the floor's top face with `stack` in the main hand.
fn place(game: &mut Game<'_>, stack: ItemStack) {
    let hit = Hit {
        pos: FLOOR,
        inside: false,
        face: [0, 1, 0],
        point: [8.5, 64.0, 8.5],
    };
    game.forced_hit = Some(hit);
    *game.held_mut() = Some(stack);
    assert!(game.use_hand(Some(&hit)).unwrap());
    game.forced_hit = None;
    assert!(
        game.held().is_none_or(|s| s.count == 0),
        "the box was placed out of the hand: {:?}, at {}",
        game.held().map(|s| (s.item.to_string(), s.count)),
        game.res.facts().get(game.world.block(POS[0], POS[1], POS[2])).name
    );
}

fn kept(game: &Game<'_>) -> Vec<(String, u32)> {
    match game.world.block_entities.get(&(POS[0], POS[1], POS[2])) {
        Some(BlockEntity::Chest(slots)) => slots
            .iter()
            .flatten()
            .map(|s| (s.item.to_string(), s.count))
            .collect(),
        _ => panic!("no box stands there"),
    }
}

#[test]
#[ignore = "daily"]
fn a_box_whose_item_and_block_ids_differ_keeps_its_contents() {
    let scratch = tempfile::tempdir().unwrap();
    with_game_at(resources(scratch.path()), |game| {
        let table = |block: &str, item: &str| {
            let text = format!(
                r#"{{"pools":[{{"rolls":1,"entries":[{{"type":"minecraft:item","name":"{item}"}}]}}]}}"#
            );
            (format!("loot_table/{block}"), vec![text.into_bytes()])
        };
        let files = [table("minecraft:blocks/shulker_box", "test:pocket")];
        let loot = horizon_world::loot::LootData::load(
            &game.options.resources,
            &horizon_world::loot::PackOverlay {
                files: &files,
                ..horizon_world::loot::PackOverlay::NONE
            },
            game.res.item_defaults(),
        )
        .unwrap();
        let mut items = game.items().clone();
        items.set_loot_tables(loot.tables().clone());
        game.server_items = Some(Arc::new(items));
        game.build_registries();
        game.set_allow_commands(true);
        game.world
            .chunks
            .insert((0, 0), Arc::new(horizon_client::chunk::Chunk::empty(0, 0)));
        assert!(game.run_command("setblock 8 63 8 minecraft:stone"));
        // A survival player a few blocks off.
        game.options.dedicated = Some(Vec::new());
        let _ = game
            .block_ticks
            .add_empty_chunk(horizon_core::position::ChunkPos::new(0, 0));
        game.player = Some(PlayerMotion::new(game.motion, Vec3::new(6.5, 64.0, 6.5)).unwrap());
        game.set_mode(GameMode::Survival);

        const FILL: &str = "item replace block 8 64 8 container.3 with minecraft:diamond 5";
        let carried = |stack: &ItemStack| -> u32 {
            let held = stack.data().map(|d| d.container.iter());
            held.into_iter().flatten().map(|(_, s)| s.count).sum()
        };
        let break_box = |game: &mut Game<'_>| -> Vec<ItemStack> {
            game.dropped.clear();
            game.break_block(POS).unwrap();
            game.dropped.iter().map(|d| d.stack.clone()).collect()
        };

        // Break a filled box into another item, and place that again.
        place(game, ItemStack::new("test:pocket", 1));
        assert!(game.run_command(FILL));
        let dropped = break_box(game);
        assert_eq!(dropped.len(), 1, "one box, nothing spilled");
        assert_eq!(
            (&*dropped[0].item, carried(&dropped[0])),
            ("test:pocket", 5)
        );
        place(game, dropped[0].clone());
        assert_eq!(kept(game), [("minecraft:diamond".to_owned(), 5)]);
    });
}
