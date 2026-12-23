use super::*;

/// The hook points. Each does nothing in Horizon.
impl Game<'_> {
    /// The HUD elements a mod adds (Fabric's `HudElementRegistry`): push a `HudElement` per
    /// element, its id, where it goes, and the layer it shows with. Asked once at start, on
    /// the client.
    pub(in crate::game) fn native_register_hud_elements(
        context: &mod_api::RegistrationContext,
        elements: &mut Vec<mod_api::HudElement>,
    ) {
        Self::fire_register_hud_elements(context, elements);
    }
}
