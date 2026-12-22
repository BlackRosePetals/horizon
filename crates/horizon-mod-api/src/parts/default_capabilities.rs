//! Load-owned type bindings for the game's default providers.
use super::*;
#[cfg(test)]
#[path = "default_capabilities/old_source_tests.rs"]
mod old_source_tests;

impl PartRegistrar {
    fn resolve_mod_block(&mut self, block: &crate::BlockKey) -> Option<String> {
        let id = self
            .registry_keys
            .borrow()
            .blocks
            .id(mod_vocab::__private::parts_installation::block_key_slot(
                *block,
            ))
            .map(str::to_owned);
        let Some(id) = id else {
            self.refused.push(format!(
                "mod {} declared a default provider for an invalid block key",
                self.mod_id
            ));
            return None;
        };
        if id.starts_with("minecraft:") {
            self.refused.push(format!("mod {} declared a mod block default provider for vanilla block {id}; use block_capability instead", self.mod_id));
            return None;
        }
        Some(id)
    }

    fn default_block<P>(
        &mut self,
        block: &crate::BlockKey,
        declaration: P,
        table: fn(&mut Parts) -> &mut HashMap<Box<str>, Vec<(usize, P)>>,
    ) {
        let Some(id) = self.resolve_mod_block(block) else {
            return;
        };
        table(&mut self.parts)
            .entry(id.into())
            .or_default()
            .push((self.mod_index, declaration));
    }

    /// Names the property the faces of this mod's last declaration in `storages` turn with.
    fn storage_facing<P>(
        &mut self,
        block: &crate::BlockKey,
        property: &str,
        storages: fn(&Parts) -> &HashMap<Box<str>, Vec<(usize, P)>>,
        table: fn(&mut Parts) -> &mut HashMap<Box<str>, Vec<(usize, StorageFacing)>>,
    ) {
        let Some(id) = self.resolve_mod_block(block) else {
            return;
        };
        let storage = storages(&self.parts)
            .get(id.as_str())
            .and_then(|made| made.iter().rposition(|(owner, _)| *owner == self.mod_index));
        table(&mut self.parts)
            .entry(id.into())
            .or_default()
            .push((self.mod_index, (storage, property.to_owned())));
    }
}

impl DefaultCapabilitiesRegistrar for PartRegistrar {
    fn block_container(&mut self, block: &crate::BlockKey, container: crate::ModContainer) {
        let Some(id) = self.resolve_mod_block(block) else {
            return;
        };
        if container.slots > crate::ModContainer::MAX_SLOTS {
            self.refused.push(format!(
                "mod {} declared block container for {id} with {} slots, exceeding the {}-slot save-format limit",
                self.mod_id,
                container.slots,
                crate::ModContainer::MAX_SLOTS,
            ));
            return;
        }
        self.parts
            .default_block_containers
            .entry(id.into())
            .or_default()
            .push((self.mod_index, container));
    }
    fn block_fluids(&mut self, block: &crate::BlockKey, fluids: crate::ModFluidTanks) {
        self.default_block(block, fluids, |parts| &mut parts.default_block_fluids);
    }
    fn block_energy(&mut self, block: &crate::BlockKey, energy: crate::ModEnergyBuffer) {
        self.default_block(block, energy, |parts| &mut parts.default_block_energy);
    }
    fn block_container_keeps_contents(&mut self, block: &crate::BlockKey) {
        self.default_block(block, (), |parts| &mut parts.kept_block_containers);
    }
    fn block_container_facing(&mut self, block: &crate::BlockKey, property: &str) {
        self.storage_facing(
            block,
            property,
            |parts| &parts.default_block_containers,
            |parts| &mut parts.block_container_facings,
        );
    }
    fn block_energy_facing(&mut self, block: &crate::BlockKey, property: &str) {
        self.storage_facing(
            block,
            property,
            |parts| &parts.default_block_energy,
            |parts| &mut parts.block_energy_facings,
        );
    }
    fn register_item_container(
        &mut self,
        item: &crate::ItemKey,
        provider: Arc<dyn crate::ItemContainerProvider>,
    ) {
        let id = self
            .registry_keys
            .borrow()
            .items
            .id(mod_vocab::__private::parts_installation::item_key_slot(
                *item,
            ))
            .map(str::to_owned);
        let Some(id) = id else {
            self.refused.push(format!(
                "mod {} declared a default provider for an invalid item key",
                self.mod_id
            ));
            return;
        };
        self.parts
            .default_item_containers
            .entry(id.into())
            .or_default()
            .push((self.mod_index, provider));
    }
}
