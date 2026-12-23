//! A mod of the SDK of c666da0ce8 (revision 3) is told of `living_heal`, the living motion hooks
//! and `entity_leave_level` as that SDK had their events, and its changes to them arrive.
use super::*;

const SDK: u32 = 3;

/// No older mod is lent it.
struct Living;
impl mod_api::LivingEntityView for Living {
    fn id(&self) -> u32 {
        7
    }
    fn kind(&self) -> Option<mod_api::EntityTypeKey> {
        None
    }
    fn health(&self) -> Option<f32> {
        None
    }
    fn absorption(&self) -> Option<f32> {
        None
    }
    fn max_health(&self) -> Option<f32> {
        None
    }
    fn effect(&self, _: mod_api::EffectKey) -> Option<mod_api::ActiveEffect> {
        None
    }
    fn effects(&self) -> Option<Vec<mod_api::ActiveEffect>> {
        None
    }
    fn potion_affected(&self, _: mod_api::EffectKey) -> bool {
        false
    }
    fn attribute_value(&self, _: &str) -> Option<f64> {
        None
    }
    fn attribute_base_value(&self, _: &str) -> Option<f64> {
        None
    }
    fn no_ai(&self) -> Option<bool> {
        None
    }
}

/// Calls the wasm mod, which answers what it is sent with `guest`.
fn told(guest: fn(&[u8]) -> Vec<u8>, call: impl FnOnce(&WasmMod)) {
    OLDER_GUEST.set(Some((SDK, guest)));
    call(&WasmMod::default());
    OLDER_GUEST.set(None);
}

/// A text as it crosses: its length, then its bytes.
fn text(text: &str) -> Vec<u8> {
    [&(text.len() as u32).to_le_bytes(), text.as_bytes()].concat()
}

/// A motion event with the value `value`, as that SDK's hooks read it.
fn motion(value: f32) -> Vec<u8> {
    [
        &7u32.to_le_bytes()[..],
        &text("minecraft:zombie"),
        &value.to_le_bytes(),
    ]
    .concat()
}

/// Its answer to `motion(1.5)`: the entity, then the value it left in the event.
fn doubled(sent: &[u8]) -> Vec<u8> {
    assert_eq!(sent, motion(1.5));
    [7u32.to_le_bytes(), (1.5f32 * 2.0).to_le_bytes()].concat()
}

#[test]
fn an_older_mod_changes_a_living_entitys_motion() {
    let (entity, kind, living) = (7, "minecraft:zombie", &Living);
    let mut jump = mod_api::LivingJumpPowerEvent {
        entity,
        kind,
        living,
        power: 1.5,
    };
    told(doubled, |older| {
        older.living_jump_power(&Context, &mut jump)
    });
    let mut speed = mod_api::LivingSpeedEvent {
        entity,
        kind,
        living,
        speed: 1.5,
    };
    told(doubled, |older| older.living_speed(&Context, &mut speed));
    let mut flying = mod_api::LivingFlyingSpeedEvent {
        entity,
        kind,
        living,
        speed: 1.5,
    };
    told(doubled, |older| {
        older.living_flying_speed(&Context, &mut flying);
    });
    assert_eq!((jump.power, speed.speed, flying.speed), (3.0, 3.0, 3.0));
}

#[test]
fn an_older_mod_changes_and_cancels_a_heal() {
    let mut event = mod_api::LivingHealEvent {
        entity: 7,
        living: &Living,
        amount: 1.5,
        cancelled: false,
    };
    told(
        |sent| {
            assert_eq!(
                sent,
                [&[7, 0, 0, 0][..], &1.5f32.to_le_bytes(), &[0]].concat()
            );
            let mut answer = Writer::for_revision(SDK);
            answer.put(&mod_api::Flow::Cancel);
            answer.put(&7u32);
            answer.put(&4f32);
            answer.put(&true);
            answer.into_bytes()
        },
        |older| {
            let flow = older.living_heal(&Context, &mut event);
            assert!(matches!(flow, mod_api::Flow::Cancel));
        },
    );
    assert_eq!((event.amount, event.cancelled), (4.0, true));
}

#[test]
fn an_older_mod_hears_that_an_entity_left_without_the_reason_and_stack() {
    let reason = mod_api::LeaveReason::UnloadedToChunk;
    let mut event = mod_api::EntityLeaveLevelEvent {
        dimension: "minecraft:overworld",
        entity: 7,
        kind: "minecraft:item",
        reason,
        stack: None,
    };
    told(
        |sent| {
            let known = [
                text("minecraft:overworld"),
                7u32.to_le_bytes().to_vec(),
                text("minecraft:item"),
            ];
            assert_eq!(sent, known.concat());
            // It may write the entity back, as every hook.
            9u32.to_le_bytes().to_vec()
        },
        |older| older.entity_leave_level(&mut guest::Guest, &mut event),
    );
    // Its answer was read, and what it knows nothing of stays.
    assert_eq!(event.entity, 9);
    assert!(event.reason == reason);
}
