use super::*;
#[test]
fn trap_horse_scatter_draws_two_triangles_from_original_horse_random() {
    let mut horse_random = LegacyRandom::new(0x5DEECE66D);
    let mut expected = horse_random.clone();
    for _ in 0..3 {
        let (dx, dz) = trap_horse_scatter(&mut horse_random);
        assert_eq!(dx, expected.triangle(0.0, 1.1485));
        assert_eq!(dz, expected.triangle(0.0, 1.1485));
    }
    assert_eq!(horse_random.next_long(), expected.next_long());
}

/// `SkeletonTrapGoal.tick`: springing a skeleton trap draws the three
/// additional horses' horizontal velocity scatter from the original trap
/// horse's own `random` after each rider is created.
#[test]
#[ignore = "daily"]
fn spring_skeleton_trap_draws_scatter_from_trap_horse_after_each_rider() {
    use horizon_client::chunk::Chunk;
    use std::sync::Arc;

    let mut resources = None;
    let mut game = super::super::game_tests::tests::server_game(&mut resources);
    // Mounting resolves epoch-scoped resident handles, just as in an open world.
    game.native_lifecycle
        .begin_open(super::super::native_lifecycle::Authority::IntegratedServer);
    game.world
        .chunks
        .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
    let at = [8.5, 64.0, 8.5];
    let trap_id = game
        .spawn_mob_raw("minecraft:skeleton_horse", at, false)
        .unwrap();
    let mut expected_horse_rng = LegacyRandom::new(777);
    if let Some(horse) = game.mobs.iter_mut().find(|m| m.id == trap_id) {
        horse.extra.trap = true;
        horse.random = horizon_core::random::EntityRandom::own(expected_horse_rng.clone());
    }
    game.spring_skeleton_trap(trap_id);

    let expected_pushes: Vec<(f64, f64)> = (0..3)
        .map(|_| trap_horse_scatter(&mut expected_horse_rng))
        .collect();
    let horse = game.mobs.iter_mut().find(|m| m.id == trap_id).unwrap();
    assert!(!horse.extra.trap);
    assert_eq!(horse.random.next_long(), expected_horse_rng.next_long());

    let extra_horses: Vec<&horizon_client::mobs::Mob> = game
        .mobs
        .iter()
        .filter(|m| m.species() == Species::SkeletonHorse && m.id != trap_id)
        .collect();
    assert_eq!(extra_horses.len(), 3);
    for (h, (dx, dz)) in extra_horses.iter().zip(expected_pushes) {
        assert_eq!((h.velocity.x, h.velocity.z), (dx, dz));
        assert!(h.extra.rider.is_some());
    }
}

/// `SkeletonTrapGoal.createSkeleton` calls `setInvulnerableTime(60)` on
/// each rider skeleton (and on each of the three extra horses): the
/// entity-level window `isInvulnerable` reads, not the hurt cooldown
/// beside it, which the base tick then counts down
/// (`invulnerable_time_tests` covers the countdown and the refusal).
#[test]
#[ignore = "daily"]
fn spring_skeleton_trap_makes_its_skeletons_invulnerable_for_sixty_ticks() {
    use horizon_client::chunk::Chunk;
    use std::sync::Arc;

    let mut resources = None;
    let mut game = super::super::game_tests::tests::server_game(&mut resources);
    game.native_lifecycle
        .begin_open(super::super::native_lifecycle::Authority::IntegratedServer);
    game.world
        .chunks
        .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
    let trap_id = game
        .spawn_mob_raw("minecraft:skeleton_horse", [8.5, 64.0, 8.5], false)
        .unwrap();
    if let Some(horse) = game.mobs.iter_mut().find(|m| m.id == trap_id) {
        horse.extra.trap = true;
    }
    game.spring_skeleton_trap(trap_id);

    let skeletons: Vec<&horizon_client::mobs::Mob> = game
        .mobs
        .iter()
        .filter(|m| m.species() == Species::Skeleton)
        .collect();
    assert_eq!(skeletons.len(), 4, "one rider per horse");
    for s in &skeletons {
        assert_eq!(s.invulnerable_time, 60, "setInvulnerableTime(60)");
        assert_eq!(s.invulnerable, 0, "not the hurt cooldown");
        assert!(s.is_invulnerable());
    }
    let extra_horses: Vec<&horizon_client::mobs::Mob> = game
        .mobs
        .iter()
        .filter(|m| m.species() == Species::SkeletonHorse && m.id != trap_id)
        .collect();
    assert_eq!(extra_horses.len(), 3);
    for h in &extra_horses {
        assert_eq!(h.invulnerable_time, 60);
        assert!(h.is_invulnerable());
    }
}

/// `EnchantmentsByCostWithDifficulty.enchant` reads the stack the mob
/// holds: an empty slot draws nothing from the world's random.
#[test]
#[ignore = "daily"]
fn enchant_item_on_an_empty_slot_draws_nothing() {
    let mut resources = None;
    let mut game = super::super::game_tests::tests::server_game(&mut resources);
    let id = game
        .spawn_mob_raw("minecraft:skeleton_horse", [8.5, 64.0, 8.5], false)
        .unwrap();
    let seeded =
        || horizon_core::random::LevelRandom::for_level(horizon_core::random::LegacyRandom::new(5));
    game.world.random = seeded();
    game.enchant_item(id, horizon_client::mobs::finalize::MAINHAND, 0.5);
    assert_eq!(game.world.random.next_long(), seeded().next_long());
}
