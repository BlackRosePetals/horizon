use super::{BlockEntityTick, BlockEntityTickSlot};
use crate::game::Game;
use crate::game::game_tests::tests::server_game;
use crate::game::published_loops::LoopFlow;
use horizon_client::block_entities::Pos;
use horizon_client::containers::BlockEntity;
use horizon_client::items::ItemStack;
use horizon_core::geometry::Vec3;

const A: Pos = (1, 64, 1);
const B: Pos = (3, 64, 1);
const C: Pos = (5, 64, 1);

/// Notes the entities it is asked about and those it sees after their tick, and once, on its
/// first visit, does `act`.
struct Mutate {
    act: Option<fn(&mut BlockEntityTick<'_, '_>)>,
    before: Vec<Pos>,
    after: Vec<Pos>,
}
impl Mutate {
    fn new(act: fn(&mut BlockEntityTick<'_, '_>)) -> Self {
        Self {
            act: Some(act),
            before: Vec::new(),
            after: Vec::new(),
        }
    }
}
impl BlockEntityTickSlot for Mutate {
    fn before(&mut self, tick: &mut BlockEntityTick<'_, '_>) -> LoopFlow {
        self.before.push(tick.pos);
        if let Some(act) = self.act.take() {
            act(tick);
        }
        LoopFlow::Continue
    }
    fn after(&mut self, tick: &mut BlockEntityTick<'_, '_>) {
        self.after.push(tick.pos);
    }
}

fn place(game: &mut Game<'_>, pos: Pos, block: &str) {
    let state = game.pack.assets.registry.default_state(block).unwrap();
    game.world.set(pos.0, pos.1, pos.2, state).unwrap();
    game.world
        .block_entities
        .insert(pos, BlockEntity::for_block(block).unwrap());
}

/// A server game with a player beside `A`, `B` and `C`, whose chunk ticks blocks, and
/// `blocks` placed in order.
fn with_blocks(blocks: &[(Pos, &str)], test: impl FnOnce(&mut Game<'_>)) {
    let mut game_resources = None;
    let mut game = server_game(&mut game_resources);
    game.player = Some(
        horizon_client::motion::PlayerMotion::new(game.motion, Vec3::new(8.5, 65.0, 8.5)).unwrap(),
    );
    game.update_chunk_tickets();
    assert!(game.block_ticking_at(A.0, A.2));
    for (pos, block) in blocks {
        place(&mut game, *pos, block);
    }
    test(&mut game);
}

fn stone_above(game: &mut Game<'_>, pos: Pos) {
    let at = [
        f64::from(pos.0) + 0.5,
        f64::from(pos.1) + 1.0,
        f64::from(pos.2) + 0.5,
    ];
    game.spawn_item(ItemStack::new("minecraft:stone", 1), at, [0.0; 3], 0);
}
fn hopper_count(game: &Game<'_>, pos: Pos) -> u32 {
    match game.world.block_entities.get(&pos) {
        Some(BlockEntity::Chest(items)) => items.iter().flatten().map(|s| s.count).sum(),
        other => panic!("no hopper at {pos:?}: {other:?}"),
    }
}

/// `ServerLevel.areEntitiesLoaded`: block entities of a chunk whose entities are not loaded yet
/// do not tick, and tick from the pass after the pending set is cleared.
#[test]
#[ignore = "daily"]
fn block_entities_wait_for_their_chunks_entities() {
    with_blocks(&[(A, "minecraft:hopper")], |game| {
        game.world.entities_pending.insert((A.0 >> 4, A.2 >> 4));
        let mut waiting = Mutate::new(|_| {});
        game.tick_block_entities_with(&mut waiting).unwrap();
        assert_eq!(waiting.before, []);
        game.world.entities_pending.clear();
        let mut ready = Mutate::new(|_| {});
        game.tick_block_entities_with(&mut ready).unwrap();
        assert_eq!(ready.before, [A]);
    });
}

/// A slot that removes the entity it is asked about and answers Continue: it does not tick,
/// and no `after` is called for it; the next one ticks.
#[test]
#[ignore = "daily"]
fn a_removed_current_entity_does_not_tick() {
    with_blocks(
        &[(A, "minecraft:hopper"), (B, "minecraft:hopper")],
        |game| {
            let mut slot = Mutate::new(|tick| {
                tick.game.world.block_entities.remove(&tick.pos);
            });
            game.tick_block_entities_with(&mut slot).unwrap();
            assert_eq!(slot.before, [A, B]);
            assert_eq!(slot.after, [B]);
        },
    );
}

/// A slot that puts another kind of block entity in the visited one's place: the old kind's
/// tick is not run on it, and no `after` is called for it.
#[test]
#[ignore = "daily"]
fn a_replaced_current_entity_of_another_kind_does_not_tick() {
    with_blocks(
        &[(A, "minecraft:hopper"), (B, "minecraft:hopper")],
        |game| {
            stone_above(game, A);
            let mut slot = Mutate::new(|tick| {
                let furnace = BlockEntity::for_block("minecraft:furnace").unwrap();
                tick.game.world.block_entities.insert(tick.pos, furnace);
            });
            game.tick_block_entities_with(&mut slot).unwrap();
            assert_eq!(slot.before, [A, B]);
            assert_eq!(slot.after, [B]);
            assert!(matches!(
                game.world.block_entities.get(&A),
                Some(BlockEntity::Furnace(_))
            ));
            assert_eq!(game.dropped.len(), 1, "no hopper tick took the item");
        },
    );
}

/// One a slot adds is not visited in this pass (the pass's list was taken when it started)
/// and is from the next.
#[test]
#[ignore = "daily"]
fn an_added_entity_ticks_from_the_next_pass() {
    with_blocks(
        &[(A, "minecraft:hopper"), (B, "minecraft:hopper")],
        |game| {
            let mut slot = Mutate::new(|tick| place(tick.game, C, "minecraft:hopper"));
            game.tick_block_entities_with(&mut slot).unwrap();
            assert_eq!(slot.before, [A, B]);
            assert_eq!(slot.after, [A, B]);
            let mut next = Mutate::new(|_| {});
            game.tick_block_entities_with(&mut next).unwrap();
            assert_eq!(next.before, [A, B, C]);
            assert_eq!(next.after, [A, B, C]);
        },
    );
}

/// A slot that runs the whole pass again from inside it: the nested pass ticks everything,
/// then the enclosing pass goes on with its own scratch. Its later hopper takes an item, and
/// its spawner list holds the spawner once, as its own pass ticked it.
#[test]
#[ignore = "daily"]
fn a_nested_pass_leaves_the_enclosing_pass_its_scratch() {
    with_blocks(
        &[
            (A, "minecraft:hopper"),
            (B, "minecraft:spawner"),
            (C, "minecraft:hopper"),
        ],
        |game| {
            let mut slot = Mutate::new(|tick| {
                tick.game.tick_block_entities().unwrap();
                // The nested pass ticked the spawner; the outer one has not yet.
                assert_eq!(tick.game.spawner_tick_positions, []);
                assert!(tick.game.item_columns.is_some(), "the outer pass's columns");
                stone_above(tick.game, C);
            });
            game.tick_block_entities_with(&mut slot).unwrap();
            assert_eq!(slot.before, [A, B, C]);
            assert_eq!(slot.after, [A, B, C]);
            assert_eq!(
                hopper_count(game, C),
                1,
                "the outer pass's hopper took the item"
            );
            assert!(game.dropped.is_empty());
            assert_eq!(game.spawner_tick_positions, [B]);
            assert!(game.item_columns.is_none());
        },
    );
}

/// A slot that catches a nested pass's panic and goes on: the enclosing pass still has its own
/// scratch, so the spawner it ticked is listed once and its later hopper takes an item.
#[test]
#[ignore = "daily"]
fn a_caught_nested_panic_leaves_the_enclosing_pass_its_scratch() {
    struct Boom;
    impl BlockEntityTickSlot for Boom {
        fn before(&mut self, _: &mut BlockEntityTick<'_, '_>) -> LoopFlow {
            panic!("the nested pass's slot");
        }
    }
    struct Catch;
    impl BlockEntityTickSlot for Catch {
        fn before(&mut self, tick: &mut BlockEntityTick<'_, '_>) -> LoopFlow {
            if tick.pos == C {
                assert_eq!(tick.game.spawner_tick_positions, [A]);
                let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    tick.game.tick_block_entities_with(&mut Boom)
                }));
                assert!(nested.is_err());
                assert_eq!(tick.game.spawner_tick_positions, [A]);
                assert!(tick.game.item_columns.is_some(), "the outer pass's columns");
                assert!(tick.game.pass_mobs.is_some(), "the outer pass's mobs");
                stone_above(tick.game, C);
            }
            LoopFlow::Continue
        }
    }
    with_blocks(
        &[
            (A, "minecraft:spawner"),
            (B, "minecraft:hopper"),
            (C, "minecraft:hopper"),
        ],
        |game| {
            game.tick_block_entities_with(&mut Catch).unwrap();
            assert_eq!(
                hopper_count(game, C),
                1,
                "the outer pass's hopper took the item"
            );
            assert_eq!(game.spawner_tick_positions, [A]);
            assert!(game.item_columns.is_none());
        },
    );
}
