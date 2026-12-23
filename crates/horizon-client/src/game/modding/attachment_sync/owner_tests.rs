//! Owner-only values over LAN TCP: the owner is sent theirs on a change, on joining and in
//! another dimension; a player who sees the owner never is.
use super::transport_tests::{VALUE, peer, set_level, store, wait_server_ticks};
use horizon_core::nbt::Tag;
use horizon_mod_runtime::attachments::{Holder, OwnerAttachmentType};
use horizon_protocol::{
    attachment_sync,
    buf::{Codec, Ident, Reader},
    connection::Connection,
    packets::play,
};
use std::time::{Duration, Instant};

const NAME: &str =
    "game::attachment_sync::owner_tests::an_owner_only_value_is_sent_to_its_player_alone";

static SECRET: OwnerAttachmentType<i32> = OwnerAttachmentType::new(
    "sync_route",
    "secret",
    || 0,
    mod_api::AttachmentCodec {
        encode: |n| Ok([("n".into(), Tag::Int(*n))].into()),
        decode: |c| match c.get(&"n".into()) {
            Some(Tag::Int(n)) => Ok(*n),
            _ => Err(mod_api::AttachmentError::Decode),
        },
    },
);

/// Sync is on only with a mod.
struct Plain;
#[mod_api::__subscriptions]
impl mod_api::Hooks for Plain {}

type Change = (Holder, String, Option<i32>);

/// Every synced change `c` is sent up to and including `last`.
fn changes_until(c: &mut Connection, last: &Change) -> Vec<Change> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut seen = Vec::new();
    while !seen.contains(last) {
        assert!(Instant::now() < deadline, "no {last:?} in {seen:?}");
        let (id, body) = match c.recv() {
            Ok(packet) => packet,
            Err(error) if error.is_timed_out() => continue,
            Err(error) => panic!("peer receive failed: {error}"),
        };
        if id == horizon_protocol::ids::play::clientbound::CUSTOM_PAYLOAD {
            let mut reader = Reader::new(&body);
            if Ident::read(&mut reader).unwrap() == attachment_sync::CHANNEL {
                let message = attachment_sync::decode(reader.rest()).unwrap();
                seen.extend(message.changes.iter().map(|change| {
                    let value = change.value.as_ref().map(|v| match v.get(&"n".into()) {
                        Some(Tag::Int(n)) => *n,
                        other => panic!("unexpected value {other:?}"),
                    });
                    (message.holder, change.name.to_string().unwrap(), value)
                }));
            }
            continue;
        }
        match play::Clientbound::decode(id, &body).unwrap() {
            play::Clientbound::KeepAlive(p) => {
                c.send(&play::Serverbound::KeepAlive(p).encode()).unwrap()
            }
            // The next chunks, and who stands in them, wait for these answers.
            play::Clientbound::ChunkBatchFinished(_) => c
                .send(
                    &play::Serverbound::ChunkBatchReceived(play::ChunkBatchReceived {
                        chunks_per_tick: 64.0,
                    })
                    .encode(),
                )
                .unwrap(),
            play::Clientbound::PlayerPosition(p) => c
                .send(
                    &play::Serverbound::AcceptTeleportation(play::AcceptTeleportation {
                        id: p.teleport,
                        x: p.position[0],
                        y: p.position[1],
                        z: p.position[2],
                        yaw: p.yaw,
                        pitch: p.pitch,
                    })
                    .encode(),
                )
                .unwrap(),
            play::Clientbound::Disconnect(p) => panic!("disconnected: {p:?}"),
            _ => {}
        }
    }
    seen
}

#[test]
#[ignore = "daily"]
fn an_owner_only_value_is_sent_to_its_player_alone() {
    std::env::var_os("HORIZON_TEST_RESOURCES")
        .expect("missing HORIZON_TEST_RESOURCES: a prepared resource root");
    if super::super::native_entity_refs::tests::run_fresh_cases(
        NAME,
        "HORIZON_ATTACHMENT_OWNER_CHILD",
        &["owner"],
    ) {
        return;
    }
    let mods = vec![mod_api::ModEntry::new("sync_route", Box::new(Plain))].into();
    mod_platform::testing::with_mods(mods, || {
        super::super::native_entity_refs::tests::with_client_game(|game| {
            game.settings.render_distance = 2;
            game.settings.simulation_distance = 2;
            let options = horizon_client::title::WorldOptions {
                world_type: horizon_client::save::WorldPreset::Flat,
                ..Default::default()
            };
            game.open_integrated("sync_owner", Some("Owner"), Some(1), true, Some(&options))
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(60);
            while !game
                .remote
                .as_ref()
                .is_some_and(|r| r.logged_in && r.joined)
            {
                game.poll_remote().unwrap();
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            let port = game
                .integrated
                .as_ref()
                .unwrap()
                .call(|server| {
                    server.publish(super::super::lan::LanSettings {
                        port: 0,
                        guest_commands: false,
                        force_game_mode: false,
                    })
                })
                .unwrap()
                .unwrap();
            let uuid = horizon_protocol::crypto::offline_uuid("SecretOwner");
            let secret = |value| (Holder::Player(uuid), "secret".to_string(), value);
            let public = |value| (Holder::Player(uuid), "value".to_string(), Some(value));
            let level = |value| (Holder::Level, "value".to_string(), Some(value));
            let with_server = |game: &super::Game<'_>, f: fn(&mut super::Game<'_>, u128)| {
                let integrated = game.integrated.as_ref().unwrap();
                integrated.call(move |server| f(server, uuid)).unwrap();
            };

            let mut owner = peer(port, "SecretOwner", true);
            with_server(game, |server, uuid| {
                SECRET.set(store(server), uuid, 31).unwrap();
            });
            changes_until(&mut owner, &secret(Some(31)));

            // The watcher starts seeing the owner after the value was set, then sees it change.
            let mut watcher = peer(port, "SecretWatcher", true);
            let mut watched = Vec::new();
            with_server(game, |server, uuid| {
                assert!(server.native_run_command("tp SecretWatcher SecretOwner"));
                VALUE
                    .set(store(server), Holder::Player(uuid), 1)
                    .unwrap();
            });
            watched.extend(changes_until(&mut watcher, &public(1)));
            with_server(game, |server, uuid| {
                SECRET.set(store(server), uuid, 32).unwrap();
                VALUE
                    .set(store(server), Holder::Player(uuid), 2)
                    .unwrap();
            });
            watched.extend(changes_until(&mut watcher, &public(2)));
            changes_until(&mut owner, &secret(Some(32)));

            // Joining again: the saved value comes back to the owner before a mod reads it.
            drop(owner);
            let online = |game: &super::Game<'_>| {
                let integrated = game.integrated.as_ref().unwrap();
                integrated
                    .call(move |server| {
                        let hub = &server.lan.as_ref().unwrap().hub;
                        hub.guests.iter().any(|g| g.uuid == uuid)
                    })
                    .unwrap()
            };
            let deadline = Instant::now() + Duration::from_secs(30);
            while online(game) {
                assert!(Instant::now() < deadline, "the owner never left");
                wait_server_ticks(game, 1);
            }
            let mut owner = peer(port, "SecretOwner", true);
            changes_until(&mut owner, &secret(Some(32)));

            // Another dimension: the owner's client starts over and is sent it again.
            with_server(game, |server, _| {
                assert!(server.native_run_command(
                    "execute in minecraft:the_nether run tp SecretOwner 0 100 0"
                ));
            });
            changes_until(&mut owner, &secret(Some(32)));
            // Changed and removed there, while the watcher is elsewhere.
            with_server(game, |server, uuid| {
                SECRET.set(store(server), uuid, 33).unwrap();
            });
            changes_until(&mut owner, &secret(Some(33)));
            with_server(game, |server, uuid| {
                assert_eq!(SECRET.remove(store(server), uuid), Ok(Some(33)));
            });
            changes_until(&mut owner, &secret(None));

            set_level(game, 3, true);
            watched.extend(changes_until(&mut watcher, &level(3)));
            assert!(
                watched.iter().all(|(_, name, _)| name != "secret"),
                "the watcher was sent the owner's value: {watched:?}"
            );
            drop((owner, watcher));
            game.leave_server(None).unwrap();
        });
    });
}
