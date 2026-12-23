//! The SDK of c666da0ce8 had `facing` in `ModContainer` and `ModEnergyBuffer`, and slot icons and
//! equipment slots in `Screen`; the API declares them by calls of its own now. A mod built with
//! that SDK keeps them.
use super::*;
use mod_api::wire::Wire;
use mod_api::wire::published;
use mod_api::{BlockKey, Registrar, RegistrationContext};

/// Makes the calls such a mod makes, by the bytes it sends.
struct OlderMod;
#[mod_api::__subscriptions]
impl Hooks for OlderMod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let keys = ["older:turned", "older:fixed"].map(|block| (block, r.block_key(block)));
        for (block, key) in keys {
            let facing = (block == "older:turned").then(|| "facing".to_owned());
            let container = published::ModContainer {
                slots: 3,
                faces: Default::default(),
                inputs: vec![0],
                outputs: vec![1],
                menu: None,
                facing: facing.clone(),
            };
            let energy = published::ModEnergyBuffer {
                capacity: 1000,
                max_insert: 10,
                max_extract: 20,
                insert_faces: [true, false, false, false, false, false],
                extract_faces: [false; 6],
                facing,
            };
            assert!(send(r, "block_container", key, container.clone()).is_empty());
            assert!(send(r, "block_energy", key, energy.clone()).is_empty());
            // Its first declaration of a block counts, with the facing or the lack of one in it.
            let facing = Some("axis".to_owned());
            let later = published::ModContainer {
                facing: facing.clone(),
                ..container
            };
            assert!(send(r, "block_container", key, later).is_empty());
            let later = published::ModEnergyBuffer { facing, ..energy };
            assert!(send(r, "block_energy", key, later).is_empty());
        }
        let book = r.recipe_book_type("older:book").unwrap();
        let mut bytes = Writer::for_revision(3);
        bytes.put("older:pot");
        bytes.put(&book);
        bytes.put("older:cooking");
        bytes.put(&mod_api::RecipeBookLayout::Furnace {
            input: 0,
            fuel: 1,
            result: 2,
        });
        bytes.put(&c666da0ce8::screen(Some(book)));
        let answer = ask("Registrar", "menu_recipe_book", bytes, |frame| {
            frame.set_registrar_mut(r)
        });
        let answer: Result<(), String> = Reader::for_revision(&answer, 3).take().unwrap();
        assert_eq!(answer, Ok(()));
    }
}

/// The screen types as that SDK declared them.
mod c666da0ce8 {
    #[derive(Clone, Debug, PartialEq, horizon_mod_api_macros::Wire)]
    pub struct ScreenSlot {
        pub position: [f32; 2],
        pub no_item_icon: Option<String>,
    }
    #[derive(Clone, Debug, PartialEq, horizon_mod_api_macros::Wire)]
    pub struct Screen {
        pub width: f32,
        pub height: f32,
        pub slots: Vec<Option<ScreenSlot>>,
        pub inventory_y: f32,
        pub inventory_x: f32,
        pub armor_x: f32,
        pub armor_y: f32,
        pub offhand_x: f32,
        pub offhand_y: f32,
        pub own_labels: bool,
        pub own_background: bool,
        pub recipe_book: Option<mod_api::RecipeBookTypeKey>,
        pub recipe_book_toggle: Option<[f32; 2]>,
    }
    pub fn screen(recipe_book: Option<mod_api::RecipeBookTypeKey>) -> Screen {
        let slot = |x, icon: Option<&str>| {
            Some(ScreenSlot {
                position: [x, 18.0],
                no_item_icon: icon.map(str::to_owned),
            })
        };
        Screen {
            width: 176.0,
            height: 166.0,
            slots: vec![
                slot(8.0, None),
                slot(26.0, Some("minecraft:container/slot/helmet")),
                slot(44.0, None),
            ],
            inventory_y: 84.0,
            inventory_x: 8.0,
            armor_x: 1.0,
            armor_y: 2.0,
            offhand_x: 3.0,
            offhand_y: 4.0,
            own_labels: true,
            own_background: false,
            recipe_book,
            recipe_book_toggle: None,
        }
    }
}

/// `Screen` as the SDKs before that one declared it.
mod before {
    #[derive(Clone, Debug, PartialEq, horizon_mod_api_macros::Wire)]
    pub struct Screen {
        pub width: f32,
        pub height: f32,
        pub slots: Vec<Option<[f32; 2]>>,
        pub inventory_y: f32,
        pub inventory_x: f32,
        pub own_labels: bool,
        pub own_background: bool,
        pub recipe_book: Option<mod_api::RecipeBookTypeKey>,
        pub recipe_book_toggle: Option<[f32; 2]>,
    }
}

/// What the game has of the icons and equipment slots in [`c666da0ce8::screen`].
fn extras() -> mod_api::ScreenExtras {
    mod_api::ScreenExtras::new()
        .slot_icon(1, "minecraft:container/slot/helmet")
        .equipment([1.0, 2.0], [3.0, 4.0])
}

fn layout<T: Wire>(revision: u32) -> u64 {
    mod_api::wire::layouts_of(revision, || T::layout(&mut Vec::new()))
}

#[test]
fn a_screen_an_older_mod_answers_keeps_its_icons_and_equipment_slots() {
    type Answer = Option<mod_api::Screen>;
    assert_eq!(layout::<Answer>(3), layout::<Option<c666da0ce8::Screen>>(3));
    assert_eq!(layout::<Answer>(2), layout::<Option<before::Screen>>(2));
    let sent = Some(c666da0ce8::screen(None));
    let mut bytes = Writer::for_revision(3);
    bytes.put(&sent);
    let bytes = bytes.into_bytes();
    let (again, beside) = published::answered_screen(|| {
        let screen: Answer = Reader::for_revision(&bytes, 3).take().unwrap();
        assert_eq!(
            screen.as_ref().unwrap().slots,
            [Some([8.0, 18.0]), Some([26.0, 18.0]), Some([44.0, 18.0])]
        );
        // The next mod asked about the same screen gets all of it.
        let mut again = Writer::for_revision(3);
        again.put(&screen);
        again.into_bytes()
    });
    assert_eq!(beside, Some(extras()));
    let again: Option<c666da0ce8::Screen> = Reader::for_revision(&again, 3).take().unwrap();
    assert_eq!(again, sent);

    // A mod from before sends positions alone, so the menu's registration counts.
    let before = before::Screen {
        width: 176.0,
        height: 166.0,
        slots: vec![Some([8.0, 18.0]), None],
        inventory_y: 84.0,
        inventory_x: 8.0,
        own_labels: true,
        own_background: false,
        recipe_book: None,
        recipe_book_toggle: Some([5.0, 6.0]),
    };
    let mut bytes = Writer::for_revision(2);
    bytes.put(&Some(before));
    let bytes = bytes.into_bytes();
    let (screen, beside) = published::answered_screen(|| -> Answer {
        Reader::for_revision(&bytes, 2).take().unwrap()
    });
    let screen = screen.unwrap();
    assert_eq!(screen.slots, [Some([8.0, 18.0]), None]);
    assert_eq!(screen.recipe_book_toggle, Some([5.0, 6.0]));
    assert_eq!(beside, None);
}

fn send(r: &mut dyn Registrar, call: &str, key: BlockKey, sent: impl Wire) -> Vec<u8> {
    // The published SDK is of wire revision 3.
    let mut bytes = Writer::for_revision(3);
    bytes.put(&key);
    bytes.put(&sent);
    ask("Registrar", call, bytes, |frame| frame.set_registrar_mut(r))
}

fn ask(
    owner: &str,
    call: &str,
    bytes: Writer,
    resource: impl FnOnce(&mut boundary::Frame),
) -> Vec<u8> {
    let module = WasmMod::default();
    let mut cx = Box::new(boundary::Cx::default());
    let mut frame = boundary::Frame::default();
    resource(&mut frame);
    cx.frames.push(frame);
    cx.module = &module;
    let pointer = &mut *cx as *mut boundary::Cx;
    let _root = unsafe { boundary::resource_scope(pointer, true) };
    let _scope = unsafe { boundary::resource_scope(pointer, false) };
    let id = boundary::import_id(owner, call).unwrap();
    let mut out = Writer::for_revision(3);
    unsafe { boundary::serve(id, pointer, bytes.bytes(), &mut out) }.unwrap();
    out.into_bytes()
}

struct World;
impl mod_api::Host for World {}
mod_api::impl_host_areas!(World);

#[test]
fn what_an_older_mod_declares_in_its_types_reaches_the_calls_of_today() {
    let mods: mod_api::Mods = vec![mod_api::ModEntry::new("older", Box::new(OlderMod))].into();
    mod_api::__private::install(mods.clone());
    mod_api::__private::part_tests::install_parts_fixture(&mods).unwrap();
    use mod_api::__private::parts_installation as installed;
    let screen = mod_api::RecipeBookLayout::registered_screen("older:pot").unwrap();
    assert_eq!(screen.slots[1], Some([26.0, 18.0]));
    assert_eq!(installed::menu_screen_extras("older:pot"), extras());
    let container = installed::block_container("older:turned").unwrap();
    assert_eq!((container.slots, container.outputs), (3, vec![1]));
    let energy = installed::block_energy("older:turned").unwrap();
    assert_eq!((energy.max_insert, energy.max_extract), (10, 20));
    for (block, facing) in [("older:turned", Some("facing")), ("older:fixed", None)] {
        assert_eq!(installed::block_container_facing(block).as_deref(), facing);
        assert_eq!(installed::block_energy_facing(block).as_deref(), facing);
        // And it reads its declarations back as it made them.
        let read = |call: &str| {
            let mut bytes = Writer::for_revision(3);
            bytes.put(block);
            ask("CapabilityProviders", call, bytes, |frame| {
                frame.set_host(&World)
            })
        };
        let answer = read("block_container");
        let answer: Option<published::ModContainer> =
            Reader::for_revision(&answer, 3).take().unwrap();
        assert_eq!(answer.unwrap().facing.as_deref(), facing);
        let answer = read("block_energy");
        let answer: Option<published::ModEnergyBuffer> =
            Reader::for_revision(&answer, 3).take().unwrap();
        assert_eq!(answer.unwrap().facing.as_deref(), facing);
    }
}

/// A mod built with today's SDK, whose storage crosses in the same form.
pub(super) struct TurnedStorageHooks;
impl TurnedStorageHooks {
    pub(super) fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for block in ["wire_test:turned", "wire_test:fixed"] {
            let key = r.block_key(block);
            r.block_container(&key, Default::default());
            r.block_energy(&key, Default::default());
            if block == "wire_test:turned" {
                r.block_container_facing(&key, "facing");
                r.block_energy_facing(&key, "axis");
            }
        }
    }
}

#[test]
fn what_a_mod_of_today_names_after_its_storage_turns_it() {
    mod_api::__private::initialize().unwrap();
    let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    install_counter();
    use mod_api::__private::parts_installation as installed;
    let facings = |block| {
        assert!(installed::block_container(block).is_some());
        assert!(installed::block_energy(block).is_some());
        (
            installed::block_container_facing(block),
            installed::block_energy_facing(block),
        )
    };
    let named = |property: &str| Some(property.to_owned());
    assert_eq!(
        facings("wire_test:turned"),
        (named("facing"), named("axis"))
    );
    assert_eq!(facings("wire_test:fixed"), (None, None));
}
