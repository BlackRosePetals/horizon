use super::*;

impl Game<'_> {
    /// Before an entity that isn't living is drawn: once a frame for each one the frame draws,
    /// with its type, its render state and a draw at its interpolated position, not turned.
    /// `canceled` skips all of its drawing this frame and its `render_non_living_post`.
    pub(in crate::game) fn native_render_non_living_pre(
        &self,
        kind: &str,
        entity: &mod_api::EntityRenderState,
        draw: &mut BlockEntityDraw,
        canceled: &mut bool,
    ) {
        self.fire_render_non_living_pre(kind, entity, draw, canceled);
    }
}
