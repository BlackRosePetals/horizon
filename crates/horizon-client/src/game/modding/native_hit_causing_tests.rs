//! `HitHost::causing` names the player behind a hit on a mob at the sites that build their
//! level with `damage_level_of!`, in that player's turn and outside it.
#![cfg(test)]
use super::Game;
use super::native_entity_refs::tests::with_game;
use super::native_item_places::tests::open_to_lan;
use super::native_sound_refs::tests::guest;
use horizon_client::mobs::Mob;
use horizon_client::motion::PlayerMotion;
use horizon_core::geometry::Vec3;
use mod_api::{Flow, Hooks, LevelRandomHost, LivingIncomingDamageEvent, ModEntry};
use std::sync::{Arc, Mutex};

const VICTIM: u32 = 101;
const GUEST: u32 = 21;
const AT: [f64; 3] = [1.5, 64.0, 1.5];

/// The id and the health of each hit's causing entity, as its listener saw them.
struct Listener(Arc<Mutex<Vec<Option<(u32, f32)>>>>);

#[mod_api::__subscriptions]
impl Hooks for Listener {
    fn living_incoming_damage(
        &self,
        level: &mut dyn LevelRandomHost,
        _: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        let hit = level.hit().expect("the hit host is lent");
        let seen = hit
            .causing()
            .map(|by| (by.entity().id(), by.health().unwrap()));
        self.0.lock().unwrap().push(seen);
        Flow::Continue
    }
}

/// What the listener saw while `hit` hurt a cow beside a guest at 13 health.
fn seen_by(hit: impl FnOnce(&mut Game<'_>)) -> Vec<Option<(u32, f32)>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mods = vec![ModEntry::new(
        "hit-causing",
        Box::new(Listener(seen.clone())),
    )]
    .into();
    mod_platform::testing::with_mods(mods, || {
        crate::game::api_values::register_game_keys(std::iter::empty());
        with_game(|game| {
            open_to_lan(game);
            game.build_registries();
            let (mut player, _rx) = guest(GUEST, 21, AT);
            player.loaded = true;
            player.load_timeout = 0;
            let [x, y, z] = AT;
            let mut motion = PlayerMotion::new(game.motion, Vec3::new(x, y, z)).unwrap();
            motion.set_health(13.0, false).unwrap();
            player.motion = Some(Box::new(motion));
            player.health = 13.0;
            game.lan.as_mut().unwrap().hub.guests.push(player);
            let kind = game.res.mob_types().get("minecraft:cow").unwrap().clone();
            game.mobs
                .push(Mob::new(VICTIM, kind, Vec3::new(2.5, 64.0, 1.5), 0.0));
            hit(game);
        });
    });
    let seen = seen.lock().unwrap();
    seen.clone()
}

fn hurt(game: &mut Game<'_>, by: Option<u32>) {
    let cow = game.entity(VICTIM).unwrap();
    let by = by.map(|id| game.entity(id).unwrap());
    let kind = if by.is_some() {
        "minecraft:player_attack"
    } else {
        "minecraft:generic"
    };
    assert_eq!(cow.hurt(game, kind, 4.0, by, by), Some(true), "it lands");
}

#[test]
#[ignore = "daily"]
fn a_guests_hit_in_their_turn_lends_the_guest() {
    let seen = seen_by(|game| {
        game.for_player(super::commands::Target::Guest(GUEST), |game| {
            hurt(game, Some(GUEST));
        });
    });
    assert_eq!(seen, [Some((GUEST, 13.0))]);
}

#[test]
#[ignore = "daily"]
fn a_guests_hit_outside_their_turn_lends_the_guest() {
    assert_eq!(
        seen_by(|game| hurt(game, Some(GUEST))),
        [Some((GUEST, 13.0))]
    );
}

#[test]
#[ignore = "daily"]
fn a_hit_nobody_caused_lends_nobody() {
    assert_eq!(seen_by(|game| hurt(game, None)), [None]);
}
