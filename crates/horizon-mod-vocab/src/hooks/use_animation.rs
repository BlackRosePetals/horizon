//! The `use_animation` hook: declarations the mod API generator reads (see `hooks/mod.rs`).
// catalog-order: 0102

pub trait Hooks {
    /// `Item.getUseAnimation` of `stack` in use, for first- and third-person
    /// rendering. `animation` arrives with the item's vanilla answer; mods may
    /// change it. A `Spear` override on an item without kinetic data is refused
    /// as `None`. Asked on the client only; answer from the stack alone. To
    /// answer [`ItemStack::use_animation`] on the server too, implement
    /// `use_animation_v2`: a part that has both is asked there only.
    #[hook(
        side = "client",
        contract = "listen",
        scope = "item",
        key = "stack",
        wire = "use_animation_v1",
        neoforge = "none (vanilla Item.getUseAnimation; NeoForge adds no event or extension for it)"
    )]
    fn use_animation();
}
