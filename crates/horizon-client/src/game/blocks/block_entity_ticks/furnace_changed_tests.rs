use crate::game::game_tests::tests::server_game;
use horizon_client::{
    containers::{BlockEntity, Furnace, FurnaceKind},
    items::ItemStack,
};
use std::collections::HashMap;

/// `AbstractFurnaceBlockEntity.serverTick`'s changed flag: `burn` sets it,
/// and the old furnace calls `setChanged` at the end of the tick. A smelt
/// that completes while the furnace stays LIT changes the output and the
/// input without changing the block state, so nothing else marks it.
#[test]
#[ignore = "daily"]
fn a_finished_smelt_marks_the_chunk() {
    let mut game_resources = None;
    let mut game = server_game(&mut game_resources);
    let state = game
        .pack
        .assets
        .registry
        .default_state("minecraft:furnace")
        .unwrap();
    let pos = (8, 64, 8);
    game.world.set(pos.0, pos.1, pos.2, state).unwrap();
    game.world.block_entities.insert(
        pos,
        BlockEntity::Furnace(Furnace {
            kind: FurnaceKind::Furnace,
            items: [
                Some(ItemStack::new("minecraft:raw_iron", 1)),
                Some(ItemStack::new("minecraft:coal", 1)),
                None,
            ],
            lit_remaining: 5,
            lit_total: 200,
            cooking_timer: 199,
            cooking_total: 200,
            speed: 1.0,
            recipes_used: HashMap::new(),
        }),
    );
    game.world.modified.clear();

    game.tick_furnace(pos).expect("the furnace ticks");

    let Some(BlockEntity::Furnace(f)) = game.world.block_entities.get(&pos) else {
        panic!("no furnace");
    };
    assert_eq!(
        f.items[2].as_ref().map(|s| &*s.item),
        Some("minecraft:iron_ingot"),
        "the smelt completed"
    );
    assert!(
        game.world.modified.contains(&(0, 0)),
        "a finished smelt left the chunk unmarked"
    );
}

#[test]
#[ignore = "daily"]
fn a_refuel_while_lit_marks_the_chunk() {
    // litTimeRemaining goes 1 -> 0 and the furnace takes new fuel in the
    // same tick: it stays LIT, and consuming the fuel sets changed.
    let mut game_resources = None;
    let mut game = server_game(&mut game_resources);
    let state = game
        .pack
        .assets
        .registry
        .default_state("minecraft:furnace")
        .unwrap();
    let pos = (8, 64, 8);
    game.world.set(pos.0, pos.1, pos.2, state).unwrap();
    game.world.block_entities.insert(
        pos,
        BlockEntity::Furnace(Furnace {
            kind: FurnaceKind::Furnace,
            items: [
                Some(ItemStack::new("minecraft:raw_iron", 1)),
                Some(ItemStack::new("minecraft:coal", 2)),
                None,
            ],
            lit_remaining: 1,
            lit_total: 1600,
            cooking_timer: 10,
            cooking_total: 200,
            speed: 1.0,
            recipes_used: HashMap::new(),
        }),
    );
    game.world.modified.clear();

    game.tick_furnace(pos).expect("the furnace ticks");

    let Some(BlockEntity::Furnace(f)) = game.world.block_entities.get(&pos) else {
        panic!("no furnace");
    };
    assert_eq!(f.items[1].as_ref().map(|s| s.count), Some(1), "fuel used");
    assert!(f.items[2].is_none(), "nothing smelted");
    assert!(
        game.world.modified.contains(&(0, 0)),
        "a refuel left the chunk unmarked"
    );
}
