//! `ThrownSplashPotion.applySplash` branches on
//! `MobEffect.isInstantaneous`: an instantaneous effect applies once
//! instead of landing as a timed effect, on a mob exactly as on a player.
use super::*;
use crate::game::game_tests::tests::server_game;

/// A stack with `custom_effects` of `(effect, duration, amplifier)`, as
/// `PotionContents.customEffects`.
fn with_custom_effects(mut stack: ItemStack, effects: &[(&str, i32, i32)]) -> ItemStack {
    let list = effects
        .iter()
        .map(|(id, duration, amp)| {
            Tag::compound([
                ("id", Tag::String(format!("minecraft:{id}").as_str().into())),
                ("duration", Tag::Int(*duration)),
                ("amplifier", Tag::Int(*amp)),
            ])
        })
        .collect();
    stack
        .data_mut()
        .potion_extra
        .push(("custom_effects".into(), Tag::List(list)));
    stack
}

/// A splash carrying saturation beside speed: the cow at the splash centre
/// takes the speed as a timed effect, but saturation — instantaneous in
/// vanilla, and a no-op on anything that is not a player — never lands on
/// it as one either.
#[test]
#[ignore = "daily"]
fn a_mob_splash_applies_instantaneous_effects_once_not_timed() {
    let mut resources = None;
    let mut game = server_game(&mut resources);
    game.options.player_name = Some("InstantSplash".into());
    game.build_registries();
    game.set_allow_commands(true);
    let at = Vec3::new(0.5, 64.0, 0.5);
    let ty = game.res.mob_types().get("minecraft:cow").unwrap().clone();
    game.mobs.push(Mob::new(7, ty, at, 0.0));
    let stack = with_custom_effects(
        ItemStack::new("minecraft:splash_potion", 1),
        &[("saturation", 600, 0), ("speed", 600, 0)],
    );
    game.splash(
        &stack,
        at,
        None,
        None,
        0,
        &PotionOwner::default(),
        true,
        Vec3::ZERO,
    );
    let cow = &game.mobs[0];
    assert!(
        cow.has_effect("minecraft:speed"),
        "the timed effect reached the mob at the centre"
    );
    assert!(
        !cow.has_effect("minecraft:saturation"),
        "an instantaneous effect must not land on a mob as a timed effect"
    );
}

/// `HealOrHarmMobEffect.applyInstantaneousEffect` shifts by the amplifier as Java
/// does, by its low five bits: a data pack's or a mod's amplifier 32 hurts and
/// heals as amplifier 0.
#[test]
#[ignore = "daily"]
fn a_splash_masks_the_shift_of_a_large_amplifier() {
    let mut resources = None;
    let mut game = server_game(&mut resources);
    game.options.player_name = Some("MaskedSplash".into());
    game.build_registries();
    let at = Vec3::new(0.5, 64.0, 0.5);
    let ty = game.res.mob_types().get("minecraft:cow").unwrap().clone();
    game.mobs.push(Mob::new(7, ty, at, 0.0));
    assert_eq!(game.mobs[0].health, 10.0);
    // 6 off a cow's 10, then 4 back.
    for (effect, health) in [("instant_damage", 4.0), ("instant_health", 8.0)] {
        let stack = with_custom_effects(
            ItemStack::new("minecraft:splash_potion", 1),
            &[(effect, 1, 32)],
        );
        game.splash(
            &stack,
            at,
            None,
            None,
            0,
            &PotionOwner::default(),
            true,
            Vec3::ZERO,
        );
        assert_eq!(game.mobs[0].health, health, "{effect}");
    }
}
