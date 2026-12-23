//! Types that cross as a published SDK declared them though the API has another shape now, and
//! the calls the game serves for them. A mod of any SDK keeps its calls that way; the generated
//! host glue calls these in place of the method (`PUBLISHED_FORMS` in the generator's wire/mod.rs).
use crate::parts::{
    DefaultCapabilitiesCapabilityProviders, DefaultCapabilitiesRegistrar, MenusRegistrar,
};
use crate::wire::{Reader, Wire, WireError, Writer, layout_knows};
use std::cell::RefCell;

/// [`crate::ModContainer`] with the `facing` the SDK of c666da0ce8 had in it. A block's facing is
/// [`DefaultCapabilitiesRegistrar::block_container_facing`] now, so a mod of today sends none.
#[derive(Clone, Debug, Default, PartialEq, horizon_mod_api_macros::Wire)]
// exhaustive: it stays as a published SDK had it
pub struct ModContainer {
    pub slots: usize,
    pub faces: [Vec<usize>; 6],
    pub inputs: Vec<usize>,
    pub outputs: Vec<usize>,
    pub menu: Option<String>,
    #[wire(since = 3, absent = None)]
    pub facing: Option<String>,
}

impl From<&crate::ModContainer> for ModContainer {
    fn from(now: &crate::ModContainer) -> Self {
        let now = now.clone();
        Self {
            slots: now.slots,
            faces: now.faces,
            inputs: now.inputs,
            outputs: now.outputs,
            menu: now.menu,
            facing: None,
        }
    }
}

impl From<ModContainer> for crate::ModContainer {
    fn from(sent: ModContainer) -> Self {
        Self {
            slots: sent.slots,
            faces: sent.faces,
            inputs: sent.inputs,
            outputs: sent.outputs,
            menu: sent.menu,
        }
    }
}

/// [`crate::ModEnergyBuffer`] with the `facing` the SDK of c666da0ce8 had in it, now
/// [`DefaultCapabilitiesRegistrar::block_energy_facing`].
#[derive(Clone, Debug, Default, PartialEq, horizon_mod_api_macros::Wire)]
// exhaustive: it stays as a published SDK had it
pub struct ModEnergyBuffer {
    pub capacity: i32,
    pub max_insert: i32,
    pub max_extract: i32,
    pub insert_faces: [bool; 6],
    pub extract_faces: [bool; 6],
    #[wire(since = 3, absent = None)]
    pub facing: Option<String>,
}

impl From<&crate::ModEnergyBuffer> for ModEnergyBuffer {
    fn from(now: &crate::ModEnergyBuffer) -> Self {
        Self {
            capacity: now.capacity,
            max_insert: now.max_insert,
            max_extract: now.max_extract,
            insert_faces: now.insert_faces,
            extract_faces: now.extract_faces,
            facing: None,
        }
    }
}

impl From<ModEnergyBuffer> for crate::ModEnergyBuffer {
    fn from(sent: ModEnergyBuffer) -> Self {
        Self {
            capacity: sent.capacity,
            max_insert: sent.max_insert,
            max_extract: sent.max_extract,
            insert_faces: sent.insert_faces,
            extract_faces: sent.extract_faces,
        }
    }
}

/// `Registrar::block_container` as a wasm mod makes it.
pub fn registrar_block_container(
    registrar: &mut (impl DefaultCapabilitiesRegistrar + ?Sized),
    block: &crate::BlockKey,
    sent: ModContainer,
) {
    let facing = sent.facing.clone();
    registrar.block_container(block, sent.into());
    if let Some(property) = facing {
        registrar.block_container_facing(block, &property);
    }
}

/// `Registrar::block_energy` as a wasm mod makes it.
pub fn registrar_block_energy(
    registrar: &mut (impl DefaultCapabilitiesRegistrar + ?Sized),
    block: &crate::BlockKey,
    sent: ModEnergyBuffer,
) {
    let facing = sent.facing.clone();
    registrar.block_energy(block, sent.into());
    if let Some(property) = facing {
        registrar.block_energy_facing(block, &property);
    }
}

/// `CapabilityProviders::block_container` as a wasm mod asks it.
pub fn capability_providers_block_container(
    providers: &(impl DefaultCapabilitiesCapabilityProviders + ?Sized),
    block: &str,
) -> Option<ModContainer> {
    let mut answer = ModContainer::from(&providers.block_container(block)?);
    answer.facing = providers.block_container_facing(block);
    Some(answer)
}

/// `CapabilityProviders::block_energy` as a wasm mod asks it.
pub fn capability_providers_block_energy(
    providers: &(impl DefaultCapabilitiesCapabilityProviders + ?Sized),
    block: &str,
) -> Option<ModEnergyBuffer> {
    let mut answer = ModEnergyBuffer::from(&providers.block_energy(block)?);
    answer.facing = providers.block_energy_facing(block);
    Some(answer)
}

/// One slot of a [`Screen`] as the SDK of c666da0ce8 had it.
#[derive(Clone, Debug, Default, PartialEq, horizon_mod_api_macros::Wire)]
// exhaustive: it stays as a published SDK had it
pub struct ScreenSlot {
    pub position: [f32; 2],
    pub no_item_icon: Option<String>,
}

/// A [`ScreenSlot`] from wire revision 3 on; the SDKs before sent the position alone.
#[derive(Clone, Debug, Default, PartialEq)]
// no wire: written by hand below, as it crosses in two forms.
// exhaustive: it stays as the published SDKs had it
pub struct ScreenSlotOrPosition(pub ScreenSlot);

impl Wire for ScreenSlotOrPosition {
    const LAYOUT_SEED: u64 = ScreenSlot::LAYOUT_SEED;
    fn layout(visiting: &mut Vec<&'static str>) -> u64 {
        if layout_knows(3) {
            ScreenSlot::layout(visiting)
        } else {
            <[f32; 2]>::layout(visiting)
        }
    }
    const MIN: usize = <[f32; 2]>::MIN;
    fn put(&self, out: &mut Writer) {
        if out.knows(3) {
            self.0.put(out);
        } else {
            self.0.position.put(out);
        }
    }
    fn take(input: &mut Reader<'_>) -> Result<Self, WireError> {
        Ok(Self(if input.knows(3) {
            input.take()?
        } else {
            ScreenSlot {
                position: input.take()?,
                no_item_icon: None,
            }
        }))
    }
}

/// [`crate::Screen`] with the slot icons and equipment slots the SDK of c666da0ce8 had in it, now
/// [`crate::ScreenExtras`].
#[derive(Clone, Debug, Default, PartialEq, horizon_mod_api_macros::Wire)]
// exhaustive: it stays as a published SDK had it
pub struct Screen {
    pub width: f32,
    pub height: f32,
    pub slots: Vec<Option<ScreenSlotOrPosition>>,
    pub inventory_y: f32,
    pub inventory_x: f32,
    #[wire(since = 3, absent = 0.0)]
    pub armor_x: f32,
    #[wire(since = 3, absent = 0.0)]
    pub armor_y: f32,
    #[wire(since = 3, absent = 0.0)]
    pub offhand_x: f32,
    #[wire(since = 3, absent = 0.0)]
    pub offhand_y: f32,
    pub own_labels: bool,
    pub own_background: bool,
    pub recipe_book: Option<crate::RecipeBookTypeKey>,
    pub recipe_book_toggle: Option<[f32; 2]>,
}

thread_local! {
    /// What came in the last [`Screen`] a wasm mod answered a screen hook with. The hook's own
    /// type has no place for it, so it waits here for [`answered_screen`].
    static ANSWERED: RefCell<crate::ScreenExtras> = RefCell::default();
}

/// Runs `ask`, which has mods lay out a screen, and gives what an answer had beside the
/// [`crate::Screen`], or none if it had nothing.
pub fn answered_screen<R>(ask: impl FnOnce() -> R) -> (R, Option<crate::ScreenExtras>) {
    ANSWERED.take();
    let answer = ask();
    let extras = ANSWERED.take();
    (
        answer,
        (extras != crate::ScreenExtras::new()).then_some(extras),
    )
}

impl Screen {
    /// The parts today's API has it in.
    fn split(self) -> (crate::Screen, crate::ScreenExtras) {
        let mut extras = crate::ScreenExtras::new().equipment(
            [self.armor_x, self.armor_y],
            [self.offhand_x, self.offhand_y],
        );
        let mut slots = Vec::with_capacity(self.slots.len());
        for (index, slot) in self.slots.into_iter().enumerate() {
            slots.push(slot.map(|ScreenSlotOrPosition(slot)| {
                if let Some(icon) = slot.no_item_icon {
                    extras.slot_icons.resize(index + 1, None);
                    extras.slot_icons[index] = Some(icon);
                }
                slot.position
            }));
        }
        let screen = crate::Screen {
            width: self.width,
            height: self.height,
            slots,
            inventory_y: self.inventory_y,
            inventory_x: self.inventory_x,
            own_labels: self.own_labels,
            own_background: self.own_background,
            recipe_book: self.recipe_book,
            recipe_book_toggle: self.recipe_book_toggle,
        };
        (screen, extras)
    }
}

/// A screen an earlier mod laid out goes to the next one with what came beside it.
impl From<&crate::Screen> for Screen {
    fn from(now: &crate::Screen) -> Self {
        let now = now.clone();
        let extras = ANSWERED.with_borrow(Clone::clone);
        let mut icons = extras.slot_icons.into_iter();
        let slots = now.slots.into_iter().map(|slot| {
            let no_item_icon = icons.next().flatten();
            slot.map(|position| {
                ScreenSlotOrPosition(ScreenSlot {
                    position,
                    no_item_icon,
                })
            })
        });
        Self {
            width: now.width,
            height: now.height,
            slots: slots.collect(),
            inventory_y: now.inventory_y,
            inventory_x: now.inventory_x,
            armor_x: extras.armor[0],
            armor_y: extras.armor[1],
            offhand_x: extras.offhand[0],
            offhand_y: extras.offhand[1],
            own_labels: now.own_labels,
            own_background: now.own_background,
            recipe_book: now.recipe_book,
            recipe_book_toggle: now.recipe_book_toggle,
        }
    }
}

impl From<Screen> for crate::Screen {
    fn from(sent: Screen) -> Self {
        let (screen, extras) = sent.split();
        ANSWERED.set(extras);
        screen
    }
}

/// `Registrar::menu_recipe_book` as a wasm mod makes it.
pub fn registrar_menu_recipe_book(
    registrar: &mut (impl MenusRegistrar + ?Sized),
    menu: &str,
    book: &crate::RecipeBookTypeKey,
    recipe_type: &str,
    layout: crate::RecipeBookLayout,
    sent: Screen,
) -> Result<(), String> {
    let (screen, extras) = sent.split();
    registrar.menu_recipe_book(menu, book, recipe_type, layout, screen)?;
    if extras != crate::ScreenExtras::new() {
        registrar.menu_screen_extras(menu, extras);
    }
    Ok(())
}
