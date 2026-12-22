use super::*;

impl Game<'_> {
    /// `Item.getUseAnimation` of `stack` on either side, with the answer so far. A spear
    /// override is refused if the item has no kinetic data.
    pub(in crate::game) fn native_use_animation_v2(
        &self,
        stack: &ItemStack,
        animation: &mut UseAnimation,
    ) {
        self.fire_use_animation_v2(stack, animation);
    }
}
