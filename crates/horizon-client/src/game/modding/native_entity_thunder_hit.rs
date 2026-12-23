//! `EntityRef::thunder_hit`: `Entity.thunderHit` for one entity with a
//! synthetic visual-only bolt, without spawning a bolt or hitting a box.
use super::{Game, commands::Target, minecarts::CartHit};
use horizon_client::health::HurtSource;
use horizon_core::nbt::Tag;
use mod_api::EntityRef;

impl Game<'_> {
    pub(super) fn entity_thunder_hit(&mut self, entity: EntityRef, burn: bool) -> Option<bool> {
        let target = self.native_entity_target(entity)?;
        match target {
            Target::Player | Target::Guest(_) => {
                let bolt = self.take_entity_id();
                self.for_player(target, |game| {
                    if !game.lightning_may_strike(game.own_entity_id() as u32, bolt) {
                        return Some(false);
                    }
                    let before = game.player.as_ref()?.fire_ticks;
                    if let Some(p) = game.player.as_mut() {
                        p.fire_ticks += 1;
                        if p.fire_ticks == 0
                            && let Err(error) = p.ignite_for_ticks(160)
                        {
                            game.error = Some(error.into());
                        }
                    }
                    game.with_attack(horizon_client::health::NO_ATTACK.clone(), |game| {
                        game.hurt_player_by("minecraft:lightning_bolt", 5.0);
                    });
                    if !burn && let Some(p) = game.player.as_mut() {
                        p.fire_ticks = before;
                    }
                    Some(true)
                })
                .flatten()
            }
            Target::Mob(id) => {
                let at = self.target_position(target)?;
                let bolt = self.take_entity_id();
                let mut converted = Vec::new();
                let mut powered = Vec::new();
                let allowed =
                    self.thunder_hit_mob(id, bolt, at, &mut converted, &mut powered, burn)?;
                for entity in powered {
                    self.native_creeper_power(entity, at);
                }
                Some(allowed)
            }
            Target::Item(id) => {
                let at = self.target_position(target)?;
                let bolt = self.take_entity_id();
                if !self.lightning_may_strike(id, bolt) {
                    return Some(false);
                }
                let index = self.dropped.iter().position(|item| item.id == id)?;
                let before = self.dropped[index].fire_ticks;
                self.dropped[index].fire_ticks += 1;
                if self.dropped[index].fire_ticks == 0 {
                    self.dropped[index].fire_ticks = 160;
                }
                self.hurt_item_entity(
                    id,
                    5.0,
                    "minecraft:lightning_bolt",
                    Some(Target::Other(bolt)),
                    None,
                    Some(at),
                );
                if !burn && let Some(item) = self.dropped.iter_mut().find(|item| item.id == id) {
                    item.fire_ticks = before;
                }
                Some(true)
            }
            Target::Boat(id) => {
                let at = self.target_position(target)?;
                let bolt = self.take_entity_id();
                if !self.lightning_may_strike(id, bolt) {
                    return Some(false);
                }
                let index = self.boats.iter().position(|b| b.id == id)?;
                let before = self.boats[index].fire_ticks;
                self.boats.update(index, |b| {
                    b.fire_ticks += 1;
                    if b.fire_ticks == 0 {
                        b.fire_ticks = 160;
                    }
                });
                let source = HurtSource {
                    damage_type: "minecraft:lightning_bolt",
                    causing: bolt as i32,
                    direct: bolt as i32,
                    position: Some(at),
                };
                let kind = self.boats[index].entity_type();
                let vanilla = self.saved_refuses_damage(id, "minecraft:lightning_bolt", false);
                if !self.native_nonliving_invulnerable(id, &kind, source, vanilla) {
                    self.hurt_boat(index, 5.0, false);
                }
                if !burn && let Some(i) = self.boats.iter().position(|b| b.id == id) {
                    self.boats.update(i, |b| b.fire_ticks = before);
                }
                Some(true)
            }
            Target::Cart(id) => {
                let at = self.target_position(target)?;
                let bolt = self.take_entity_id();
                if !self.lightning_may_strike(id, bolt) {
                    return Some(false);
                }
                let index = self.carts.iter().position(|c| c.id == id)?;
                let before = self.cart_fire_tag(id);
                let current = before
                    .as_ref()
                    .and_then(horizon_client::nbt_path::int_value)
                    .unwrap_or(0);
                let mut fire = (current + 1).clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                if fire == 0 {
                    fire = 160;
                }
                self.set_cart_fire_tag(id, Some(Tag::Short(fire as i16)));
                let source = HurtSource {
                    damage_type: "minecraft:lightning_bolt",
                    causing: bolt as i32,
                    direct: bolt as i32,
                    position: Some(at),
                };
                let kind = self.carts[index].kind.id();
                let vanilla = self.saved_refuses_damage(id, "minecraft:lightning_bolt", false);
                if !self.native_nonliving_invulnerable(id, kind, source, vanilla) {
                    self.hurt_cart(index, 5.0, false, false, CartHit::default());
                }
                if !burn && self.carts.iter().any(|c| c.id == id) {
                    self.set_cart_fire_tag(id, before);
                }
                Some(true)
            }
            Target::Orb(id) => {
                let at = self.target_position(target)?;
                let bolt = self.take_entity_id();
                if !self.lightning_may_strike(id, bolt) {
                    return Some(false);
                }
                let index = self.orbs.iter().position(|o| o.id == id)?;
                let before = self.orbs[index].fire_ticks;
                {
                    let o = &mut self.orbs[index];
                    o.fire_ticks += 1;
                    if o.fire_ticks == 0 {
                        o.fire_ticks = 160;
                    }
                }
                let source = HurtSource {
                    damage_type: "minecraft:lightning_bolt",
                    causing: bolt as i32,
                    direct: bolt as i32,
                    position: Some(at),
                };
                let vanilla = self.saved_refuses_damage(id, "minecraft:lightning_bolt", false);
                if !self.native_nonliving_invulnerable(
                    id,
                    "minecraft:experience_orb",
                    source,
                    vanilla,
                ) && self.orbs[index].hurt(5.0)
                {
                    self.orbs.remove(index);
                }
                if !burn && let Some(i) = self.orbs.iter().position(|o| o.id == id) {
                    self.orbs[i].fire_ticks = before;
                }
                Some(true)
            }
            Target::Cushion(id) => {
                let bolt = self.take_entity_id();
                if !self.lightning_may_strike(id, bolt) {
                    return Some(false);
                }
                let index = self.cushions.iter().position(|c| c.id == id)?;
                self.break_cushion(index, false);
                Some(true)
            }
            _ => None,
        }
    }

    /// The saved `Fire` tag of a minecart, if it has one.
    fn cart_fire_tag(&self, id: u32) -> Option<Tag> {
        self.persist
            .raw
            .get(&id)
            .and_then(|raw| raw.get("Fire"))
            .cloned()
    }

    /// Writes or clears a minecart's saved `Fire` tag.
    fn set_cart_fire_tag(&mut self, id: u32, fire: Option<Tag>) {
        match fire {
            Some(tag) => {
                let raw = self
                    .persist
                    .raw
                    .entry(id)
                    .or_insert_with(|| Tag::Compound(horizon_core::nbt::Compound::new()));
                if let Tag::Compound(map) = raw {
                    map.insert("Fire".into(), tag);
                }
            }
            None => {
                let mut empty = false;
                if let Some(Tag::Compound(map)) = self.persist.raw.get_mut(&id) {
                    map.remove(&"Fire".into());
                    empty = map.is_empty();
                }
                if empty {
                    self.persist.raw.remove(&id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::native_entity_refs::tests::with_game;
    use horizon_client::entities::{ArmorStand, ExperienceOrb};
    use horizon_client::mobs::{Mob, Species};
    use horizon_core::geometry::Vec3;
    use horizon_core::nbt::{Compound, Tag};
    use mod_api::ServerHost;
    use std::sync::{Arc, Mutex};

    struct Listener {
        cancel: u32,
        heard: Arc<Mutex<Vec<(u32, u32)>>>,
    }
    #[mod_api::__subscriptions]
    impl mod_api::Hooks for Listener {
        fn entity_struck_by_lightning(
            &self,
            _: &mut dyn ServerHost,
            event: &mut mod_api::EntityStruckByLightningEvent,
        ) -> mod_api::Flow {
            self.heard
                .lock()
                .unwrap()
                .push((event.entity.id(), event.bolt.id()));
            if event.entity.id() == self.cancel {
                mod_api::Flow::Cancel
            } else {
                mod_api::Flow::Continue
            }
        }
    }

    fn add_mob(game: &mut super::Game<'_>, id: u32, kind: &str, at: Vec3) -> mod_api::EntityRef {
        let kind = game.res.mob_types().get(kind).unwrap().clone();
        game.mobs.push(Mob::new(id, kind, at, 0.0));
        game.entity(id).unwrap()
    }

    #[test]
    #[ignore = "daily"]
    fn thunder_hit_converts_only_its_target_and_leaves_no_bolt() {
        with_game(|game| {
            game.options.dedicated = Some(Vec::new());
            game.ui.difficulty = 2;
            let target = add_mob(game, 901, "minecraft:pig", Vec3::new(0.0, 64.0, 0.0));
            let neighbour = add_mob(game, 902, "minecraft:pig", Vec3::new(1.0, 64.0, 0.0));
            assert!(target.set_remaining_fire_ticks(game, -1));
            assert_eq!(target.thunder_hit(game, false), Some(true));
            assert!(
                !game.mobs.iter().any(|m| m.id == 901 && !m.removed),
                "the original pig was retired"
            );
            let converted_id = game
                .mobs
                .iter()
                .find(|m| !m.removed && m.species() == Species::ZombifiedPiglin)
                .expect("converted replacement")
                .id;
            assert_eq!(
                game.entity(converted_id).unwrap().fire_ticks(game),
                Some(-1)
            );
            assert_eq!(
                game.mobs.iter().find(|m| m.id == 902).unwrap().species(),
                Species::Pig
            );
            assert_eq!(neighbour.fire_ticks(game), Some(0));
            assert!(game.bolts.is_empty(), "no LightningBolt is spawned");
        });
    }

    #[test]
    #[ignore = "daily"]
    fn thunder_hit_hook_cancels_and_burn_controls_fire_ticks() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let mods = vec![mod_api::ModEntry::new(
            "thunder-listener",
            Box::new(Listener {
                cancel: 903,
                heard: Arc::clone(&heard),
            }),
        )]
        .into();
        mod_platform::testing::with_mods(mods, || {
            with_game(|game| {
                game.options.dedicated = Some(Vec::new());
                game.ui.difficulty = 2;
                let cancelled = add_mob(game, 903, "minecraft:pig", Vec3::ZERO);
                assert_eq!(cancelled.thunder_hit(game, true), Some(false));
                assert_eq!(
                    game.mobs.iter().find(|m| m.id == 903).unwrap().species(),
                    Species::Pig
                );
                assert_eq!(cancelled.fire_ticks(game), Some(0));

                let untouched = add_mob(game, 904, "minecraft:cow", Vec3::ZERO);
                assert!(untouched.set_remaining_fire_ticks(game, -1));
                assert_eq!(untouched.thunder_hit(game, false), Some(true));
                assert_eq!(untouched.fire_ticks(game), Some(-1));
                assert!(game.mobs.iter().find(|m| m.id == 904).unwrap().health < 10.0);

                let burning = add_mob(game, 905, "minecraft:cow", Vec3::ZERO);
                assert!(burning.set_remaining_fire_ticks(game, -1));
                assert_eq!(burning.thunder_hit(game, true), Some(true));
                assert_eq!(burning.fire_ticks(game), Some(160));
                assert!(game.mobs.iter().find(|m| m.id == 905).unwrap().health < 10.0);

                let heard = heard.lock().unwrap().clone();
                assert_eq!(heard.len(), 3);
                assert!(
                    heard
                        .iter()
                        .all(|(entity, bolt)| *bolt != 0 && entity != bolt)
                );

                game.boats.push(super::super::boats::Boat::new(
                    910,
                    "oak".into(),
                    Vec3::new(5.0, 64.0, 0.0),
                    0.0,
                ));
                let boat = game.entity(910).unwrap();
                assert!(boat.set_invulnerable(game, true));
                assert!(boat.set_remaining_fire_ticks(game, -1));
                assert_eq!(boat.thunder_hit(game, false), Some(true));
                assert_eq!(boat.fire_ticks(game), Some(-1));
                assert_eq!(boat.thunder_hit(game, true), Some(true));
                assert_eq!(boat.fire_ticks(game), Some(160));

                game.carts.push(super::super::minecarts::Minecart::new(
                    911,
                    super::super::minecarts::CartKind::Rideable,
                    Vec3::new(6.0, 64.0, 0.0),
                ));
                let mut fire = Compound::new();
                fire.insert("Fire".into(), Tag::Short(-1));
                game.persist.raw.insert(911, Tag::Compound(fire));
                let cart = game.entity(911).unwrap();
                assert!(cart.set_invulnerable(game, true));
                assert_eq!(cart.fire_ticks(game), Some(-1));
                assert_eq!(cart.thunder_hit(game, false), Some(true));
                assert_eq!(cart.fire_ticks(game), Some(-1));
                assert_eq!(cart.thunder_hit(game, true), Some(true));
                assert_eq!(cart.fire_ticks(game), Some(160));

                game.orbs.push(ExperienceOrb::new(
                    912,
                    Vec3::new(7.0, 64.0, 0.0),
                    Vec3::ZERO,
                    1,
                ));
                let orb = game.entity(912).unwrap();
                assert!(orb.set_invulnerable(game, true));
                assert!(orb.set_remaining_fire_ticks(game, -1));
                assert_eq!(orb.thunder_hit(game, false), Some(true));
                assert_eq!(orb.fire_ticks(game), Some(-1));
                assert_eq!(orb.thunder_hit(game, true), Some(true));
                assert_eq!(orb.fire_ticks(game), Some(160));
            });
        });
    }

    #[test]
    #[ignore = "daily"]
    fn thunder_hit_refuses_stale_and_unsupported_handles() {
        with_game(|game| {
            game.options.dedicated = Some(Vec::new());
            let mob = add_mob(game, 906, "minecraft:cow", Vec3::ZERO);
            let stale =
                mod_api::EntityRef::new(mod_api::WorldEpoch::new(mob.epoch().get() + 1), mob.id());
            assert_eq!(stale.thunder_hit(game, false), None);
            game.armor_stands
                .push(ArmorStand::new(907, Vec3::ZERO, 0.0));
            let stand = game.entity(907).unwrap();
            assert_eq!(stand.thunder_hit(game, false), None);
        });
    }
}
