use super::sting;
use crate::mobs::goals::Cx;
use crate::mobs::world::with_test_world;
use crate::mobs::{Mob, MobEvent, Species, Who, sensor_scan_tests::kind};
use horizon_core::geometry::Vec3;

fn bee() -> Mob {
    let mut kind = kind();
    let k = std::sync::Arc::make_mut(&mut kind);
    k.id = "minecraft:bee".into();
    k.species = Species::Bee;
    k.attack_damage = 2.0;
    Mob::new(3, kind, Vec3::ZERO, 0.0)
}

/// `NeutralMob.updatePersistentAnger`: anger at the player ends on
/// Peaceful, as for a creative or spectator player (#11377).
#[test]
#[ignore = "daily"]
fn peaceful_ends_a_bees_anger_at_the_player() {
    assert!(
        with_test_world(&[], |w, _| {
            for (difficulty, still_angry) in [(2, true), (0, false)] {
                let mut w = w.clone();
                w.player = Some(crate::mobs::world::test_player(Vec3::new(1.0, 0.0, 0.0)));
                w.difficulty =
                    crate::mobs::spawning::LocalDifficulty::new(difficulty, 18000, 0, 0.0);
                let mut m = bee();
                let b = super::st(&mut m);
                b.angry_at = Some(Who::Player);
                b.anger_end = w.game_time + 400;
                super::update_persistent_anger(&mut m, &w);
                let angry = super::get(&m).is_some_and(|b| b.angry_at.is_some());
                assert_eq!(angry, still_angry, "difficulty {difficulty}");
            }
        }),
        "vanilla data is missing"
    );
}

/// `BeeGrowCropGoal.tick`: level event 2011 (data 15) comes before the
/// crop's new state (#11377).
#[test]
#[ignore = "daily"]
fn a_bee_sparks_a_crop_before_growing_it() {
    use crate::mobs::goals::Goal;
    crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            let wheat = registry.default_state("minecraft:wheat").unwrap();
            world.chunks.insert(
                (0, 0),
                std::sync::Arc::new(crate::chunk::Chunk::empty(0, 0)),
            );
            world.set(0, 63, 0, wheat).unwrap();
        },
        |w, _| {
            let mut m = bee();
            m.position = Vec3::new(0.5, 64.0, 0.5);
            let mut test_level = crate::health::TestLevel::new(1);
            let mut events = Vec::new();
            // The goal grows on a 1-in-reduced(30) roll.
            for _ in 0..1000 {
                if !events.is_empty() {
                    break;
                }
                let mut cx = Cx {
                    w,
                    level: &mut test_level.level(),
                    events: &mut events,
                };
                super::GrowCrop.tick(&mut m, &mut cx);
            }
            assert!(
                matches!(
                    events[..],
                    [
                        MobEvent::LevelEvent {
                            id: 2011,
                            pos: [0, 63, 0],
                            data: 15
                        },
                        MobEvent::SetBlock {
                            pos: [0, 63, 0],
                            ..
                        }
                    ]
                ),
                "{events:?}"
            );
        },
    );
}

/// `Bee.doHurtTarget` on Normal: a mob is poisoned for 10 seconds (200 ticks).
#[test]
#[ignore = "daily"]
fn a_bee_sting_asks_for_ten_seconds_of_poison_on_normal() {
    assert!(
        with_test_world(&[], |w, _| {
            let mut m = bee();
            let mut events = Vec::new();
            let mut test_level = crate::health::TestLevel::new(1);
            let mut cx = Cx {
                w,
                level: &mut test_level.level(),
                events: &mut events,
            };
            sting(&mut m, Who::Mob(9), &mut cx);
            assert!(events.iter().any(|e| matches!(
                e,
                MobEvent::Sting {
                    target: Who::Mob(9),
                    poison_ticks: 200,
                    ..
                }
            )));
        }),
        "vanilla data is missing"
    );
}

/// `NeutralMob.isAngryAtAllPlayers`: with `universal_anger` on and no
/// persistent anger target left, a bee still angry at the player targets
/// them; with the rule off it targets no one.
#[test]
#[ignore = "daily"]
fn universal_anger_lets_an_angry_bee_pick_the_player() {
    assert!(
        with_test_world(&[], |w, _| {
            for rule in [false, true] {
                let mut w = w.clone();
                w.player = Some(crate::mobs::world::test_player(Vec3::new(1.0, 0.0, 0.0)));
                w.universal_anger = rule;
                let mut m = bee();
                let b = super::st(&mut m);
                b.angry_at = None;
                b.anger_end = w.game_time + 400;
                m.ai.goals.add(1, super::BecomeAngryTarget::new());
                let mut random = crate::health::TestLevel::new(1);
                let mut events = Vec::new();
                let mut cx = Cx {
                    w: &w,
                    level: &mut random.level(),
                    events: &mut events,
                };
                let mut goals = std::mem::take(&mut m.ai.goals);
                for _ in 0..200 {
                    goals.tick(&mut m, &mut cx);
                }
                let targeted = m.ai.target == Some(Who::Player);
                m.ai.goals = goals;
                assert_eq!(targeted, rule, "universal_anger {rule}");
            }
        }),
        "vanilla data is missing"
    );
}

/// `NeutralMob.addPersistentAngerSaveData` and
/// `readPersistentAngerSaveData`: `anger_end_time` and `angry_at`, the
/// reference to the player the bee is angry at (`Bee` keeps the anger
/// itself). `mob_to_nbt`/`mob_from_nbt` are the pair `Game::mob_tree_nbt`
/// and `Game::load_mob` go through. Horizon modelled the target in
/// `Bee.angry_at` and wrote only the timer, so a bee that had stung a
/// player came back with its anger still counting but no one to attack.
#[test]
fn a_bees_anger_target_survives_a_save() {
    use crate::entity_nbt::{mob_from_nbt, mob_to_nbt, player_uuid};
    use horizon_core::nbt::Tag;
    let mut m = bee();
    {
        let b = super::st(&mut m);
        b.anger_end = 500;
        b.angry_at = Some(Who::Player);
    }
    let saved = mob_to_nbt(&m, [1, 2, 3, 4], None, None, |_| None);
    assert_eq!(
        saved.get("angry_at"),
        Some(&Tag::IntArray(player_uuid().to_vec())),
        "the save names the player"
    );
    let types = std::collections::HashMap::from([(m.kind.id.clone(), m.kind.clone())]);
    let back = mob_from_nbt(&saved, &types, 2, None).unwrap();
    let b = super::get(&back).unwrap();
    assert_eq!(b.angry_at, Some(Who::Player), "the reloaded target");
    assert_eq!(b.anger_end, 500, "the reloaded timer");
    // `storeNullable`: a calm bee writes no `angry_at`, even over a
    // compound that still names one.
    let calm = bee();
    let saved = mob_to_nbt(&calm, [1, 2, 3, 4], Some(&saved), None, |_| None);
    assert_eq!(saved.get("angry_at"), None, "no target, no key");
    // Anger at a mob: the loaded UUID is kept beside the sentinel until
    // the level resolves it, and a save writes it back as it was read.
    let mut raw = mob_to_nbt(&bee(), [1, 2, 3, 4], None, None, |_| None);
    if let Tag::Compound(map) = &mut raw {
        map.insert("angry_at".into(), Tag::IntArray(vec![9, 8, 7, 6]));
        map.insert("anger_end_time".into(), Tag::Long(500));
    }
    let back = mob_from_nbt(&raw, &types, 3, None).unwrap();
    let b = super::get(&back).unwrap();
    assert_eq!(b.angry_at, Some(Who::Mob(0)), "unresolved sentinel");
    assert_eq!(b.angry_at_ref, Some([9, 8, 7, 6]), "the loaded UUID");
    let again = mob_to_nbt(&back, [1, 2, 3, 4], None, None, |_| None);
    assert_eq!(
        again.get("angry_at"),
        Some(&Tag::IntArray(vec![9, 8, 7, 6])),
        "written back as read"
    );
}

/// `Bee.readAdditionalSaveData` and
/// `NeutralMob.readPersistentAngerSaveData` read every number through
/// `TagValueInput`'s any-numeric getters: a short, long, float or double
/// tag converts by `intValue`/`longValue`/`byteValue`, `anger_end_time`
/// absent falls back to the legacy `AngerTime` remaining ticks, and
/// `setTimeToRemainAngry` anchors that at the level's game time.
#[test]
fn a_bees_saved_numbers_read_as_any_numeric_tag() {
    use horizon_core::nbt::Tag;
    let load = |fields: Vec<(&str, Tag)>| {
        let mut m = bee();
        let tag = Tag::compound(fields);
        super::from_nbt(&mut m, &tag);
        m
    };
    let m = load(vec![
        ("HasNectar", Tag::Short(1)),
        ("HasStung", Tag::Long(2)),
        ("TicksSincePollination", Tag::Short(5)),
        ("CannotEnterHiveTicks", Tag::Long(7)),
        ("CropsGrownSincePollination", Tag::Double(9.9_f64.to_bits())),
        ("anger_end_time", Tag::Int(123)),
    ]);
    let b = super::get(&m).unwrap();
    assert!(super::has_nectar(&m), "a short 1 is nectar");
    assert!(super::has_stung(&m), "a long 2 has stung");
    assert_eq!(b.ticks_without_nectar, 5);
    assert_eq!(b.stay_out_of_hive, 7);
    assert_eq!(b.crops_grown, 9, "a double floors to its intValue");
    assert_eq!(b.anger_end, 123, "anger_end_time by getLong, any numeric");
    assert_eq!(b.anger_time, None);

    // `getBooleanOr` by byteValue (26.4): an integral 256 keeps low byte 0, but a
    // double saturates to 127, so it is nectar.
    let m = load(vec![("HasNectar", Tag::Int(256))]);
    assert!(!super::has_nectar(&m));
    let m = load(vec![("HasNectar", Tag::Double(256.0_f64.to_bits()))]);
    assert!(super::has_nectar(&m));
    // `getLong` floors a double (`DoubleTag.longValue`).
    let m = load(vec![("anger_end_time", Tag::Double((-1.5_f64).to_bits()))]);
    assert_eq!(super::get(&m).unwrap().anger_end, -2);
    let m = load(vec![("anger_end_time", Tag::Float(300.9_f32.to_bits()))]);
    assert_eq!(super::get(&m).unwrap().anger_end, 300);

    // No `anger_end_time`: the legacy `AngerTime` is ticks remaining,
    // settled against the game time by `finish_load`.
    for saved in [
        Tag::Int(600),
        Tag::Long(600),
        Tag::Double(600.9_f64.to_bits()),
    ] {
        let mut m = load(vec![("AngerTime", saved)]);
        let b = super::get(&m).unwrap();
        assert_eq!(b.anger_end, -1, "unset until the clock is known");
        assert_eq!(b.anger_time, Some(600));
        super::finish_load(&mut m, 1000);
        let b = super::get(&m).unwrap();
        assert_eq!(b.anger_end, 1600, "setTimeToRemainAngry at load");
        assert_eq!(b.anger_time, None);
    }
    // Both present: `anger_end_time` wins. Neither: -1, as vanilla.
    let m = load(vec![
        ("anger_end_time", Tag::Long(42)),
        ("AngerTime", Tag::Int(600)),
    ]);
    let b = super::get(&m).unwrap();
    assert_eq!(b.anger_end, 42);
    assert_eq!(b.anger_time, None);
    let m = load(vec![]);
    let b = super::get(&m).unwrap();
    assert_eq!(b.anger_end, -1);
    assert_eq!(b.anger_time, None);
}
