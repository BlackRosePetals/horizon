//! Source as mods published for 26.3 wrote it. A change that stops it compiling stops those
//! mods: give what is new a name of its own.
use crate::parts::*;
use crate::{ENERGY, ITEMS, ModContainer, ModEnergyBuffer, ModEntry, RegistrationContext, Screen};

/// Every field, with no `..Default::default()`.
struct Literals;
#[mod_api::__subscriptions]
impl Hooks for Literals {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let press = r.block_key("old:press");
        r.block_container(
            &press,
            ModContainer {
                slots: 2,
                faces: std::array::from_fn(|_| vec![0, 1]),
                inputs: vec![0],
                outputs: vec![1],
                menu: Some("old:press".to_owned()),
            },
        );
        r.block_energy(
            &press,
            ModEnergyBuffer {
                capacity: 1000,
                max_insert: 100,
                max_extract: 0,
                insert_faces: [true; 6],
                extract_faces: [false; 6],
            },
        );
        assert!(r.is_block_capability_registered(&ITEMS, &press));
        assert!(r.is_block_capability_registered(&ENERGY, &press));
    }
}

#[test]
fn full_struct_literals_compile_and_register() {
    let mods: crate::Mods = vec![ModEntry::new("old", Box::new(Literals))].into();
    crate::__private::part_tests::install_parts_fixture(&mods).unwrap();
    let screen = Screen {
        width: 176.0,
        height: 166.0,
        slots: vec![Some([8.0, 18.0]), None],
        inventory_y: 84.0,
        inventory_x: 8.0,
        own_labels: false,
        own_background: false,
        recipe_book: None,
        recipe_book_toggle: None,
    };
    assert_eq!(screen.slots[0], Some([8.0, 18.0]));
}
