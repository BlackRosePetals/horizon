use super::*;

#[test]
fn a_take_is_what_left_a_slot() {
    let stone = |n| Some(ItemStack::new("minecraft:stone", n));
    let dirt = Some(ItemStack::new("minecraft:dirt", 1));
    let before = [stone(10), stone(10), stone(10), None, stone(5)];
    let after = [stone(4), None, dirt.clone(), stone(3), stone(8)];
    let takes = slot_takes(&before, &after);
    let told: Vec<_> = takes
        .iter()
        .map(|(slot, taken, left)| (*slot, taken.count, left.as_ref().map(|l| l.count)))
        .collect();
    assert_eq!(told, [(0, 6, Some(4)), (1, 10, None), (2, 10, Some(1))]);
}

#[test]
fn external_personal_slots_include_equipment_only_when_declared() {
    let stack = |item: &str| Some(ItemStack::new(item, 1));
    let mut inventory = vec![None; 36];
    inventory[9] = stack("minecraft:stone");
    inventory[0] = stack("minecraft:dirt");
    let armor = [
        stack("minecraft:iron_helmet"),
        None,
        None,
        stack("minecraft:iron_boots"),
    ];
    let offhand = stack("minecraft:shield");
    let item = |own, equipment, slot| {
        external_personal_stack(&inventory, &armor, &offhand, own, equipment, slot)
            .map(|s| &*s.item)
    };
    // Two container slots: inventory follows at 2..38, equipment at 38..43.
    assert_eq!(item(2, false, 2), Some("minecraft:stone"));
    assert_eq!(item(2, false, 29), Some("minecraft:dirt"));
    assert_eq!(item(2, true, 38), Some("minecraft:iron_helmet"));
    assert_eq!(item(2, true, 39), None);
    assert_eq!(item(2, true, 41), Some("minecraft:iron_boots"));
    assert_eq!(item(2, true, 42), Some("minecraft:shield"));
    assert_eq!(item(2, false, 38), None);
    assert_eq!(item(2, false, 42), None);
    assert_eq!(item(2, true, 43), None);
    assert_eq!(item(2, true, 1), None);
    assert!(external_is_personal(2, true, 42));
    assert!(external_is_personal(2, false, 37));
    assert!(!external_is_personal(2, false, 42));
    assert!(!external_is_personal(2, true, 43));
    assert!(!external_is_personal(2, true, 1));
}

#[test]
fn a_bundle_filled_in_its_slot_is_not_a_take() {
    let empty = ItemStack::new("minecraft:bundle", 1);
    let mut filled = empty.clone();
    filled.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 3)];
    let (before, after) = ([Some(empty.clone())], [Some(filled.clone())]);
    assert!(slot_takes(&before, &after).is_empty());
    assert!(slot_takes(&after, &before).is_empty());
}
