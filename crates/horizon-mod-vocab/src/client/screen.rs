//! Mod container screen geometry and empty-slot GUI icons.

/// What a mod's own menu type shows beside its [`Screen`], declared once with
/// `Registrar::menu_screen_extras`: icons in its empty slots, and where the player's armour and
/// off-hand slots are.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
#[derive(horizon_mod_api_macros::Wire)]
pub struct ScreenExtras {
    /// By menu slot, the GUI sprite id (such as `minecraft:container/slot/helmet` or
    /// `mymod:container/slot/upgrade`) drawn at 16 × 16 when the shown slot has no item
    /// (`Slot.getNoItemIcon`). Resolved against the client GUI atlas when the screen opens; an
    /// unknown id refuses the screen with a diagnostic before drawing.
    pub slot_icons: Vec<Option<String>>,
    /// The top left of the armour column (head to feet, 18 GUI pixels apart), in GUI pixels
    /// relative to the screen origin, when the menu declares `player_equipment`.
    pub armor: [f32; 2],
    /// The top left of the off-hand slot when the menu declares `player_equipment`.
    pub offhand: [f32; 2],
}

impl ScreenExtras {
    /// No icons, and the equipment slots at the screen's origin.
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw GUI sprite `sprite` in menu slot `slot` while it is empty.
    pub fn slot_icon(mut self, slot: usize, sprite: impl Into<String>) -> Self {
        if self.slot_icons.len() <= slot {
            self.slot_icons.resize(slot + 1, None);
        }
        self.slot_icons[slot] = Some(sprite.into());
        self
    }

    /// Place the player's armour column and off-hand slot.
    pub fn equipment(mut self, armor: [f32; 2], offhand: [f32; 2]) -> Self {
        self.armor = armor;
        self.offhand = offhand;
        self
    }
}

/// A mod block's screen over its menu (`screen`): its size, where
/// each of the container's slots is (`Slot.x`, `Slot.y`; none hides the
/// slot, and so do slots past the list; the server's menu does not have a
/// hidden slot either, so clicks and shift-clicks skip it), and the player inventory's first
/// row (vanilla's is 84; the hotbar is 58 below it) and left column, from
/// its top left. Empty-slot icons and the player's equipment slots are [`ScreenExtras`].
#[derive(Clone, Debug, Default, PartialEq)]
// exhaustive: mods build it with a literal, some without `..Default::default()`, so a new field
// breaks them all: put it in `ScreenExtras`
#[derive(horizon_mod_api_macros::Wire)]
#[wire(via = crate::wire::published::Screen)]
pub struct Screen {
    /// Vanilla's container screens are 176 wide.
    pub width: f32,
    /// The screen's height in GUI pixels; vanilla's is 166.
    pub height: f32,
    /// Each menu slot's top-left (x, y), or `None` to hide it.
    pub slots: Vec<Option<[f32; 2]>>,
    /// The y of the player inventory's first row; vanilla's is 84.
    pub inventory_y: f32,
    /// The inventory's left column (vanilla's is 8).
    pub inventory_x: f32,
    /// The mod draws the title and the "Inventory" label itself
    /// (`screen_draw`); Horizon leaves them out.
    pub own_labels: bool,
    /// The mod draws its own background (`screen_draw`), so Horizon
    /// leaves out the plain panel and the slot frames.
    pub own_background: bool,
    /// The registered recipe book hosted beside this menu. Its declarations must
    /// target this menu; no panel is enabled until authoritative settings arrive.
    /// Leaving this unset keeps the screen without a recipe book.
    pub recipe_book: Option<crate::RecipeBookTypeKey>,
    /// Optional 20 × 18 recipe-book toggle position relative to this menu.
    /// The screen author reserves this area, as vanilla screen templates do.
    /// Without an anchor the engine uses an external gutter; if none fits,
    /// the book is refused with a diagnostic while the menu remains usable.
    pub recipe_book_toggle: Option<[f32; 2]>,
}
