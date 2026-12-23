//! `BlockItem.updateBlockStateFromTag` writes the state its item's
//! `block_state` component asks for with `level.setBlock(pos, modifiedState, 2)`:
//! the clients are told of the change, the neighbours are not, so a state that
//! starts providing a signal powers nothing until something else updates it.
use crate::game::{Game, Hit, game_tests::tests::server_game};
use horizon_client::{command::args::GameMode, items::ItemStack};
use horizon_core::nbt::{Compound, JavaString, Tag};

/// A stack of `item` whose `minecraft:block_state` component holds `props`.
fn with_block_state(item: &str, props: &[(&str, &str)]) -> ItemStack {
    let mut stack = ItemStack::new(item, 1);
    let mut map = Compound::new();
    for (key, value) in props {
        map.insert(
            JavaString::from(*key),
            Tag::String(JavaString::from(*value)),
        );
    }
    stack
        .data_mut()
        .set_other("minecraft:block_state", Some(Tag::Compound(map)));
    stack
}

/// One property of the block at `pos`.
fn property(game: &Game<'_>, pos: [i32; 3], key: &str) -> Option<String> {
    let state = game.world.block(pos[0], pos[1], pos[2]);
    game.pack
        .assets
        .registry
        .state(state)
        .and_then(|s| s.properties.get(key).cloned())
}

/// The component's write runs with flag 2, so the powered lever it leaves does
/// not light the lamp beside it; the ordinary placement that follows (flag 11)
/// does, which is what tells the two writes apart.
#[test]
#[ignore = "daily"]
fn a_block_state_component_does_not_update_neighbours() {
    const LAMP: [i32; 3] = [2, 4, 0];
    const BESIDE: [i32; 3] = [2, 4, 1];
    let mut resources = None;
    let mut game = server_game(&mut resources);
    game.options.dedicated = None;
    game.set_mode(GameMode::Creative);
    let lamp = game
        .pack
        .assets
        .registry
        .default_state("minecraft:redstone_lamp")
        .unwrap();
    game.world.set(LAMP[0], LAMP[1], LAMP[2], lamp).unwrap();
    // The lever goes onto the lamp's west face: a powered lever powers every
    // neighbour, so only the write's flags decide whether the lamp lights.
    let hit = Hit {
        pos: LAMP,
        face: [-1, 0, 0],
        point: [f64::from(LAMP[0]), f64::from(LAMP[1]) + 0.5, 0.5],
        inside: false,
    };
    *game.held_mut() = Some(with_block_state("minecraft:lever", &[("powered", "true")]));
    assert!(game.use_hand(Some(&hit)).unwrap());
    let lever = [LAMP[0] - 1, LAMP[1], LAMP[2]];
    assert_eq!(
        property(&game, lever, "powered").as_deref(),
        Some("true"),
        "the component's powered lever is what was placed"
    );
    assert_eq!(
        property(&game, LAMP, "lit").as_deref(),
        Some("false"),
        "updateBlockStateFromTag notifies no neighbour, so the lamp stays dark"
    );
    // An ordinary placement (BlockItem.place's flag 11) does notify: the lamp
    // lights from the redstone block put beside it.
    let beside = Hit {
        pos: LAMP,
        face: [0, 0, 1],
        point: [
            f64::from(LAMP[0]) + 0.5,
            f64::from(LAMP[1]) + 0.5,
            f64::from(LAMP[2]) + 1.0,
        ],
        inside: false,
    };
    *game.held_mut() = Some(ItemStack::new("minecraft:redstone_block", 1));
    assert!(game.use_hand(Some(&beside)).unwrap());
    let placed = game.world.block(BESIDE[0], BESIDE[1], BESIDE[2]);
    assert_eq!(
        &*game.res.facts().get(placed).name,
        "minecraft:redstone_block",
        "a redstone block was placed beside the lamp"
    );
    assert_eq!(
        property(&game, LAMP, "lit").as_deref(),
        Some("true"),
        "an ordinary placement still notifies its neighbours"
    );
}

/// The remote prediction preview is vanilla's own client-side `BlockItem.place`,
/// so it carries the item's `block_state` properties (`updateBlockStateFromTag`)
/// exactly as the host placement sets them; a plain stack previews the placement
/// state untouched, and the preview stays dry.
#[test]
#[ignore = "daily"]
fn a_remote_placement_preview_carries_the_items_block_state() {
    let mut resources = None;
    let mut game = server_game(&mut resources);
    game.options.dedicated = None;
    game.set_mode(GameMode::Creative);
    let stone = game
        .pack
        .assets
        .registry
        .default_state("minecraft:stone")
        .unwrap();
    // Stone tops to place the hives and the door on, all inside the resident
    // column. Columns a preview left dry are reused below.
    for x in [0, 4, 8, 12] {
        game.world.set(x, 64, 0, stone).unwrap();
    }
    let hit = |x: i32| Hit {
        pos: [x, 64, 0],
        face: [0, 1, 0],
        point: [f64::from(x) + 0.5, 65.0, 0.5],
        inside: false,
    };
    let hive = with_block_state("minecraft:beehive", &[("honey_level", "3")]);
    // The host placement of the same stack.
    *game.held_mut() = Some(hive.clone());
    assert!(game.use_hand(Some(&hit(0))).unwrap());
    let host = game.world.block(0, 65, 0);
    assert_eq!(
        property(&game, [0, 65, 0], "honey_level").as_deref(),
        Some("3")
    );
    // The remote preview of the same stack: the same state, nothing placed.
    let preview = game
        .remote_can_place(&hit(4), &hive)
        .expect("the hive previews");
    assert_eq!([preview.0.x, preview.0.y, preview.0.z], [4, 65, 0]);
    let state = preview
        .1
        .iter()
        .find(|(p, _)| [p.x, p.y, p.z] == [4, 65, 0])
        .map(|(_, s)| *s)
        .expect("the preview places the hive");
    assert_eq!(
        state, host,
        "the preview carries the host placement's state"
    );
    assert_eq!(
        game.world.block(4, 65, 0),
        game.res.facts().air,
        "the preview is dry"
    );
    // A plain hive previews the default placement state: honey_level 0.
    let plain = ItemStack::new("minecraft:beehive", 1);
    let preview = game
        .remote_can_place(&hit(8), &plain)
        .expect("the hive previews");
    let state = preview
        .1
        .iter()
        .find(|(p, _)| [p.x, p.y, p.z] == [8, 65, 0])
        .map(|(_, s)| *s)
        .expect("the preview places the hive");
    assert_ne!(state, host);
    assert_eq!(
        game.pack
            .assets
            .registry
            .state(state)
            .and_then(|s| s.properties.get("honey_level").cloned())
            .as_deref(),
        Some("0")
    );
    // A bogus value for one property is skipped per property
    // (`BlockItemStateProperties.updateState`): the valid honey level still
    // applies, on the host and in the preview alike. The plain preview left
    // the x=8 column dry, and the hive preview left x=4 dry, so both are
    // reused here.
    let mixed = with_block_state(
        "minecraft:beehive",
        &[("honey_level", "3"), ("facing", "sideways")],
    );
    *game.held_mut() = Some(mixed.clone());
    assert!(game.use_hand(Some(&hit(8))).unwrap());
    let host_mixed = game.world.block(8, 65, 0);
    assert_eq!(
        property(&game, [8, 65, 0], "honey_level").as_deref(),
        Some("3"),
        "the host applies the valid property and skips the bogus one"
    );
    let preview = game
        .remote_can_place(&hit(4), &mixed)
        .expect("the hive previews");
    let state = preview
        .1
        .iter()
        .find(|(p, _)| [p.x, p.y, p.z] == [4, 65, 0])
        .map(|(_, s)| *s)
        .expect("the preview places the hive");
    assert_eq!(state, host_mixed, "the preview matches the host");
    // The component's write runs through the dry level with flag 2, as on
    // the host, so the shape updates it causes preview too: opening the
    // lower door half corrects the upper half to match, in the preview
    // exactly as the host placement leaves it (the x=4 column is dry
    // again, and the preview still writes nothing).
    let door = with_block_state("minecraft:oak_door", &[("open", "true")]);
    *game.held_mut() = Some(door.clone());
    assert!(game.use_hand(Some(&hit(12))).unwrap());
    let host_upper = game.world.block(12, 66, 0);
    assert_eq!(
        property(&game, [12, 66, 0], "open").as_deref(),
        Some("true")
    );
    let preview = game
        .remote_can_place(&hit(4), &door)
        .expect("the door previews");
    let upper = preview
        .1
        .iter()
        .find(|(p, _)| [p.x, p.y, p.z] == [4, 66, 0])
        .map(|(_, s)| *s)
        .expect("the preview places the door's upper half");
    assert_eq!(
        upper, host_upper,
        "the preview's upper half matches the host's"
    );
    assert_eq!(
        game.world.block(4, 65, 0),
        game.res.facts().air,
        "the preview is dry"
    );
    assert_eq!(game.world.block(4, 66, 0), game.res.facts().air);
}
