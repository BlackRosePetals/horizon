//! The `render_non_living_pre` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// Before an entity that isn't living is drawn: once a frame for each dropped item, experience
    /// orb, projectile, thrown item, trident, firework, fishing bobber, boat, minecart, item frame,
    /// painting, cushion, falling block, primed TNT, end crystal, eye of ender, evoker fangs,
    /// ominous item spawner, display, leash knot, lightning bolt and mod's own general entity type
    /// the frame draws. One the frame culls is not asked. Mobs and players have
    /// `render_player_pre` and `render_living_pre` instead and are not asked here; armour stands and
    /// the ender dragon have neither. Area effect clouds (only particles), interactions and markers
    /// have nothing to draw and are not asked either.
    ///
    /// `kind` is its type (`minecraft:oak_boat`) and `entity` its render state, with the values of
    /// `register_entity_render_state_modifiers`; a dropped item's stack is in `entity.item`. `draw`
    /// starts at the entity's interpolated position, in blocks, not turned (as a registered
    /// renderer's does: turn it by `entity.yaw`), with the helpers block entities draw with
    /// (`cube`, `quad`, `block`, `item`, `model_part`) and its `entity_transform`. What it draws is
    /// kept, as a part of the entity: hidden behind blocks, glowing and ray traced as the entity is.
    ///
    /// Cancel to skip all of the entity's drawing this frame: its model or the renderer a mod
    /// registered for its type (`register_entity_renderers`), its glowing outline, flames, shadow,
    /// name tag, leash and fishing line, and its `render_non_living_post`. A mod drawing a model of
    /// its own draws it here and cancels. `render_living_pre` differs: a mob or player it cancels
    /// keeps its flames and shadow. The entity itself is untouched: it still ticks, collides and can
    /// be picked.
    ///
    /// Asked for every such entity in view, which can be thousands of dropped items: return early
    /// on `kind` for the types you don't handle. With no listener nothing is built for it.
    /// Client-side. NeoForge has no event for it; Java mods mix into
    /// `EntityRenderDispatcher.submit`.
    #[hook(
        side = "client",
        contract = "cancel",
        out = "canceled",
        neoforge = "none (vanilla EntityRenderDispatcher.submit; Java mods mix into it)"
    )]
    fn render_non_living_pre();
}
