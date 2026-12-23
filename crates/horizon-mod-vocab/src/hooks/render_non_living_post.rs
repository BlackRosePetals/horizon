//! The `render_non_living_post` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// After an entity that isn't living is drawn: once a frame for each entity whose
    /// `render_non_living_pre` was asked and not canceled, after its model or the renderer a mod
    /// registered for its type, also when that drew nothing (an item found hidden behind a wall).
    /// `kind`, `entity` and `draw` are as `render_non_living_pre` has them, and what it draws is
    /// kept the same way. Its shadow and name tag come later. Client-side. NeoForge has no event
    /// for it; Java mods mix into `EntityRenderDispatcher.submit`.
    #[hook(
        side = "client",
        contract = "listen",
        neoforge = "none (vanilla EntityRenderDispatcher.submit; Java mods mix into it)"
    )]
    fn render_non_living_post();
}
