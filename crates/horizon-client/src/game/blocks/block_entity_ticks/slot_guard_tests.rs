use super::{BlockEntityTick, BlockEntityTickSlot, TickedKind};
use crate::game::game_tests::tests::server_game;
use crate::game::published_loops::{Attributed, LoopFlow, LoopMod, LoopSlots};
use mod_api::content::crash::{ModCall, current_native_call};

struct Row;
impl LoopMod for Row {
    const CALL: ModCall = ModCall {
        id: "slot_guard",
        hook: "loop block_entities.tick",
        part: Some("slot_guard::Probe"),
    };
}

/// What ran, and the mod call each ran inside.
#[derive(Default)]
struct Probe {
    before: Vec<Option<ModCall>>,
    after: Vec<Option<ModCall>>,
}
#[derive(Default)]
struct Both(Probe);
impl BlockEntityTickSlot for Both {
    fn before(&mut self, _: &mut BlockEntityTick<'_, '_>) -> LoopFlow {
        self.0.before.push(current_native_call());
        LoopFlow::Continue
    }
    fn after(&mut self, _: &mut BlockEntityTick<'_, '_>) {
        self.0.after.push(current_native_call());
    }
}

/// Each call of a slot, before and after an entry, runs inside its mod's guard.
#[test]
#[ignore = "daily"]
fn a_slot_is_entered_as_its_mod_before_and_after_an_entry() {
    let mut game_resources = None;
    let mut game = server_game(&mut game_resources);
    let mut tick = BlockEntityTick {
        game: &mut game,
        pos: (8, 64, 8),
        kind: TickedKind::Hopper,
        mod_type: None,
    };
    let mut slots = <(Attributed<Row, Both>, ())>::make();
    assert_eq!(slots.before(&mut tick), LoopFlow::Continue);
    slots.after(&mut tick);
    let seen = slots.0.call(|slot| std::mem::take(&mut slot.0));
    assert_eq!(seen.before, [Some(Row::CALL)]);
    assert_eq!(seen.after, [Some(Row::CALL)]);
    assert_eq!(current_native_call(), None);
}
