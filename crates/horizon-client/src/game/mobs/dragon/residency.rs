//! Dragon-owned identity and attachment metadata.
use super::*;
#[derive(Default)]
pub(in crate::game) struct DragonResidency {
    pub(super) lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
}

/// A real sub-entity: geometry, identity and attachment authority move and
/// retire together with this part, never with a shared parent attachment map.
pub(in crate::game) struct DragonPart(
    pub Vec3,
    pub Vec3,
    pub(in crate::game) horizon_mod_runtime::attachments::AttachmentLifetime,
    pub(in crate::game) [i32; 4],
);
impl Default for DragonPart {
    fn default() -> Self {
        Self(
            Vec3::ZERO,
            Vec3::ZERO,
            Default::default(),
            horizon_client::save::insecure_uuid(&mut random_source::entity()),
        )
    }
}
impl horizon_mod_runtime::attachments::HasAttachmentLifetime for DragonPart {
    fn attachment_lifetime(&mut self) -> &mut horizon_mod_runtime::attachments::AttachmentLifetime {
        &mut self.2
    }
}
impl horizon_mod_runtime::attachments::HasAttachmentLifetime for Dragon {
    fn attachment_lifetime(&mut self) -> &mut horizon_mod_runtime::attachments::AttachmentLifetime {
        &mut self.residency.lifetime
    }
}

impl Game<'_> {
    /// Forget sidecar data for one dragon before its id can be reused.
    pub(in crate::game) fn forget_resident_dragon(&mut self, id: u32) {
        if id == 0 {
            return;
        }
        for offset in 1..=8 {
            if let Some(part) = id.checked_add(offset) {
                self.forget_entity(part);
            }
        }
        // The parent's own sidecars go with it too, its `noPhysics` write
        // included; the parts above are its separate entity ids.
        self.forget_entity(id);
    }

    /// Remove one dragon and its sidecars, leaving all other dragons in place.
    pub(in crate::game) fn remove_resident_dragon(&mut self, id: u32) -> bool {
        let Some(dragon) = self.dragon.remove(id) else {
            return false;
        };
        self.forget_resident_dragon(dragon.id);
        true
    }

    /// The dragon the level holds and the index (`getSubEntities` order) of
    /// its part with that entity id, while the dragon is there, dying or
    /// not: a part is an entity for as long as its parent is.
    pub(in crate::game) fn resident_dragon_part_source(&self, id: u32) -> Option<(&Dragon, usize)> {
        use horizon_client::join_seq::residency::{Source, table::EntityLookup};
        let EntityLookup::Found {
            location,
            value: Target::DragonPart(_),
        } = self.server_resident_entity(id)
        else {
            return None;
        };
        if location.owner.dimension != self.dim.key() {
            return None;
        }
        let Source::DragonPart(offset) = location.source else {
            return None;
        };
        Some((self.dragon.get_join(location.join)?, usize::from(offset)))
    }

    pub(super) fn assign_resident_crystal_ids(&mut self) {
        crate::game::entity_residency::assign_resident_ids!(
            self.crystals,
            c,
            &mut self.next_entity,
            None
        );
    }
}

impl Game<'_> {
    /// The box of the dragon part or end crystal guests know as entity `id`
    /// (`EnderDragonPart`s follow the dragon's id).
    pub(in crate::game) fn tracked_special_box(&self, id: i32) -> Option<Aabb> {
        let id = u32::try_from(id).ok().filter(|&id| id != 0)?;
        if let Some((dragon, part)) = self.resident_dragon_part(id)
            && dragon.alive()
        {
            return Some(dragon.part_box(part));
        }
        let i = self.crystals.iter().position(|c| c.id == id)?;
        self.special_targets()
            .into_iter()
            .find(|(s, _)| *s == CRYSTAL_IDS + i as u32)
            .map(|(_, b)| b)
    }
}
