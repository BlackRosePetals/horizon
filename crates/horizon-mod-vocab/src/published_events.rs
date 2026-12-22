//! Hook events as a published SDK declared them, where the API's own has more: the generated call
//! table hashes them for the mods of that SDK (`GROWN` in the generator's wire/older_events.rs).

/// [`crate::LivingHealEvent`] up to the SDK of c666da0ce8, before it lent a view of the entity.
/// Its bytes are the ones today's event crosses in, as the view is no part of them.
#[derive(horizon_mod_api_macros::Wire)]
pub(crate) struct LivingHealEvent {
    pub(crate) entity: u32,
    pub(crate) amount: f32,
    pub(crate) cancelled: bool,
}
