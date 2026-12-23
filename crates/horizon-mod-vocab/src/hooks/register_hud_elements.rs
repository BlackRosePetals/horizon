//! The `register_hud_elements` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

// catalog-order: append
pub trait Hooks {
    /// The HUD elements a mod adds (Fabric's `HudElementRegistry` attach): push a `HudElement`
    /// per element, its id `<mod id>:<path>`, its `GuiLayerPlacement` and its parent, the layer
    /// it shows with. Asked once at start, on the client. `gui_layer_draw` draws each element
    /// between `gui_layer_pre` and `gui_layer_post`, like a layer; what these drew is taken back
    /// when the parent drew nothing in the frame. An element with an id in use, or whose parent
    /// or place is not registered, is logged and left out.
    #[notes = r#"## HUD elements

`Hooks::register_hud_elements` is the counterpart of Fabric's `HudElementRegistry` attach. Asked
once at client startup, with a `RegistrationContext`, it collects a `HudElement` per element: an id
`<mod id>:<path>`, a `GuiLayerPlacement` and a `parent`. The parent is a vanilla layer (the ids
`Hooks::gui_layer_pre` lists), a `GuiLayer` or another `HudElement`. Elements join the layer order
after every `GuiLayer`, and may be pushed before the parent or element they refer to. One with an id
that is in use or not of that form, or whose parent or place is not registered or waits for the
element itself, is logged and left out.

An element shows in a frame exactly when its parent drew something in it. It does not show when a
mod canceled the parent, when the parent had nothing to draw (vehicle health off a mount), or when
the parent is an element that does not show. Whether it is placed below or above the parent makes
no difference.

`Hooks::gui_layer_pre`, `Hooks::gui_layer_draw` and `Hooks::gui_layer_post` fire for every element
at its own place each frame the HUD shows, also when it turns out not to show: the parent may draw
after it. What they drew is then taken back. Keep state in these hooks only that does not depend on
the element being seen."#]
    #[hook(
        side = "client",
        contract = "collect",
        out = "elements",
        context = "registration",
        fabric = "HudElementRegistry"
    )]
    fn register_hud_elements();
}
