use super::super::native_guest_turn_tests::with_guests;
use horizon_client::{items::ItemStack, lan::menu::Slots};
use mod_api::MenuReplace;

/// A hopper's menu has five slots and a dispenser's nine, each padded or cut to its size, as a
/// native menu the mods answer: its type's name, size and items are exactly these.
#[test]
#[ignore = "daily"]
fn a_hopper_and_a_dispenser_menu_have_their_own_slot_counts() {
    with_guests(|game| {
        let title = || horizon_client::text::Text::literal("t");
        let stone = || Some(ItemStack::new("minecraft:stone", 2));
        let w = game
            .open_hopper_menu(12, title(), vec![stone(); 7], MenuReplace::CloseFirst)
            .unwrap();
        let guest = &game.lan.as_ref().unwrap().hub.guests[0];
        let menu = guest.menu.as_ref().unwrap();
        assert_eq!(
            (menu.window, &*menu.registry_id, menu.size, menu.slots),
            (w, "minecraft:hopper", 5, Slots::Native)
        );
        assert_eq!(guest.native_menu, vec![stone(); 5]);
        game.open_dispenser_menu(12, title(), vec![stone()], MenuReplace::CloseFirst)
            .unwrap();
        let guest = &game.lan.as_ref().unwrap().hub.guests[0];
        let menu = guest.menu.as_ref().unwrap();
        assert_eq!(
            (&*menu.registry_id, menu.size),
            ("minecraft:generic_3x3", 9)
        );
        let mut nine = vec![None; 9];
        nine[0] = stone();
        assert_eq!(guest.native_menu, nine);
        assert_eq!(
            game.open_hopper_menu(99, title(), Vec::new(), MenuReplace::CloseFirst),
            None
        );
    });
}
