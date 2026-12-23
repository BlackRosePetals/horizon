//! What a vanished staff member does must not reach players who can't see them.
use super::*;
use crate::game::creatures::SpawnSite;
use crate::game::lan_mobs::view_tests::game_of;
use horizon_client::{
    lan::{Out, guest::InboxItem},
    motion::PlayerMotion,
};
use horizon_core::geometry::Vec3;
use horizon_protocol::packets::{Empty, play, play::Clientbound as C, play::Serverbound as S};
use std::sync::mpsc::Receiver;

fn vanish(game: &mut Game<'_>, uuid: u128) {
    let node = mod_api::PermissionNode::new(
        "staff-tools.vanish.see",
        mod_api::PermissionValueType::Boolean,
    );
    assert!(
        game.lan
            .as_mut()
            .unwrap()
            .hub
            .set_node_hidden(uuid, Some(node))
    );
}

fn packets(received: &[(u32, Receiver<Out>)], conn: u32) -> usize {
    let rx = &received.iter().find(|r| r.0 == conn).unwrap().1;
    std::iter::from_fn(|| rx.try_recv().ok()).count()
}

#[test]
#[ignore = "daily"]
fn a_vanished_guests_own_sounds_reach_no_one() {
    let mut resources = None;
    let (mut game, received) = game_of(&mut resources, &[(2, "Staff", 8.5), (3, "Guest", 9.5)]);
    game.tick_guests();
    packets(&received, 3);
    game.own_sound(2, "minecraft:entity.player.swim", 1.0, 1.0);
    assert!(packets(&received, 3) > 0, "a visible guest is heard");
    vanish(&mut game, 2);
    packets(&received, 3);
    game.own_sound(2, "minecraft:entity.player.swim", 1.0, 1.0);
    assert_eq!(packets(&received, 3), 0);
}

/// The play packets `conn` was sent since the last look.
fn decoded(received: &[(u32, Receiver<Out>)], conn: u32) -> Vec<C> {
    let rx = &received.iter().find(|r| r.0 == conn).unwrap().1;
    let bodies = std::iter::from_fn(|| rx.try_recv().ok()).flat_map(|out| match out {
        Out::Packet(body) => vec![body],
        Out::Packets(bodies) => bodies,
        _ => Vec::new(),
    });
    bodies
        .filter_map(|body| {
            let mut reader = horizon_protocol::buf::Reader::new(&body);
            let id = reader.varint().ok()?;
            C::decode(id, reader.rest()).ok()
        })
        .collect()
}

#[test]
#[ignore = "daily"]
fn a_sound_bound_to_a_vanished_guest_reaches_no_one() {
    let mut resources = None;
    let (mut game, received) = game_of(&mut resources, &[(2, "Staff", 8.5), (3, "Guest", 9.5)]);
    game.tick_guests();
    let emitter = game.lan.as_ref().unwrap().hub.guest(2).unwrap().entity_id as u32;
    let riptide = "minecraft:item.trident.riptide_1";
    let at = [8.5, 100.0, 8.5];
    let C::Sound(expected) = game
        .lan
        .as_ref()
        .unwrap()
        .hub
        .sound_packet(riptide, at, 1.0, 1.0, 0, 0)
    else {
        panic!("a sound packet")
    };
    for vanished in [false, true] {
        if vanished {
            vanish(&mut game, 2);
        }
        decoded(&received, 3);
        game.audio.capture = Some(Default::default());
        let sound = crate::game::level_sounds::LevelSound::new(riptide, at, 1.0, 1.0);
        game.play_bound_sound(sound, emitter, None);
        game.lan_broadcast_effects();
        let heard = decoded(&received, 3).into_iter().any(|p| match p {
            C::Sound(p) => p.sound == expected.sound,
            C::SoundEntity(p) => p.sound == expected.sound,
            _ => false,
        });
        assert_eq!(heard, !vanished, "vanished {vanished}");
    }
}

#[test]
#[ignore = "daily"]
fn a_vanished_guests_riptide_spin_hits_no_mob() {
    for vanished in [false, true] {
        let mut resources = None;
        let (mut game, received) = game_of(&mut resources, &[(2, "Staff", 8.5), (3, "Guest", 9.5)]);
        game.tick_guests();
        let zombie = game
            .spawn_mob("minecraft:zombie", [8.5, 100.0, 8.5], true, SpawnSite::Raw)
            .unwrap();
        let health = |game: &Game<'_>| game.mobs.iter().find(|m| m.id == zombie).unwrap().health;
        let full = health(&game);
        if vanished {
            vanish(&mut game, 2);
        }
        let mut body = PlayerMotion::new(game.motion, Vec3::new(8.5, 100.0, 8.5)).unwrap();
        body.entity_id = game.lan.as_ref().unwrap().hub.guest(2).unwrap().entity_id;
        body.auto_spin_attack_ticks = 10;
        body.auto_spin_attack_dmg = 8.0;
        game.lan
            .as_mut()
            .unwrap()
            .hub
            .update_guest(2, |g| {
                g.position = [8.5, 100.0, 8.5];
                g.motion = Some(Box::new(body));
            })
            .unwrap();
        decoded(&received, 3);
        game.as_guest(2, |game| game.server_spin_attack()).unwrap();
        game.lan_broadcast_effects();
        let particles = decoded(&received, 3)
            .iter()
            .any(|p| matches!(p, C::LevelParticles(_)));
        assert_eq!(health(&game) < full, !vanished, "vanished {vanished}");
        assert_eq!(particles, !vanished, "vanished {vanished}");
    }
}

#[test]
#[ignore = "daily"]
fn a_vanished_guest_is_neither_needed_nor_counted_for_sleeping() {
    let mut resources = None;
    let (mut game, _received) = game_of(&mut resources, &[(2, "Staff", 8.5), (3, "Guest", 9.5)]);
    game.tick_guests();
    let hub = &mut game.lan.as_mut().unwrap().hub;
    hub.update_guest(2, |g| g.bed = Some([8, 100, 8]));
    let (active, sleeping, _) = game.sleep_counts();
    vanish(&mut game, 2);
    assert_eq!(
        game.sleep_counts(),
        (active - 1, sleeping - 1, 0),
        "the vanished sleeper is out of both counts"
    );
}

#[test]
#[ignore = "daily"]
fn a_vanished_guests_landing_leaves_farmland_alone() {
    for vanished in [false, true] {
        let mut resources = None;
        let (mut game, _received) = game_of(&mut resources, &[(2, "Staff", 8.5)]);
        let farmland = game
            .pack
            .assets
            .registry
            .default_state("minecraft:farmland")
            .unwrap();
        game.world.set(8, 99, 8, farmland).unwrap();
        game.tick_guests();
        if vanished {
            vanish(&mut game, 2);
        }
        let hub = &mut game.lan.as_mut().unwrap().hub;
        hub.update_guest(2, |g| {
            g.position = [8.5, 104.0, 8.5];
            g.previous_position = g.position;
            g.on_ground = false;
        });
        // One move of four blocks onto the farmland's top.
        hub_move(&mut game, 99.9375, true);
        game.tick_guests();
        assert_eq!(
            game.world.block(8, 99, 8) == farmland,
            vanished,
            "vanished {vanished}"
        );
    }
}

/// A client tick that moved guest 2 to height `y`, as its packets say.
fn hub_move(game: &mut Game<'_>, y: f64, ground: bool) {
    game.lan.as_mut().unwrap().hub.update_guest(2, |g| {
        let [x, _, z] = g.position;
        for packet in [
            S::MovePlayerPos(play::MovePlayerPos {
                x,
                y,
                z,
                flags: u8::from(ground),
            }),
            S::ClientTickEnd(Empty),
        ] {
            g.inbox.push_back(InboxItem::Packet(packet, None));
        }
    });
    game.tick_lan_packets();
}
