//! The `use_animation_v2` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// `Item.getUseAnimation` of `stack`, for first- and third-person rendering
    /// and [`ItemStack::use_animation`]. `animation` arrives with the item's
    /// vanilla answer; mods may change it. A `Spear` override on an item
    /// without kinetic data is refused as `None`. Asked on both sides with a
    /// read-only host, after the client's `use_animation` listeners; answer from the stack
    /// and read-only host state alone. A part that has both is asked here only.
    #[hook(
        side = "both",
        contract = "listen",
        scope = "item",
        key = "stack",
        wire = "use_animation",
        host = "read",
        version = 2,
        neoforge = "none (vanilla Item.getUseAnimation; NeoForge adds no event or extension for it)"
    )]
    fn use_animation_v2();
}
