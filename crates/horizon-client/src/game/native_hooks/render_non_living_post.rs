use super::*;

impl Game<'_> {
    /// After an entity that isn't living is drawn: its `render_non_living_pre` was asked and not
    /// canceled.
    pub(in crate::game) fn native_render_non_living_post(
        &self,
        kind: &str,
        entity: &mod_api::EntityRenderState,
        draw: &mut BlockEntityDraw,
    ) {
        self.fire_render_non_living_post(kind, entity, draw);
    }
}
