//! `Mob.doHurtTarget`'s `if (wasHurt)`: a held weapon's Knockback push, the
//! attacker's slowdown (`LivingEntity.causeExtraKnockback`) and Fire Aspect's
//! ignite (`EnchantmentHelper.doPostAttackEffects`) follow only a blow that
//! `hurtServer` accepted.
use crate::game::*;
use horizon_client::mobs::{Who, ai::do_hurt_target, gear, goals::Cx};

/// One zombie blow at the player with an iron sword carrying Fire Aspect II
/// and Knockback II; `landed` false puts the player inside the hurt cooldown,
/// where `hurtServer` refuses the blow. Returns the player's fire ticks and
/// horizontal velocity, and the zombie's horizontal velocity, afterwards.
fn blow(landed: bool) -> (i32, [f64; 2], [f64; 2]) {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    g.player = Some(PlayerMotion::new(g.motion, Vec3::new(0.5, 64.0, 0.5)).unwrap());
    let p = g.player.as_mut().unwrap();
    p.entity_id = 77;
    if !landed {
        p.health.hurt.cooldown = 20;
        p.health.hurt.last_hurt = 100.0;
    }
    let type_ = g.res.mob_types().get("minecraft:zombie").unwrap().clone();
    // Facing south (yaw 0) from the east: the Knockback push goes along +z,
    // while `hurtServer`'s own push goes along -x, away from the zombie.
    let mut m = Mob::new(41, type_, Vec3::new(2.5, 64.0, 0.5), 0.0);
    m.extra
        .set_main_hand(Some(Arc::from("minecraft:iron_sword")));
    gear::set(
        &mut m,
        gear::MAIN,
        vec![
            (Arc::from("minecraft:fire_aspect"), 2),
            (Arc::from("minecraft:knockback"), 2),
        ],
    );
    m.velocity = Vec3::new(0.5, 0.0, 0.5);
    g.mobs.push(m);
    let mut mobs = std::mem::take(&mut g.mobs);
    let mut test_level = horizon_client::health::TestLevel::new(0);
    let mut level = test_level.level();
    let mut events = Vec::new();
    {
        let w = g.mob_world_base(&[]);
        let mut cx = Cx {
            w: &w,
            level: &mut level,
            events: &mut events,
        };
        do_hurt_target(&mut mobs[0], Who::Player, &mut cx);
    }
    g.mobs = mobs;
    g.handle_mob_events(events).unwrap();
    let p = g.player.as_ref().unwrap();
    let z = &g.mobs[0];
    assert_eq!(z.last_hurt_mob, landed.then_some((77, 0)));
    (
        p.fire_ticks,
        [p.velocity.x, p.velocity.z],
        [z.velocity.x, z.velocity.z],
    )
}

/// A blow that landed burns the player for 4 * 2 s (`fire_aspect.json`),
/// pushes it 2 / 2 = 1.0 along the zombie's facing (`LivingEntity.knockback`
/// from a standstill: `0 / 2 - (-1.0)`) and slows the zombie to 0.6. A blow
/// the hurt cooldown refused does none of it: the player keeps its starting
/// fire ticks (-20) and stands still, and the zombie keeps its speed.
#[test]
#[ignore = "daily"]
fn a_mobs_fire_aspect_and_knockback_follow_only_a_blow_that_landed() {
    let (fire, player, zombie) = blow(true);
    assert_eq!(fire, 160, "Fire Aspect II lights a blow that landed");
    assert_eq!(
        player[1], 1.0,
        "Knockback II pushes along the zombie's facing"
    );
    assert_eq!(zombie, [0.5 * 0.6, 0.5 * 0.6], "the attacker slows");
    assert_eq!(
        blow(false),
        (-20, [0.0, 0.0], [0.5, 0.5]),
        "a refused blow neither burns, pushes nor slows"
    );
}

/// One zombie blow at a mob victim (`Mob.doHurtTarget` through the game):
/// `setup` arms the zombie (id 41), the victim (id 42, `victim_kind`, health
/// 100) stands by. Returns the victim's remaining health, the base damage
/// `gear::attack_damage` reads for the zombie, and the zombie afterwards.
fn mob_blow(victim_kind: &str, setup: impl FnOnce(&mut Mob)) -> (f32, f32, Mob) {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    let zombie = g.res.mob_types().get("minecraft:zombie").unwrap().clone();
    let mut attacker = Mob::new(41, zombie, Vec3::new(2.5, 64.0, 0.5), 0.0);
    setup(&mut attacker);
    let base = gear::attack_damage(&attacker, Some(g.res.items()));
    let victim_type = g.res.mob_types().get(victim_kind).unwrap().clone();
    let mut victim = Mob::new(42, victim_type, Vec3::new(2.5, 64.0, 1.5), 0.0);
    victim.health = 100.0;
    // No armour of its own: the blow's whole amount lands, so the health
    // left reads the damage the weapon dealt.
    horizon_client::mobs::finalize::set_base(
        &mut victim,
        horizon_client::mobs::finalize::Attr::Armor,
        0.0,
    );
    g.mobs.push(attacker);
    g.mobs.push(victim);
    let mut mobs = std::mem::take(&mut g.mobs);
    let mut test_level = horizon_client::health::TestLevel::new(0);
    let mut level = test_level.level();
    let mut events = Vec::new();
    {
        let w = g.mob_world_base(&[]);
        let mut cx = Cx {
            w: &w,
            level: &mut level,
            events: &mut events,
        };
        do_hurt_target(&mut mobs[0], Who::Mob(42), &mut cx);
    }
    g.mobs = mobs;
    g.handle_mob_events(events).unwrap();
    (g.mobs[1].health, base, g.mobs[0].clone())
}

/// A falling zombie's mace blow is a smash: the tiers by fall distance
/// (2 blocks: 4 each = 8) plus Density II's block bonus for the fall
/// (1.0 a block x 2 = 2) ride on the base damage, the fall stops at the
/// hit (`MaceItem.hurtEnemy`, velocity y 0.01) and its fall damage is
/// waived. Constants are vanilla's (`MaceItem` tiers, `density.json`).
#[test]
#[ignore = "daily"]
fn a_falling_mobs_mace_smash_carries_density_and_stops_its_fall() {
    let (health, base, attacker) = mob_blow("minecraft:cow", |m| {
        m.extra.set_main_hand(Some(Arc::from("minecraft:mace")));
        gear::set(m, gear::MAIN, vec![(Arc::from("minecraft:density"), 2)]);
        m.fall_distance = 2.0;
        m.velocity = Vec3::new(0.0, -0.5, 0.0);
    });
    assert_eq!(health, 100.0 - base - 8.0 - 2.0, "smash tiers plus Density");
    assert_eq!(attacker.velocity.y, f64::from(0.01f32), "the fall stops");
    assert_eq!(
        attacker.impulse_impact_pos,
        Some(Vec3::new(2.5, 64.0, 0.5)),
        "the waiver is recorded at the blow, impact at the attacker"
    );
    assert_eq!(
        attacker.impulse_grace_time, 40,
        "with vanilla's 40-tick grace"
    );
}

/// The smash reads the fall the blow was struck at, not the fall at event
/// delivery: the zombie falls 2 blocks and hits, then lands during this
/// tick's travel, resetting its fall to 0 before the game reads the blow.
/// The tiers (8) and Density II's bonus (2) still ride on the base damage,
/// as `MaceItem.getAttackDamageBonus` computed them at the hit.
#[test]
#[ignore = "daily"]
fn a_mace_smash_uses_the_fall_the_blow_was_struck_at() {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    let zombie = g.res.mob_types().get("minecraft:zombie").unwrap().clone();
    let mut attacker = Mob::new(41, zombie, Vec3::new(2.5, 64.0, 0.5), 0.0);
    attacker
        .extra
        .set_main_hand(Some(Arc::from("minecraft:mace")));
    gear::set(
        &mut attacker,
        gear::MAIN,
        vec![(Arc::from("minecraft:density"), 2)],
    );
    attacker.fall_distance = 2.0;
    attacker.velocity = Vec3::new(0.0, -0.5, 0.0);
    let base = gear::attack_damage(&attacker, Some(g.res.items()));
    let cow = g.res.mob_types().get("minecraft:cow").unwrap().clone();
    let mut victim = Mob::new(42, cow, Vec3::new(2.5, 64.0, 1.5), 0.0);
    victim.health = 100.0;
    horizon_client::mobs::finalize::set_base(
        &mut victim,
        horizon_client::mobs::finalize::Attr::Armor,
        0.0,
    );
    g.mobs.push(attacker);
    g.mobs.push(victim);
    let mut mobs = std::mem::take(&mut g.mobs);
    let mut test_level = horizon_client::health::TestLevel::new(0);
    let mut level = test_level.level();
    let mut events = Vec::new();
    {
        let w = g.mob_world_base(&[]);
        let mut cx = Cx {
            w: &w,
            level: &mut level,
            events: &mut events,
        };
        do_hurt_target(&mut mobs[0], Who::Mob(42), &mut cx);
    }
    // The landing this tick's travel brings resets the fall before the
    // events are delivered.
    mobs[0].fall_distance = 0.0;
    g.mobs = mobs;
    g.handle_mob_events(events).unwrap();
    assert_eq!(
        g.mobs[1].health,
        100.0 - base - 8.0 - 2.0,
        "smash tiers plus Density from the blow-time fall"
    );
}

/// One falling zombie's mace blow at a player inside the hurt cooldown,
/// where `hurtServer` refuses it; `prev` is the impulse context standing
/// before the blow. Returns the zombie afterwards.
fn rejected_mace_blow(prev: Option<(Vec3, i32)>) -> Mob {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    g.player = Some(PlayerMotion::new(g.motion, Vec3::new(0.5, 64.0, 0.5)).unwrap());
    let p = g.player.as_mut().unwrap();
    p.entity_id = 77;
    p.health.hurt.cooldown = 20;
    p.health.hurt.last_hurt = 100.0;
    let type_ = g.res.mob_types().get("minecraft:zombie").unwrap().clone();
    let mut m = Mob::new(41, type_, Vec3::new(2.5, 64.0, 0.5), 0.0);
    m.extra.set_main_hand(Some(Arc::from("minecraft:mace")));
    m.fall_distance = 2.0;
    m.velocity = Vec3::new(0.0, -0.5, 0.0);
    if let Some((impact, grace)) = prev {
        m.impulse_impact_pos = Some(impact);
        m.impulse_grace_time = grace;
    }
    g.mobs.push(m);
    let mut mobs = std::mem::take(&mut g.mobs);
    let mut test_level = horizon_client::health::TestLevel::new(0);
    let mut level = test_level.level();
    let mut events = Vec::new();
    {
        let w = g.mob_world_base(&[]);
        let mut cx = Cx {
            w: &w,
            level: &mut level,
            events: &mut events,
        };
        do_hurt_target(&mut mobs[0], Who::Player, &mut cx);
    }
    g.mobs = mobs;
    g.handle_mob_events(events).unwrap();
    g.mobs[0].clone()
}

/// A mace blow the hurt cooldown refused never ran `MaceItem.hurtEnemy`:
/// the fall stop the tick applied at blow time comes back (the -0.5 fall
/// speed is restored), and an impulse context the blow reused — here one
/// struck below the attacker, which `calculateImpactPosition` keeps, with
/// 7 grace ticks left — stands exactly as it stood, not cleared and not
/// refreshed to 40. With no earlier context, none stands afterwards.
#[test]
#[ignore = "daily"]
fn a_rejected_mace_blow_restores_the_fall_and_the_earlier_impulse_context() {
    let earlier = Vec3::new(2.5, 60.0, 0.5);
    let attacker = rejected_mace_blow(Some((earlier, 7)));
    assert_eq!(
        attacker.velocity.y, -0.5,
        "a refused blow does not stop the fall"
    );
    assert_eq!(
        attacker.impulse_impact_pos,
        Some(earlier),
        "the earlier impulse context survives the refused blow"
    );
    assert_eq!(attacker.impulse_grace_time, 7, "and keeps its own grace");
    let attacker = rejected_mace_blow(None);
    assert_eq!(attacker.velocity.y, -0.5);
    assert_eq!(
        attacker.impulse_impact_pos, None,
        "a refused blow leaves no waiver behind"
    );
    assert_eq!(attacker.impulse_grace_time, 0);
}

/// The generic damage runner, not a hard-coded three: Smite II on the
/// zombie's sword adds its 2.5 a level against an undead victim and
/// nothing against a cow, both read from the enchantment definition's
/// `entity_properties` requirement in the game.
#[test]
#[ignore = "daily"]
fn smite_runs_through_the_registry_for_a_mobs_blow() {
    let arm = |m: &mut Mob| {
        m.extra
            .set_main_hand(Some(Arc::from("minecraft:iron_sword")));
        gear::set(m, gear::MAIN, vec![(Arc::from("minecraft:smite"), 2)]);
    };
    let (undead, base, _) = mob_blow("minecraft:zombie", arm);
    assert_eq!(undead, 100.0 - base - 5.0, "Smite II vs the undead");
    let (cow, base, _) = mob_blow("minecraft:cow", arm);
    assert_eq!(cow, 100.0 - base, "no Smite bonus vs a cow");
}

/// `Mob.doHurtTarget`'s last step is unconditional: a zombie holding a
/// Lunge spear dashes along its look after the blow (0.458 a level along
/// +z facing south, `lunge.json`), landed or not.
#[test]
#[ignore = "daily"]
fn a_mobs_lunge_spear_dashes_after_its_blow() {
    let arm = |m: &mut Mob| {
        m.extra
            .set_main_hand(Some(Arc::from("minecraft:iron_spear")));
        gear::set(m, gear::MAIN, vec![(Arc::from("minecraft:lunge"), 1)]);
    };
    let (_, _, attacker) = mob_blow("minecraft:cow", arm);
    assert!(
        (attacker.velocity.z - 0.458).abs() < 1e-6,
        "Lunge I dashes 0.458 along the look, got {}",
        attacker.velocity.z
    );
    assert!(attacker.velocity.x.abs() < 1e-9);
}

/// `postPiercingAttack` is unconditional on the blow landing: a Lunge
/// spear still dashes the mob after a blow the player's hurt cooldown
/// refused (0.458 a level along +z facing south, `lunge.json`).
#[test]
#[ignore = "daily"]
fn a_mobs_lunge_spear_dashes_even_after_a_refused_blow() {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    g.player = Some(PlayerMotion::new(g.motion, Vec3::new(0.5, 64.0, 0.5)).unwrap());
    let p = g.player.as_mut().unwrap();
    p.entity_id = 77;
    p.health.hurt.cooldown = 20;
    p.health.hurt.last_hurt = 100.0;
    let type_ = g.res.mob_types().get("minecraft:zombie").unwrap().clone();
    let mut m = Mob::new(41, type_, Vec3::new(2.5, 64.0, 0.5), 0.0);
    m.extra
        .set_main_hand(Some(Arc::from("minecraft:iron_spear")));
    gear::set(&mut m, gear::MAIN, vec![(Arc::from("minecraft:lunge"), 1)]);
    g.mobs.push(m);
    let mut mobs = std::mem::take(&mut g.mobs);
    let mut test_level = horizon_client::health::TestLevel::new(0);
    let mut level = test_level.level();
    let mut events = Vec::new();
    {
        let w = g.mob_world_base(&[]);
        let mut cx = Cx {
            w: &w,
            level: &mut level,
            events: &mut events,
        };
        do_hurt_target(&mut mobs[0], Who::Player, &mut cx);
    }
    g.mobs = mobs;
    g.handle_mob_events(events).unwrap();
    let attacker = &g.mobs[0];
    assert!(
        (attacker.velocity.z - 0.458).abs() < 1e-6,
        "Lunge I dashes after a refused blow too, got {}",
        attacker.velocity.z
    );
    assert!(attacker.velocity.x.abs() < 1e-9);
}

/// `MaceItem.knockback`'s predicate spares a tamable owned by the target
/// itself (`isOwnedBy(target)`): a struck player's own wolf stands. Any other
/// wolf is pushed, one that shares a struck mob's owner included.
#[test]
#[ignore = "daily"]
fn a_smash_spares_only_the_struck_players_own_wolf() {
    let mut resources = None;
    let mut g = crate::game::game_tests::tests::server_game(&mut resources);
    g.options.dedicated = Some(Vec::new());
    g.world = World::new(g.res.facts().air, 1);
    g.player = Some(PlayerMotion::new(g.motion, Vec3::new(2.5, 64.0, 1.5)).unwrap());
    g.level.player_uuid = Some([1, 2, 3, 4]);
    let mob = |id: u32, kind: &str, x: f64, owner| {
        let kind = g.res.mob_types().get(kind).unwrap().clone();
        let mut m = Mob::new(id, kind, Vec3::new(x, 64.0, 1.5), 0.0);
        m.extra.owner = Some(owner);
        m.extra.tame = true;
        m
    };
    let mut attacker = mob(41, "minecraft:zombie", 1.5, [9; 4]);
    attacker
        .extra
        .set_main_hand(Some(Arc::from("minecraft:mace")));
    let victim = mob(42, "minecraft:cow", 2.5, [1, 2, 3, 4]);
    let players_wolf = mob(43, "minecraft:wolf", 3.5, [1, 2, 3, 4]);
    let attackers_wolf = mob(44, "minecraft:wolf", 3.5, [9; 4]);
    g.mobs
        .extend([attacker, victim, players_wolf, attackers_wolf]);
    g.mob_mace_hurt_enemy(41, Who::Player, 2.0);
    assert_eq!(g.mobs[2].velocity.y, 0.0, "the player's own wolf is spared");
    assert!((g.mobs[3].velocity.y - 0.7).abs() < 1e-6);
    g.mob_mace_hurt_enemy(41, Who::Mob(42), 2.0);
    assert!(
        (g.mobs[2].velocity.y - 0.7).abs() < 1e-6,
        "a struck mob owns no wolf, got {}",
        g.mobs[2].velocity.y
    );
}
