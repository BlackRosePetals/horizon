use super::*;
use horizon_client::mobs::Mob;

#[test]
#[ignore = "daily"]
fn dying_riding_edges_do_not_depend_on_unrelated_retained_objects() {
    for retained in [false, true] {
        for dying_vehicle in [false, true] {
            crate::game::native_entity_refs::tests::with_game(|game| {
                let kind = game.res.mob_types().get("minecraft:cow").unwrap().clone();
                let mut vehicle = Mob::new(161, kind.clone(), Vec3::ZERO, 0.0);
                let mut rider = Mob::new(162, kind.clone(), Vec3::ZERO, 0.0);
                rider.extra.mount = Some(161);
                if dying_vehicle {
                    vehicle.health = 0.0;
                } else {
                    rider.health = 0.0;
                }
                game.mobs.push(vehicle);
                game.mobs.push(rider);
                if retained {
                    game.persist.off_level.insert(
                        169,
                        crate::game::persist::OffLevel::Mob(Mob::new(169, kind, Vec3::ZERO, 0.0)),
                    );
                }
                game.sync_riders();
                assert_eq!(
                    game.mob_object(162).unwrap().extra.mount,
                    Some(161),
                    "retained={retained}, dying_vehicle={dying_vehicle}"
                );
            });
        }
    }
}

#[test]
#[ignore = "daily"]
fn first_rider_order_does_not_depend_on_unrelated_retained_objects() {
    for retained in [false, true] {
        crate::game::native_entity_refs::tests::with_game(|game| {
            let kind = game.res.mob_types().get("minecraft:cow").unwrap().clone();
            let mut vehicle = Mob::new(171, kind.clone(), Vec3::ZERO, 0.0);
            vehicle.extra.rider = Some(172);
            game.mobs.push(vehicle);
            for (id, order) in [(172, 1), (173, 0)] {
                let mut rider = Mob::new(id, kind.clone(), Vec3::ZERO, 0.0);
                rider.extra.mount = Some(171);
                rider.extra.vehicle_order = order;
                game.mobs.push(rider);
            }
            if retained {
                game.persist.off_level.insert(
                    179,
                    crate::game::persist::OffLevel::Mob(Mob::new(179, kind, Vec3::ZERO, 0.0)),
                );
            }
            game.sync_riders();
            assert_eq!(
                game.mob_object(171).unwrap().extra.rider,
                Some(173),
                "retained={retained}"
            );
        });
    }
}

/// A vehicle gone from the level lets its riders go where they sat
/// (`sync_riders`' plain path): a shulker centres on its block there, a
/// pig and a removed rider keep the raw seated point.
#[test]
#[ignore = "daily"]
fn a_shulker_whose_vehicle_is_gone_is_centred_where_it_sat() {
    crate::game::native_entity_refs::tests::with_game(|game| {
        let cow = game.res.mob_types().get("minecraft:cow").unwrap().clone();
        let mut vehicle = Mob::new(161, cow.clone(), Vec3::ZERO, 0.0);
        vehicle.removed = true;
        game.mobs.push(vehicle);
        let seated = Vec3::new(6.3, 64.4, 7.7);
        for (id, kind_id, removed) in [
            (162, "minecraft:shulker", false),
            (163, "minecraft:pig", false),
            (164, "minecraft:shulker", true),
        ] {
            let kind = game.res.mob_types().get(kind_id).unwrap().clone();
            let mut rider = Mob::new(id, kind, seated, 0.0);
            rider.extra.mount = Some(161);
            rider.extra.passenger = true;
            rider.removed = removed;
            game.mobs.push(rider);
        }
        game.sync_riders();
        let shulker = game.mob_object(162).unwrap();
        assert_eq!(shulker.position, Vec3::new(6.5, 64.0, 7.5));
        assert_eq!(shulker.previous, shulker.position);
        assert_eq!(shulker.extra.mount, None);
        let pig = game.mob_object(163).unwrap();
        assert_eq!(pig.position, seated);
        assert_eq!(pig.previous, seated);
        let gone = game.mob_object(164).unwrap();
        assert_eq!(gone.position, seated);
        assert_eq!(gone.extra.mount, None);
        assert!(!gone.extra.passenger);
    });
}

#[test]
#[ignore = "daily"]
fn content_seat_positioning_counts_retained_passengers() {
    crate::game::native_entity_refs::tests::with_game(|game| {
        let mut kind = game.res.mob_types().get("minecraft:cow").unwrap().clone();
        std::sync::Arc::make_mut(&mut kind).passenger_attachments =
            vec![[1.0, 2.0, 3.0], [-1.0, 4.0, 5.0]];
        game.mobs.push(Mob::new(
            101,
            kind.clone(),
            Vec3::new(10.0, 64.0, 20.0),
            0.0,
        ));
        let mut held = Mob::new(102, kind.clone(), Vec3::ZERO, 0.0);
        held.extra.mount = Some(101);
        held.extra.vehicle_order = 0;
        game.persist
            .off_level
            .insert(102, crate::game::persist::OffLevel::Mob(held));
        let mut resident = Mob::new(103, kind, Vec3::ZERO, 0.0);
        resident.extra.mount = Some(101);
        resident.extra.vehicle_order = 1;
        game.mobs.push(resident);
        game.position_riders();
        let position = game.mob_object(103).unwrap().position;
        assert_eq!(position.x, 9.0);
        assert_eq!(position.z, 25.0);
        assert_eq!(game.mob_object(102).unwrap().position, Vec3::ZERO);
    });
}

#[test]
#[ignore = "daily"]
fn dismounted_retained_multiseat_vehicle_snaps_each_frozen_passenger() {
    for name in ["minecraft:camel", "minecraft:happy_ghast"] {
        crate::game::native_entity_refs::tests::with_game(|game| {
            let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
            let kind = game.res.mob_types().get(name).unwrap().clone();
            let mut root = Mob::new(70, pig.clone(), Vec3::new(10.0, 200.0, 20.0), 0.0);
            root.removed = true;
            let mut vehicle = Mob::new(71, kind, root.position, 0.0);
            vehicle.extra.mount = Some(70);
            game.mobs.push(root);
            game.persist
                .off_level
                .insert(71, crate::game::persist::OffLevel::Mob(vehicle));
            // Camel.getPassengerAttachmentPoint: two Animals occupy z +0.7/-0.5.
            // EntityTypes.HAPPY_GHAST: front, left, back, right, all at y +4.
            let expected: &[(f64, f64)] = if name == "minecraft:camel" {
                &[(0.0, 0.7), (0.0, -0.5)]
            } else {
                &[(0.0, 1.7), (-1.7, 0.0), (0.0, -1.7), (1.7, 0.0)]
            };
            // Reverse storage order: seats follow vehicle_order, not resident order.
            for seat in (0..expected.len()).rev() {
                let id = 72 + seat as u32;
                let mut rider = Mob::new(id, pig.clone(), Vec3::ZERO, 0.0);
                rider.age = 19;
                rider.extra.mount = Some(71);
                rider.extra.vehicle_order = seat as i64;
                if name == "minecraft:happy_ghast" && seat == 2 {
                    game.persist
                        .off_level
                        .insert(id, crate::game::persist::OffLevel::Mob(rider));
                    let mut child = Mob::new(80, pig.clone(), Vec3::ZERO, 0.0);
                    child.extra.mount = Some(id);
                    child.age = 23;
                    game.mobs.push(child);
                } else {
                    game.mobs.push(rider);
                }
            }
            game.sync_riders();
            // The normal pass must not overwrite the one-time snap of frozen descendants.
            game.position_riders();
            let vehicle = game.mob_object(71).unwrap();
            assert_eq!(vehicle.extra.mount, None);
            for (seat, &(x, z)) in expected.iter().enumerate() {
                let rider = game.mob_object(72 + seat as u32).unwrap();
                assert!((rider.position.x - vehicle.position.x - x).abs() < 1e-6);
                assert!((rider.position.z - vehicle.position.z - z).abs() < 1e-6);
                assert_eq!(rider.previous, rider.position);
                assert_eq!(rider.age, 19);
                if name == "minecraft:happy_ghast" {
                    assert!((rider.position.y - vehicle.position.y - 4.0).abs() < 1e-6);
                }
            }
            if name == "minecraft:happy_ghast" {
                let parent = game.mob_object(74).unwrap();
                let child = game.mob_object(80).unwrap();
                assert_eq!(child.position.x, parent.position.x);
                assert_eq!(child.position.z, parent.position.z);
                assert!((child.position.y - parent.position.y - 0.86875).abs() < 1e-6);
                assert_eq!(child.age, 23);
            }
        });
    }
}

struct CountCanceledDismount(std::sync::Arc<std::sync::atomic::AtomicUsize>);
#[mod_api::__subscriptions]
impl mod_api::Hooks for CountCanceledDismount {
    fn entity_mount(
        &self,
        _: &mut dyn mod_api::ServerHost,
        _: &mut mod_api::EntityMountEvent<'_>,
    ) -> mod_api::Flow {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        mod_api::Flow::Cancel
    }
}

#[test]
#[ignore = "daily"]
fn destroyed_resident_vehicles_keep_canceled_rejected_edges() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for cart in [false, true] {
        let cancel = Arc::new(AtomicUsize::new(0));
        let mods: mod_api::Mods = vec![mod_api::ModEntry::new(
            "toggle_dismount",
            Box::new(CountCanceledDismount(cancel.clone())),
        )]
        .into();
        mod_platform::testing::with_mods(mods, || {
            crate::game::native_entity_refs::tests::with_game(|game| {
                game.options.dedicated = Some(Vec::new());
                let at = Vec3::new(10.0, 200.0, 20.0);
                if cart {
                    game.carts.push(super::super::minecarts::Minecart::new(
                        71,
                        super::super::minecarts::CartKind::Rideable,
                        at,
                    ));
                } else {
                    game.boats
                        .push(super::super::boats::Boat::new(71, "oak".into(), at, 0.0));
                }
                let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
                let mut rider = Mob::new(72, pig.clone(), Vec3::new(5.0, 190.0, 6.0), 0.0);
                rider.extra.mount = Some(71);
                game.persist
                    .off_level
                    .insert(72, super::super::persist::OffLevel::Mob(rider));
                let mut child = Mob::new(73, pig, Vec3::ZERO, 0.0);
                child.extra.mount = Some(72);
                child.age = 19;
                game.mobs.push(child);
                if cart {
                    game.hurt_cart(
                        0,
                        5.0,
                        true,
                        false,
                        crate::game::minecarts::CartHit::default(),
                    );
                } else {
                    assert!(game.hurt_boat(0, 5.0, true));
                }
                assert_eq!(cancel.load(Ordering::Relaxed), 1);
                game.sync_riders();
                let rider = game.mob_object(72).unwrap();
                assert_eq!(rider.extra.mount, Some(71));
                assert_eq!(rider.position, Vec3::new(5.0, 190.0, 6.0));
                let child = game.mob_object(73).unwrap();
                assert_eq!(child.position, Vec3::ZERO);
                assert_eq!(child.age, 19);
                game.prune_entity_memory();
                assert!(game.persist.removed_vehicles.contains_key(&71));
                assert!(game.persist.off_level.contains_key(&72));
                assert!(game.mobs.iter().any(|m| m.id == 73));
                assert!(!game.mobs.iter().any(|m| m.id == 72));
                assert_eq!(cancel.load(Ordering::Relaxed), 1);
            });
        });
    }
}

struct CancelDismount;
#[mod_api::__subscriptions]
impl mod_api::Hooks for CancelDismount {
    fn entity_mount(
        &self,
        _: &mut dyn mod_api::ServerHost,
        event: &mut mod_api::EntityMountEvent<'_>,
    ) -> mod_api::Flow {
        assert!(!event.mounting);
        mod_api::Flow::Cancel
    }
}

#[test]
#[ignore = "daily"]
fn invalid_retained_mount_uses_cancellable_dismount() {
    for cancel in [false, true] {
        let mods: mod_api::Mods = if cancel {
            vec![mod_api::ModEntry::new(
                "cancel_dismount",
                Box::new(CancelDismount),
            )]
            .into()
        } else {
            Vec::new().into()
        };
        mod_platform::testing::with_mods(mods, || {
            crate::game::native_entity_refs::tests::with_game(|game| {
                game.options.dedicated = Some(Vec::new());
                let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
                let mut root = Mob::new(71, pig.clone(), Vec3::new(1.0, 200.0, 0.5), 0.0);
                root.removed = true;
                root.extra.rider = Some(72);
                let mut rider = Mob::new(72, pig.clone(), Vec3::new(1.0, 190.0, 0.5), 0.0);
                rider.extra.mount = Some(71);
                rider.extra.passenger = true;
                let mut child = Mob::new(73, pig, rider.position, 0.0);
                child.extra.mount = Some(72);
                child.age = 19;
                game.mobs.push(child);
                game.mobs.push(root);
                game.persist
                    .off_level
                    .insert(72, crate::game::persist::OffLevel::Mob(rider));
                game.sync_riders();
                let rider = game.mob_object(72).unwrap();
                if cancel {
                    assert_eq!(rider.extra.mount, Some(71));
                    assert!(rider.extra.passenger);
                    assert_eq!(rider.position.y, 190.0);
                    assert_eq!(game.mob_object(71).unwrap().extra.rider, Some(72));
                    assert_eq!(game.mob_object(73).unwrap().position.y, 190.0);
                } else {
                    assert_eq!(rider.extra.mount, None);
                    assert!(!rider.extra.passenger);
                    assert_eq!(
                        rider.extra.boarding_cooldown,
                        super::super::boat_passengers::BOARDING_COOLDOWN
                    );
                    assert_eq!(rider.position.y, 200.0);
                    assert_eq!(game.mob_object(71).unwrap().extra.rider, None);
                    assert!(game.mob_object(73).unwrap().position.y > 200.0);
                }
                let child = game.mob_object(73).unwrap();
                assert_eq!(child.age, 19);
                assert_eq!(child.extra.mount, Some(72));
            });
        });
    }
}

#[test]
#[ignore = "daily"]
fn dying_objects_keep_passenger_links_until_removal() {
    crate::game::native_entity_refs::tests::with_game(|game| {
        let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
        let mut root = Mob::new(71, pig.clone(), Vec3::new(1.0, 200.0, 0.5), 0.0);
        root.health = 0.0;
        let mut parent = Mob::new(72, pig.clone(), root.position, 0.0);
        parent.extra.mount = Some(71);
        let mut child = Mob::new(73, pig, root.position, 0.0);
        child.extra.mount = Some(72);
        game.mobs.push(root);
        game.mobs.push(child);
        game.persist
            .off_level
            .insert(72, crate::game::persist::OffLevel::Mob(parent));
        for dying_passenger in [false, true] {
            if dying_passenger {
                game.mob_object_mut(72).unwrap().health = 0.0;
            }
            game.sync_riders();
            assert_eq!(game.mob_object(72).unwrap().extra.mount, Some(71));
            assert_eq!(game.mob_object(71).unwrap().extra.rider, Some(72));
            assert_eq!(game.mob_object(73).unwrap().extra.mount, Some(72));
            assert_eq!(game.mob_object(72).unwrap().extra.rider, Some(73));
            assert_eq!(game.mob_object(73).unwrap().position.y, 200.0);
        }
    });
}

#[test]
#[ignore = "daily"]
fn synchronization_preserves_retained_controller_and_frozen_descendant() {
    crate::game::native_entity_refs::tests::with_game(|game| {
        let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
        let mut root = Mob::new(71, pig.clone(), Vec3::new(1.0, 80.0, 0.5), 0.0);
        root.extra.rider = Some(72);
        let mut parent = Mob::new(72, pig.clone(), root.position, 0.0);
        parent.extra.mount = Some(71);
        parent.extra.rider = Some(73);
        let mut child = Mob::new(73, pig, Vec3::new(7.0, 90.0, 4.0), 0.0);
        child.extra.mount = Some(72);
        child.extra.passenger = true;
        child.extra.boarding_cooldown = 12;
        let before = child.position;
        game.mobs.push(root);
        game.mobs.push(child);
        game.persist
            .off_level
            .insert(72, crate::game::persist::OffLevel::Mob(parent));
        game.sync_riders();
        assert_eq!(game.mob_object(71).unwrap().extra.rider, Some(72));
        assert_eq!(game.mob_object(72).unwrap().extra.rider, Some(73));
        let child = game.mob_object(73).unwrap();
        assert_eq!(child.extra.mount, Some(72));
        assert!(child.extra.passenger);
        assert_eq!(child.extra.boarding_cooldown, 12);
        assert_eq!(child.position, before);
    });
}
