use super::{clone_item, picked_item};

#[test]
fn a_potted_plant_picks_its_plant_and_an_empty_pot_the_pot() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/horizon-client")
        .join(horizon_core::VANILLA_VERSION);
    if !root.join("block-behaviours.json").exists() {
        return;
    }
    let registry = horizon_world::level::data::load_registry(&root).unwrap();
    let behaviours = horizon_world::level::Behaviours::load(&registry, &root).unwrap();
    let pick = |block: &str, own: &'static str| {
        let state = registry.default_state(block).unwrap();
        picked_item(&behaviours, state, own).map(str::to_owned)
    };
    assert_eq!(
        pick("minecraft:potted_dandelion", "minecraft:air").as_deref(),
        Some("minecraft:dandelion")
    );
    assert_eq!(
        pick("minecraft:potted_oak_sapling", "minecraft:air").as_deref(),
        Some("minecraft:oak_sapling")
    );
    assert_eq!(
        pick("minecraft:flower_pot", "minecraft:flower_pot").as_deref(),
        Some("minecraft:flower_pot")
    );
    assert_eq!(
        pick("minecraft:stone", "minecraft:stone").as_deref(),
        Some("minecraft:stone")
    );
    assert_eq!(pick("minecraft:fire", "minecraft:air"), None);
}

/// `StemBlock.getCloneItemStack` and `AttachedStemBlock.getCloneItemStack`:
/// pumpkin and melon stems, attached or not, pick the seed they grew from;
/// a block without an override still picks its own item.
#[test]
fn stems_pick_their_seeds_and_blocks_their_item() {
    for (stem, seed) in [
        ("minecraft:pumpkin_stem", "minecraft:pumpkin_seeds"),
        ("minecraft:attached_pumpkin_stem", "minecraft:pumpkin_seeds"),
        ("minecraft:melon_stem", "minecraft:melon_seeds"),
        ("minecraft:attached_melon_stem", "minecraft:melon_seeds"),
    ] {
        assert_eq!(clone_item(stem, "minecraft:air"), seed, "{stem}");
    }
    assert_eq!(
        clone_item("minecraft:stone", "minecraft:stone"),
        "minecraft:stone"
    );
}
/// The blocks whose `getCloneItemStack` override returns something other
/// than their own item: a crop's seed item, a sapling's bamboo, a cave
/// vine's glow berries, a stem block's head. Each of them has no item of
/// its own, so pick block gave nothing before; a block with an item is
/// still untouched.
#[test]
fn blocks_without_an_item_pick_as_their_harvest() {
    for (block, item) in [
        ("minecraft:wheat", "minecraft:wheat_seeds"),
        ("minecraft:carrots", "minecraft:carrot"),
        ("minecraft:potatoes", "minecraft:potato"),
        ("minecraft:beetroots", "minecraft:beetroot_seeds"),
        ("minecraft:torchflower_crop", "minecraft:torchflower_seeds"),
        ("minecraft:bamboo_sapling", "minecraft:bamboo"),
        ("minecraft:sweet_berry_bush", "minecraft:sweet_berries"),
        ("minecraft:cave_vines", "minecraft:glow_berries"),
        ("minecraft:cave_vines_plant", "minecraft:glow_berries"),
        ("minecraft:big_dripleaf_stem", "minecraft:big_dripleaf"),
        ("minecraft:kelp_plant", "minecraft:kelp"),
        ("minecraft:tall_seagrass", "minecraft:seagrass"),
        ("minecraft:twisting_vines_plant", "minecraft:twisting_vines"),
        ("minecraft:weeping_vines_plant", "minecraft:weeping_vines"),
        ("minecraft:candle_cake", "minecraft:cake"),
        ("minecraft:white_candle_cake", "minecraft:cake"),
        ("minecraft:light_blue_candle_cake", "minecraft:cake"),
    ] {
        assert_eq!(clone_item(block, "minecraft:air"), item, "{block}");
    }
    assert_eq!(
        clone_item("minecraft:sweet_berries", "minecraft:sweet_berries"),
        "minecraft:sweet_berries"
    );
    assert_eq!(
        clone_item("minecraft:cake", "minecraft:cake"),
        "minecraft:cake"
    );
}

/// A mod block entity's data rides its item through the game: Ctrl+Pick
/// Block (`addBlockDataToItem`) puts it on the stack, placing the stack
/// (`BlockItem.updateCustomBlockEntityTag`) loads it into the new block
/// entity, and `/give` takes the declared type and refuses an unknown one.
#[test]
#[ignore = "daily"]
fn a_mod_block_entity_rides_its_item_through_the_game() {
    use super::super::native_entity_refs::tests::{run_fresh_cases, with_game_at};
    use super::components;
    use horizon_client::{chunk::Chunk, containers::BlockEntity};
    use mod_api::{self, *};
    use std::sync::Arc;

    const CHILD: &str = "HORIZON_MOD_BLOCK_ENTITY_ITEM_CHILD";
    if run_fresh_cases(
        "game::block_items::tests::a_mod_block_entity_rides_its_item_through_the_game",
        CHILD,
        &["game"],
    ) {
        return;
    }
    const CRATE: &str = "item_test:crate";
    struct Crate;
    #[mod_api::horizon_part]
    impl BlockPart for Crate {}
    #[mod_api::horizon_part]
    impl BlockEntityPart for Crate {
        fn block_entity(&self, _: LevelSide<'_>, _: &mut BlockEntityEvent<'_>) -> Option<Compound> {
            Some(Compound::from([("Amount".into(), Tag::Int(0))]))
        }
    }
    struct TestMod;
    #[mod_api::__subscriptions]
    impl Hooks for TestMod {
        fn register(&self, registrar: &mut dyn Registrar, _: &mod_api::RegistrationContext) {
            let kind = registrar
                .block_entity_type("crate")
                .blocks(&[CRATE])
                .build();
            registrar
                .block_entity_part(&kind, Crate)
                .expect("native type");
        }
        fn blocks(&self, _context: &mod_api::RegistrationContext, event: &mut BlocksEvent<'_>) {
            event
                .blocks
                .push(mod_api::Block::new(CRATE, "minecraft:white_banner"));
        }
    }
    let mods: Mods = Arc::from([ModEntry::new("item_test", Box::new(TestMod))]);
    mod_platform::__private::install(mods.clone());
    crate::game::api_values::install_parts(&mods).unwrap();
    let base = std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let root = super::super::mods::content_root(&base, &Default::default())
        .unwrap()
        .prepared()
        .to_path_buf();
    with_game_at(root, |game| {
        game.options.dedicated = Some(Vec::new());
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let level = game.level(game.dim.id()).unwrap();
        let state = game.pack.assets.registry.default_state(CRATE).unwrap();
        for x in [1, 2] {
            assert_eq!(
                game.level_set_block(level, [x, 64, 0], state, BlockUpdateFlags::NONE),
                Ok(true)
            );
        }
        let Some(BlockEntity::Mod(first)) = game.world.block_entities.get_mut(&(1, 64, 0)) else {
            panic!("no mod block entity");
        };
        first.nbt.insert("Amount".into(), Tag::Int(2000));
        // A component it was placed with (`BlockEntity.components`).
        let name = Compound::from([("minecraft:custom_name".into(), Tag::String("Box".into()))]);
        first
            .nbt
            .insert("components".into(), Tag::Compound(name.clone()));

        let picked = game.picked_stack([1, 64, 0], true).expect("picked");
        assert_eq!(&*picked.item, CRATE);
        let patch = components(&picked);
        let data = patch
            .get(&"minecraft:block_entity_data".into())
            .expect("data");
        assert_eq!(data.get("id"), Some(&Tag::String(CRATE.into())));
        assert_eq!(data.get("Amount"), Some(&Tag::Int(2000)));
        assert_eq!(data.get("x"), None);
        assert_eq!(data.get("components"), None);
        assert_eq!(
            patch.get(&"minecraft:custom_name".into()),
            Some(&Tag::String("Box".into()))
        );
        // Without Ctrl the item carries nothing.
        let plain = game.picked_stack([1, 64, 0], false).expect("picked");
        assert!(!components(&plain).contains_key(&"minecraft:block_entity_data".into()));

        game.apply_placed_item([2, 64, 0], &picked, false);
        let Some(BlockEntity::Mod(second)) = game.world.block_entities.get(&(2, 64, 0)) else {
            panic!("placing replaced the mod block entity");
        };
        assert_eq!(second.nbt.get(&"Amount".into()), Some(&Tag::Int(2000)));
        assert_eq!(
            second.nbt.get(&"components".into()),
            Some(&Tag::Compound(name))
        );

        // The game's own command tree and registries, as a world opens
        // them; this headless game has no player for the give to reach, so
        // the parse, where the data's type is checked, is what runs.
        game.build_registries();
        game.ui.registries.permission = 4;
        let commands = game.ui.dispatcher.0.clone();
        let give = |kind: &str| {
            let command = format!("give @s {CRATE}[block_entity_data={{id:\"{kind}\",Amount:7}}]");
            commands
                .parse(&command, &game.ui.registries)
                .executable()
                .map(|_| ())
                .map_err(|e| e.message.plain())
        };
        assert_eq!(give(CRATE), Ok(()));
        assert!(
            give("item_test:nope")
                .unwrap_err()
                .contains("item_test:nope")
        );
    });
}

/// A content block's `pick_item` is what pick-block takes (`getCloneItemStack`),
/// whatever the block's own item is: a crop with no item of its own picks its seed,
/// a block with an item picks another, and one that declares nothing keeps
/// picking its own item, or nothing when it has none.
#[test]
#[ignore = "daily"]
fn a_content_blocks_pick_item_is_what_pick_block_takes() {
    use super::super::native_entity_refs::tests::{run_fresh_cases, with_game_at};
    use horizon_client::chunk::Chunk;
    use mod_api::{self, *};
    use std::sync::Arc;

    const CHILD: &str = "HORIZON_MOD_PICK_ITEM_CHILD";
    if run_fresh_cases(
        "game::block_items::tests::a_content_blocks_pick_item_is_what_pick_block_takes",
        CHILD,
        &["game"],
    ) {
        return;
    }
    struct TestMod;
    #[mod_api::__subscriptions]
    impl Hooks for TestMod {
        fn blocks(&self, _context: &mod_api::RegistrationContext, event: &mut BlocksEvent<'_>) {
            for (id, item, pick_item) in [
                ("pick_test:crop", false, Some("minecraft:wheat_seeds")),
                ("pick_test:gold", true, Some("minecraft:diamond")),
                ("pick_test:plain", true, None),
                ("pick_test:ghost", false, None),
            ] {
                let mut block = mod_api::Block::new(id, "minecraft:stone");
                block.item = item;
                block.pick_item = pick_item.map(Into::into);
                event.blocks.push(block);
            }
        }
    }
    let mods: Mods = Arc::from([ModEntry::new("pick_test", Box::new(TestMod))]);
    mod_platform::__private::install(mods.clone());
    crate::game::api_values::install_parts(&mods).unwrap();
    let base = std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let root = super::super::mods::content_root(&base, &Default::default())
        .unwrap()
        .prepared()
        .to_path_buf();
    with_game_at(root, |game| {
        game.options.dedicated = Some(Vec::new());
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let level = game.level(game.dim.id()).unwrap();
        let blocks = [
            "pick_test:crop",
            "pick_test:gold",
            "pick_test:plain",
            "pick_test:ghost",
        ];
        for (x, block) in (1..).zip(blocks) {
            let state = game.pack.assets.registry.default_state(block).unwrap();
            assert!(
                game.level_set_block(level, [x, 64, 0], state, BlockUpdateFlags::NONE)
                    .unwrap(),
                "{block} at {x}"
            );
        }
        let picked = |x: i32| {
            game.picked_stack([x, 64, 0], false)
                .map(|stack| stack.item.to_string())
        };
        assert_eq!(picked(1).as_deref(), Some("minecraft:wheat_seeds"));
        assert_eq!(picked(2).as_deref(), Some("minecraft:diamond"));
        assert_eq!(picked(3).as_deref(), Some("pick_test:plain"));
        assert_eq!(picked(4), None);
    });
}

#[test]
#[ignore = "daily"]
fn the_clone_item_stack_read_gives_the_pick_answer() {
    use super::super::native_entity_refs::tests::run_fresh_cases;
    use super::super::native_guest_turn_tests::with_guests;
    use horizon_client::chunk::Chunk;
    use mod_api::{self, *};
    use std::sync::{Arc, Mutex};

    const CHILD: &str = "HORIZON_MOD_CLONE_ITEM_STACK_READ_CHILD";
    if run_fresh_cases(
        "game::block_items::tests::the_clone_item_stack_read_gives_the_pick_answer",
        CHILD,
        &["game"],
    ) {
        return;
    }

    struct Picker(Arc<Mutex<Vec<bool>>>);
    #[mod_api::horizon_part]
    impl BlockPart for Picker {
        fn clone_item_stack(
            &self,
            _: &dyn Host,
            event: &mut CloneItemStackEvent<'_>,
        ) -> Option<mod_api::ItemStack> {
            self.0.lock().unwrap().push(event.include_data);
            event.include_data.then(|| {
                mod_api::ItemStack::new(
                    mod_api::__private::item_key("minecraft:diamond").unwrap(),
                    1,
                )
                .unwrap()
            })
        }
    }
    struct TestMod(Arc<Mutex<Vec<bool>>>);
    #[mod_api::__subscriptions]
    impl Hooks for TestMod {
        fn register(&self, r: &mut dyn Registrar, _: &mod_api::RegistrationContext) {
            let stone = r.block_key("minecraft:stone");
            r.block_part(stone, Picker(self.0.clone()));
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mods: Mods = Arc::from([ModEntry::new("clone_read", Box::new(TestMod(seen.clone())))]);
    mod_platform::__private::install(mods.clone());
    crate::game::api_values::install_parts(&mods).unwrap();

    with_guests(|game| {
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let level = game.level(game.dim.id()).unwrap();
        let player = game.player(12).unwrap();
        let guest = game.player(13).unwrap();
        let item = |id| mod_api::__private::item_key(id).unwrap();

        let state = |name| game.pack.assets.registry.default_state(name).unwrap();
        game.world.set(1, 64, 0, state("minecraft:wheat")).unwrap();
        game.world.set(2, 64, 0, state("minecraft:stone")).unwrap();
        game.world.set(3, 64, 0, state("minecraft:chest")).unwrap();
        let mut chest_items = vec![None; 27];
        chest_items[0] = Some(horizon_client::items::ItemStack::new("minecraft:apple", 3));
        game.world
            .block_entities
            .insert((3, 64, 0), crate::game::BlockEntity::Chest(chest_items));
        game.world
            .block_names
            .insert((3, 64, 0), Tag::String("Stash".into()));

        // A crop gives its seed.
        let wheat = player
            .clone_item_stack(game, level, [1, 64, 0], false)
            .expect("wheat clone stack");
        assert_eq!(wheat.item(), item("minecraft:wheat_seeds"));

        // A block part's answer replaces the block's item.
        let replaced = guest
            .clone_item_stack(game, level, [2, 64, 0], true)
            .expect("replaced stack");
        assert_eq!(replaced.item(), item("minecraft:diamond"));
        let fallback = guest
            .clone_item_stack(game, level, [2, 64, 0], false)
            .expect("fallback stack");
        assert_eq!(fallback.item(), item("minecraft:stone"));
        assert_eq!(*seen.lock().unwrap(), vec![true, false]);

        // A chest holding items and a name gives a plain chest, with no block-entity data.
        let chest = player
            .clone_item_stack(game, level, [3, 64, 0], true)
            .expect("chest clone stack");
        assert_eq!(chest.item(), item("minecraft:chest"));
        assert!(chest.components().is_none());
        // Ctrl + Pick Block still copies the chest's block-entity data via add_block_data.
        let picked_chest = game.picked_stack([3, 64, 0], true).expect("picked chest");
        assert_eq!(&*picked_chest.item, "minecraft:chest");
        assert!(picked_chest.data().is_some_and(|d| d.custom_name.is_some()));

        // Air and an unloaded position return None.
        assert!(
            player
                .clone_item_stack(game, level, [4, 64, 0], false)
                .is_none()
        );
        assert!(
            player
                .clone_item_stack(game, level, [100, 64, 0], false)
                .is_none()
        );

        // A dead player returns None.
        game.lan.as_mut().unwrap().hub.guests.update_all(|g| {
            if g.uuid == 13 {
                g.dead = true;
            }
        });
        assert!(
            guest
                .clone_item_stack(game, level, [1, 64, 0], false)
                .is_none()
        );
    });
}
