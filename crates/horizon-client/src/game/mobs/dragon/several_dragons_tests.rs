//! Several dragons in one level: only the End fight's own (`EnderDragonFight.dragonUUID`) is its
//! boss, every other one is an ordinary entity.
use super::*;
use crate::game::Dim;
use crate::game::native_entity_refs::tests::{with_client_game, with_game};

const SUMMONED: u32 = 100;
const BOSS: u32 = 200;

fn add(game: &mut Game<'_>, id: u32, at: [f64; 3]) {
    let mut dragon = Dragon::new(Vec3::new(at[0], at[1], at[2]), 0.0, i64::from(id));
    dragon.id = id;
    game.dragon.push(dragon);
    game.persist.uuids.insert(id, [id as i32, 0, 0, 1]);
}

/// The End with a summoned dragon that joined before the fight's own.
fn with_boss_and_summoned(test: impl FnOnce(&mut Game<'_>)) {
    with_game(|game| {
        game.dim = Dim::End;
        game.reset_entity_residency();
        game.dragon.discard();
        game.crystals.clear();
        add(game, SUMMONED, [0.0, 100.0, 0.0]);
        add(game, BOSS, [40.0, 100.0, 0.0]);
        game.fight.loaded = true;
        game.fight.needs_scan = false;
        game.fight.killed = false;
        game.fight.previously_killed = false;
        game.fight.dragon_uuid = Some([BOSS as i32, 0, 0, 1]);
        test(game);
    });
}

fn ids(game: &Game<'_>) -> Vec<u32> {
    game.dragon.iter().map(|d| d.id).collect()
}

/// `EnderDragon.tickDeath`: a dragon without a `dragonFight` is worth 500, and
/// `setDragonKilled` takes only the fight's UUID.
#[test]
#[ignore = "daily"]
fn a_summoned_dragons_death_does_not_win_the_fight() {
    with_boss_and_summoned(|game| {
        let last_tick = |game: &mut Game<'_>, id| {
            game.orbs.clear();
            game.with_dragon(id, |g| {
                g.dragon.as_mut().unwrap().death_time = 199;
                g.tick_dragon_death();
            });
            game.orbs
                .iter()
                .map(|o| o.value as i64 * o.count as i64)
                .sum::<i64>()
        };
        // Tick 200 pays floor(500 * 0.08) and floor(500 * 0.2).
        assert_eq!(last_tick(game, SUMMONED), 140);
        assert_eq!(ids(game), [BOSS]);
        assert!(!game.fight.killed && !game.fight.previously_killed);
        // The fight's own pays the first kill's 12000.
        assert_eq!(last_tick(game, BOSS), 960 + 2400);
        assert!(game.fight.killed && game.dragon.is_none());
    });
}

/// `EnderDragonFight.updateDragon` takes the health of the dragon with its UUID.
#[test]
#[ignore = "daily"]
fn the_boss_bar_shows_the_fights_own_dragon() {
    with_boss_and_summoned(|game| {
        game.dragon.get_mut(SUMMONED).unwrap().health = 20.0;
        game.dragon.get_mut(BOSS).unwrap().health = 100.0;
        assert_eq!(
            game.dragon_boss_progress([0.0, 128.0, 0.0], true),
            Some(0.5)
        );
    });
}

/// `EnderDragon.checkCrystals`: a removed crystal stops healing every dragon it
/// healed, and the others keep theirs.
#[test]
#[ignore = "daily"]
fn a_destroyed_crystal_heals_no_summoned_dragon() {
    with_boss_and_summoned(|game| {
        // Out of reach of each other's explosion.
        for (id, x) in [(301, 0.0), (302, 30.0)] {
            game.crystals.push(Crystal::new(id, Vec3::new(x, 100.0, 0.0), false, 0));
        }
        let second = game.crystals[1].join;
        // One tick of a `NoAI` dragon on its healing beat: what it healed. A seed whose
        // `nextInt(1000)` and `nextInt(10)` neither play a sound nor look for a new crystal.
        let seed = (0..)
            .find(|&s| {
                let mut r = LegacyRandom::new(s);
                let _ = r.next_int_bound(1000);
                r.next_int_bound(10) != Ok(0)
            })
            .unwrap();
        let healed = |game: &mut Game<'_>| {
            game.with_dragon(SUMMONED, |g| {
                let d = g.dragon.as_mut().unwrap();
                (d.no_ai, d.ticks, d.health) = (true, 9, 50.0);
                d.ambient_time = -1000;
                d.random = LegacyRandom::new(seed);
                g.tick_dragon();
                g.dragon.as_ref().unwrap().health - 50.0
            })
            .unwrap()
        };
        game.dragon.get_mut(SUMMONED).unwrap().nearest_crystal = Some(second);
        game.destroy_crystal(0, None, CrystalDamage::Direct);
        assert_eq!(healed(game), 1.0, "its own crystal still stands");
        game.destroy_crystal(0, None, CrystalDamage::Direct);
        assert_eq!(healed(game), 0.0, "its crystal is gone");
    });
}

/// `EnderDragonFight.findOrCreateDragon`: the first living dragon of the level
/// becomes the fight's; a new one is made only when there is none.
#[test]
#[ignore = "daily"]
fn the_fight_adopts_the_first_living_dragon() {
    with_boss_and_summoned(|game| {
        game.fight.dragon_uuid = Some([9, 9, 9, 9]);
        game.dragon.get_mut(SUMMONED).unwrap().health = 0.0;
        game.find_or_create_dragon();
        assert_eq!(ids(game), [SUMMONED, BOSS]);
        assert_eq!(game.fight_dragon_id(), Some(BOSS));
        game.dragon.get_mut(BOSS).unwrap().health = 0.0;
        game.find_or_create_dragon();
        assert_eq!(ids(game).len(), 3, "a new one beside the dying ones");
        assert_eq!(game.fight_dragon_id(), ids(game).last().copied());
    });
}

/// The fight waits for its arena and for the region that holds it; a dragon
/// that is not its own ticks wherever it is.
#[test]
#[ignore = "daily"]
fn a_summoned_dragon_ticks_without_the_fight() {
    with_boss_and_summoned(|game| {
        let ticks = |game: &Game<'_>, id| game.dragon.get(id).unwrap().ticks;
        assert!(!game.arena_loaded());
        game.tick_fight();
        assert_eq!((ticks(game, SUMMONED), ticks(game, BOSS)), (1, 0));
        game.dragon.remove(BOSS);
        game.fight = Fight::elsewhere();
        game.tick_fight();
        assert_eq!(ticks(game, SUMMONED), 2);
    });
}

/// `DragonSittingFlamingPhase.end` discards the phase's own cloud.
#[test]
#[ignore = "daily"]
fn a_flame_that_ends_leaves_the_other_dragons_flame() {
    with_boss_and_summoned(|game| {
        for (dragon, cloud) in [(SUMMONED, 401), (BOSS, 402)] {
            game.breath_clouds.push(Breath {
                attachment_lifetime: Default::default(),
                join: Default::default(),
                id: cloud,
                at: [0.0; 3],
                motion: [0.0; 3],
                radius: 5.0,
                age: 0,
                duration: 200,
                from_dragon: true,
                victims: Vec::new(),
                potion: None,
            });
            game.dragon.get_mut(dragon).unwrap().flame = Some(cloud);
        }
        game.dragon.get_mut(BOSS).unwrap().flame_ended = true;
        game.end_dragon_flame();
        let left: Vec<_> = game.breath_clouds.iter().map(|c| c.id).collect();
        assert_eq!(left, [401]);
    });
}

/// Guests are told of each dragon once, and only of those above the id asked from.
#[test]
#[ignore = "daily"]
fn guests_track_every_dragon_once() {
    crate::game::native_guest_turn_tests::with_guests(|game| {
        game.dragon.discard();
        add(game, SUMMONED, [0.0, 100.0, 0.0]);
        add(game, BOSS, [40.0, 100.0, 0.0]);
        let tracked = |game: &mut Game<'_>, after| {
            let mut states = horizon_client::lan::entity::States::default();
            game.lan_object_states(&mut states, false, after);
            states
                .as_slice()
                .iter()
                .filter(|s| s.kind == "minecraft:ender_dragon")
                .map(|s| (s.id, s.stepped))
                .collect::<Vec<_>>()
        };
        let (first, second) = ((SUMMONED as i32, true), (BOSS as i32, true));
        assert_eq!(tracked(game, 0), [first, second]);
        assert_eq!(tracked(game, SUMMONED), [second]);
    });
}

/// `ClientLevel.addEntity` removes the entity that had the id.
#[test]
#[ignore = "daily"]
fn a_client_replaces_a_dragon_sent_again() {
    with_client_game(|game| {
        game.dragon.discard();
        game.spawn_remote_dragon(420, [1.0, 80.0, 2.0], 0.0);
        game.spawn_remote_dragon(420, [3.0, 90.0, 4.0], 0.0);
        assert_eq!(ids(game), [420]);
        assert_eq!(game.dragon.get(420).unwrap().position.y, 90.0);
    });
}

/// Two dragons saved at one place each keep the fields of their own record.
#[test]
#[ignore = "daily"]
fn dragons_at_one_place_save_their_own_fields() {
    with_game(|game| {
        game.dragon.discard();
        let mut saved = Dragon::new(Vec3::new(2.0, 90.0, 3.0), 0.0, 0);
        for (no_ai, uuid) in [(false, [5, 0, 0, 1]), (true, [5, 0, 0, 2])] {
            saved.no_ai = no_ai;
            game.spawn_loaded_entity((0, 0), saved.to_nbt(uuid, None), None);
        }
        let chunks = game.entity_chunks(&[(0, 0)].into_iter().collect(), false);
        let no_ai: Vec<_> = chunks[0].1.iter().map(|t| t.get("NoAI").cloned()).collect();
        assert_eq!(no_ai, [None, Some(Tag::Byte(1))]);
    });
}
