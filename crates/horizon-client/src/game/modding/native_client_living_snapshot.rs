//! The client living snapshot for native client mods
//! (`ClientHost::client_living_snapshot`, #27043): a read-only value for the
//! local player or a tracked living entity, filled only from the state this
//! client already holds for rendering. It is deliberately not a `LivingRef`:
//! that handle carries writes, so on a client it still resolves only the
//! local player, and this read hands out no handle at all.
use super::Game;
use super::api_values::TryIntoApi;
use super::commands::Target;
use super::native_living_effects::{active_effect, mob_effect};
use horizon_protocol::entity_data::Value;
use mod_api::{ClientLivingSnapshot, EntityRef, EquipmentSlot, ItemStack, LivingRef};

/// The eight equipment slots as the API's stacks, in `EquipmentSlot` order.
/// `None` for the whole array when a held stack cannot be converted, rather
/// than reporting that slot empty.
fn snapshot_equipment(
    stacks: [Option<horizon_client::items::ItemStack>; 8],
) -> Option<[Option<ItemStack>; 8]> {
    let mut out: [Option<ItemStack>; 8] = Default::default();
    for (slot, stack) in stacks.into_iter().enumerate() {
        out[slot] = match stack {
            Some(stack) => Some(stack.try_into_api().ok()?),
            None => None,
        };
    }
    Some(out)
}

impl Game<'_> {
    /// A read-only snapshot of the living entity `entity` as this client
    /// holds it: the local player, or an entity the server tracks to this
    /// window. `None` for a stale handle, an untracked or non-living entity
    /// (a dragon part included), or outside a client world. Each field is
    /// filled only from client-held state; unknown or not applicable reads
    /// `None` in the snapshot, never a seeded default.
    pub(super) fn client_living_snapshot(
        &self,
        entity: EntityRef,
    ) -> Option<ClientLivingSnapshot> {
        if !self.native_window() {
            return None;
        }
        let kind = self.entity_kind(entity);
        let mut snapshot = ClientLivingSnapshot::new(entity, kind);
        match self.native_client_entity_target(entity)? {
            Target::Player => {
                let living = LivingRef::new(entity);
                let health = &self.player.as_ref()?.health;
                let synced = self.remote.as_ref()?.own_synced;
                // The first health comes with the player's first tick, after its
                // effects, data and attributes: what was not sent by then is at
                // its default.
                if synced.health {
                    snapshot.health = Some(health.health());
                    snapshot.alive = Some(health.health() > 0.0);
                }
                if synced.health || synced.max_health {
                    snapshot.max_health = self.living_max_health(living);
                }
                if synced.health || health.absorption() > 0.0 {
                    snapshot.absorption = Some(health.absorption());
                }
                snapshot.baby = Some(false);
                if synced.inventory {
                    snapshot.equipment = snapshot_equipment(std::array::from_fn(|slot| {
                        self.living_equipment(living, EquipmentSlot::ALL[slot])
                    }));
                }
                let effects = &self.potions.effects.list;
                if synced.health || !effects.is_empty() {
                    snapshot.effects = Some(effects.iter().map(active_effect).collect());
                }
            }
            Target::Mob(id) => {
                let mob = self.mobs.iter().find(|m| m.id == id && !m.removed)?;
                self.snapshot_health(&mut snapshot, id, mob.health, mob.kind.max_health);
                // Absorption is never sent for a tracked mob, so it stays unknown.
                let data = self.sent_entity_data(id);
                if &*mob.kind.id == "minecraft:player" {
                    snapshot.baby = Some(false);
                } else if data.is_some()
                    && horizon_client::mobs::species::can_be_a_baby(mob.species())
                {
                    snapshot.baby = Some(mob.is_baby());
                }
                if let Some(data) = data {
                    if mob.is_tamable_animal() {
                        snapshot.tamed = Some(mob.extra.tame);
                        snapshot.sitting = Some(mob.extra.sitting_pose);
                    } else if mob.is_tamable() {
                        // AbstractHorse.DATA_ID_FLAGS, FLAG_TAME: the client's
                        // copy of a horse keeps only the flags it animates by.
                        snapshot.tamed = Some(data.iter().any(
                            |(index, _, value)| matches!((index, value), (18, Value::Byte(flags)) if flags & 2 != 0),
                        ));
                    }
                }
                if self.equipment_known(id) {
                    let equipment = mob.equipment_stacks();
                    snapshot.equipment =
                        snapshot_equipment(std::array::from_fn(|slot| equipment[slot].clone()));
                }
                // A tracked entity's effects reach this client only in some
                // cases (the server sends them to its riders), so a held
                // list is reported and an empty one is unknown, not none.
                if !mob.extra.effects.is_empty() {
                    snapshot.effects = Some(
                        mob.extra
                            .effects
                            .iter()
                            .map(|effect| mob_effect(mob, effect))
                            .collect(),
                    );
                }
            }
            Target::Stand(id) => {
                let stand = self.armor_stands.iter().find(|a| a.id == id)?;
                self.snapshot_health(&mut snapshot, id, stand.health, 20.0);
                if self.equipment_known(id) {
                    snapshot.equipment = snapshot_equipment(std::array::from_fn(|slot| {
                        stand.equipment.get(slot).cloned()
                    }));
                }
            }
            Target::Dragon(id) => {
                let dragon = self.dragon.as_ref().filter(|d| d.id == id)?;
                // The client keeps no equipment for the dragon.
                self.snapshot_health(
                    &mut snapshot,
                    id,
                    dragon.health,
                    super::dragon::MAX_HEALTH,
                );
            }
            _ => return None,
        }
        Some(snapshot)
    }

    /// The synched data the server sent for the tracked entity `id`.
    fn sent_entity_data(&self, id: u32) -> Option<&[(u8, i32, Value)]> {
        self.remote.as_ref()?.entity_mirror.data(id as i32)
    }

    /// Whether the slots of the tracked entity `id` are known. The server sends only the filled
    /// ones, with the entity's data.
    fn equipment_known(&self, id: u32) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|r| r.entity_mirror.equipment_sent(id as i32))
            || self.sent_entity_data(id).is_some()
    }

    /// Health, maximum health and alive of the tracked entity `id`, as far as the server sent
    /// them. `held` is the health of the client's copy and `default_max` its type's maximum,
    /// which the copy starts with.
    fn snapshot_health(
        &self,
        snapshot: &mut ClientLivingSnapshot,
        id: u32,
        held: f32,
        default_max: f32,
    ) {
        let data = self.sent_entity_data(id);
        // LivingEntity.DATA_HEALTH_ID. A health of 1 is its default and is not sent.
        snapshot.health = data.map(|data| {
            if data.iter().any(|(index, ..)| *index == 9) {
                held
            } else {
                held.min(1.0)
            }
        });
        snapshot.alive = snapshot.health.map(|health| health > 0.0);
        let attributes = self
            .remote
            .as_ref()
            .and_then(|r| r.entity_mirror.attributes(id as i32));
        // The server sends an attribute once the entity has an instance of it, so one it left
        // out is at the type's default.
        snapshot.max_health = attributes
            .and_then(|values| self.remote_attribute_value("minecraft:max_health", values))
            .map(|max| max as f32)
            .or_else(|| (attributes.is_some() || data.is_some()).then_some(default_max));
    }
}

#[cfg(test)]
mod tests {
    use super::super::native_entity_refs::tests::with_client_game;
    use horizon_client::motion::PlayerMotion;
    use horizon_core::geometry::Vec3;
    use horizon_protocol::{
        connection::Pipe,
        entity_data::{Value, serializer},
        packets::play::{self, AddEntity, Clientbound as C},
    };
    use mod_api::{ClientLivingSnapshot, EntityRef, WorldEpoch};

    #[test]
    #[ignore = "daily"]
    fn a_client_reads_a_tracked_living_snapshot_without_widening_living() {
        with_client_game(|game| {
            let (client, _server) = Pipe::pair();
            game.connect_local(client, "LivingSnapshotTest").unwrap();
            let remote = game.remote.as_mut().unwrap();
            remote.logged_in = true;
            remote.entity_id = 7;
            let registries = remote.builtin.clone();
            let kinds = registries.get("minecraft:entity_type").unwrap();
            let speed = registries
                .get("minecraft:mob_effect")
                .unwrap()
                .id("minecraft:speed")
                .unwrap();
            game.title = None;
            game.player = Some(PlayerMotion::new(game.motion, Vec3::ZERO).unwrap());
            let add = |game: &mut super::super::Game<'_>, id: i32, kind: &str| {
                game.handle_packet(C::AddEntity(AddEntity {
                    id,
                    uuid: id as u128,
                    kind: kinds.id(kind).unwrap(),
                    position: [0.0, 64.0, 0.0],
                    velocity: [0.0; 3],
                    pitch: 0,
                    yaw: 0,
                    head_yaw: 0,
                    data: 0,
                }))
                .unwrap();
            };

            let data = |game: &mut super::super::Game<'_>, id: i32, values| {
                game.handle_packet(C::SetEntityData(play::SetEntityData { id, values }))
                    .unwrap();
            };
            let health = |health: f32| (9, serializer::FLOAT, Value::Float(health));
            let effect = |id: i32| {
                C::UpdateMobEffect(play::UpdateMobEffect {
                    id,
                    effect: speed,
                    amplifier: 1,
                    duration: 600,
                    flags: 2,
                })
            };
            let max_health = game
                .motion
                .attributes
                .id("minecraft:max_health")
                .unwrap()
                .registry_id();

            // Before the server's entity data arrives nothing is known: the
            // type's defaults are not reported as the entity's own.
            for (id, kind) in [
                (31, "minecraft:wolf"),
                (33, "minecraft:armor_stand"),
                (35, "minecraft:horse"),
                (36, "minecraft:ender_dragon"),
            ] {
                add(game, id, kind);
                let entity = game.entity(id as u32).unwrap();
                assert_eq!(
                    game.client_living_snapshot(entity),
                    Some(ClientLivingSnapshot::new(entity, game.entity_kind(entity))),
                    "{kind}"
                );
            }
            let wolf = game.entity(31).unwrap();

            // A tracked wolf with synced state: every field the client holds
            // is Some, effects are unknown until sent, and LivingRef still
            // does not resolve for it on a client.
            data(
                game,
                31,
                vec![
                    health(12.5),
                    (16, serializer::BOOLEAN, Value::Bool(true)),
                    // TamableAnimal.DATA_FLAGS_ID: sitting 1, tame 4.
                    (18, serializer::BYTE, Value::Byte(4 | 1)),
                ],
            );
            let snapshot = game.client_living_snapshot(wolf).unwrap();
            assert_eq!(snapshot.max_health, Some(8.0), "unsent: a wolf's default");
            game.handle_packet(C::UpdateAttributes(play::UpdateAttributes {
                id: 31,
                values: vec![play::AttributeSnapshot {
                    attribute: max_health,
                    base: 24.0,
                    modifiers: Vec::new(),
                }],
            }))
            .unwrap();
            let mob = game.mobs.iter_mut().find(|m| m.id == 31).unwrap();
            assert!(mob.set_equipment_stack(
                0,
                Some(horizon_client::items::ItemStack::new("minecraft:bone", 1)),
            ));
            assert!(game.living(wolf).is_none(), "no LivingRef widening");
            let snapshot = game.client_living_snapshot(wolf).unwrap();
            assert_eq!(snapshot.entity, wolf);
            assert_eq!(snapshot.kind.unwrap().id(game), "minecraft:wolf");
            assert_eq!(snapshot.health, Some(12.5));
            assert_eq!(snapshot.max_health, Some(24.0));
            assert_eq!(snapshot.absorption, None); // absorption is never synced for tracked mobs
            assert_eq!(snapshot.alive, Some(true));
            assert_eq!(snapshot.baby, Some(true));
            assert_eq!(snapshot.tamed, Some(true));
            assert_eq!(snapshot.sitting, Some(true));
            let equipment = snapshot.equipment.unwrap();
            assert!(equipment[0].is_some(), "the held bone is read");
            assert!(equipment[1].is_none(), "a known empty slot stays None inside Some");
            assert_eq!(snapshot.effects, None, "never sent is unknown, not none");

            // Once the server sends effect state, the held list is reported.
            game.handle_packet(effect(31)).unwrap();
            let effects = game.client_living_snapshot(wolf).unwrap().effects.unwrap();
            assert_eq!(effects.len(), 1);
            assert_eq!((effects[0].duration, effects[0].amplifier), (600, 1));

            // A dying creeper: synced zero health is Some, and the questions
            // that do not apply to its kind are None.
            add(game, 32, "minecraft:creeper");
            data(game, 32, vec![health(0.0)]);
            let creeper = game.entity(32).unwrap();
            let snapshot = game.client_living_snapshot(creeper).unwrap();
            assert_eq!(snapshot.health, Some(0.0));
            assert_eq!(snapshot.alive, Some(false));
            assert_eq!(snapshot.baby, None);
            assert_eq!(snapshot.tamed, None);
            assert_eq!(snapshot.sitting, None);
            assert_eq!(snapshot.effects, None);
            assert!(snapshot.equipment.unwrap().iter().all(Option::is_none));

            // An armor stand has health like any living entity.
            data(game, 33, vec![health(20.0)]);
            let stand = game.entity(33).unwrap();
            let snapshot = game.client_living_snapshot(stand).unwrap();
            assert_eq!(snapshot.alive, Some(true));
            assert_eq!(snapshot.health, Some(20.0));
            assert_eq!(snapshot.max_health, Some(20.0));
            assert_eq!(snapshot.absorption, None);
            assert_eq!(snapshot.baby, None);
            assert_eq!(snapshot.effects, None);
            assert!(snapshot.equipment.is_some());

            // A horse keeps its tame bit (2) beside its grazing one (16).
            let horse = game.entity(35).unwrap();
            for (flags, tamed) in [(16, false), (2 | 16, true), (0, false)] {
                let flags = (18, serializer::BYTE, Value::Byte(flags));
                data(game, 35, vec![health(20.0), flags]);
                let snapshot = game.client_living_snapshot(horse).unwrap();
                assert_eq!(snapshot.tamed, Some(tamed));
                assert_eq!(snapshot.sitting, None);
            }

            // The dragon's health is what the server sent, its death too.
            let dragon = game.entity(36).unwrap();
            for (sent, alive) in [(150.0, true), (0.0, false)] {
                data(game, 36, vec![health(sent)]);
                let snapshot = game.client_living_snapshot(dragon).unwrap();
                assert_eq!(snapshot.health, Some(sent));
                assert_eq!(snapshot.max_health, Some(200.0));
                assert_eq!(snapshot.alive, Some(alive));
                assert_eq!(snapshot.equipment, None);
            }

            // Effects are known by their own packet, before any entity data.
            // Data without a health means the default the server leaves out: 1.
            add(game, 45, "minecraft:creeper");
            let creeper = game.entity(45).unwrap();
            game.handle_packet(effect(45)).unwrap();
            let snapshot = game.client_living_snapshot(creeper).unwrap();
            assert_eq!(snapshot.effects.unwrap().len(), 1);
            assert_eq!(snapshot.health, None);
            data(game, 45, vec![(17, serializer::BOOLEAN, Value::Bool(true))]);
            let snapshot = game.client_living_snapshot(creeper).unwrap();
            assert_eq!((snapshot.health, snapshot.alive), (Some(1.0), Some(true)));

            // Non-living, stale and untracked handles answer None.
            add(game, 34, "minecraft:text_display");
            let display = game.entity(34).unwrap();
            assert_eq!(game.client_living_snapshot(display), None);
            let stale = EntityRef::new(WorldEpoch::new(wolf.epoch().get() + 1), 31);
            assert_eq!(game.client_living_snapshot(stale), None);
            let untracked = EntityRef::new(wolf.epoch(), 99);
            assert_eq!(game.client_living_snapshot(untracked), None);

            // The local player resolves through the same read and keeps its
            // LivingRef. Its own packets say what is known of it.
            let me = game.entity(7).unwrap();
            assert!(game.living(me).is_some());
            let snapshot = game.client_living_snapshot(me).unwrap();
            assert_eq!(snapshot.kind.unwrap().id(game), "minecraft:player");
            assert_eq!(snapshot.baby, Some(false));
            assert_eq!(snapshot.tamed, None);
            assert_eq!(snapshot.sitting, None);
            assert_eq!((snapshot.health, snapshot.max_health), (None, None));
            assert_eq!((snapshot.alive, snapshot.absorption), (None, None));
            assert_eq!(snapshot.effects, None);
            assert_eq!(snapshot.equipment, None);
            game.handle_packet(C::SetHealth(play::SetHealth {
                health: 15.0,
                food: 20,
                saturation: 5.0,
            }))
            .unwrap();
            let snapshot = game.client_living_snapshot(me).unwrap();
            assert_eq!(snapshot.health, Some(15.0));
            assert_eq!(snapshot.max_health, Some(20.0));
            assert_eq!(snapshot.alive, Some(true));
            assert_eq!(snapshot.absorption, Some(0.0));
            assert_eq!(snapshot.effects, Some(Vec::new()), "a known empty list");
            assert_eq!(snapshot.equipment, None);
            game.handle_packet(C::ContainerSetContent(play::ContainerSetContent {
                container: 0,
                state: 0,
                items: vec![None; 46],
                carried: None,
            }))
            .unwrap();
            let snapshot = game.client_living_snapshot(me).unwrap();
            assert_eq!(snapshot.equipment, Some(Default::default()));
        });
    }
}
