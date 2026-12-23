//! Recipe placement refuses a recipe that does not fit the open grid: a 3x3
//! recipe in the inventory's 2x2 grid moves nothing, and places in the
//! crafting table's 3x3 grid.

use super::*;
use crate::crafting::{Ingredient, Recipe, Template};
use crate::menu::place::PostPlace;

/// A shaped 3x3 recipe of nine logs that makes nine planks.
fn three_by_three() -> Recipes {
    let mut recipes = Recipes::empty();
    let cells = vec![Some(Ingredient::of(vec!["test:log".into()])); 9];
    recipes.crafting.push((
        "big".into(),
        Recipe::Shaped {
            width: 3,
            height: 3,
            cells,
            result: Template {
                item: Some("test:planks".into()),
                count: 9,
                damage: 0,
                extra: None,
                components: None,
            },
        },
    ));
    recipes
}

#[test]
fn a_three_by_three_recipe_does_not_place_in_the_inventory_grid() {
    bare_env(|base| {
        let recipes = three_by_three();
        let env = Env {
            recipes: &recipes,
            ..*base
        };
        let slots = |menu: &Menu| {
            (0..menu.slot_count())
                .map(|s| menu.slot(s).cloned())
                .collect::<Vec<_>>()
        };
        let mut inventory = Menu::new(Kind::Inventory);
        inventory.set_player_item(0, Some(ItemStack::new("test:log", 9)));
        let before = slots(&inventory);
        assert_eq!(
            inventory.place_recipe(&env, "minecraft:big", false, false, None),
            PostPlace::Nothing
        );
        assert_eq!(slots(&inventory), before, "nothing moved in the 2x2 grid");

        // The same recipe places fully in the crafting table's 3x3 grid.
        let mut table = Menu::new(Kind::Crafting);
        table.set_player_item(0, Some(ItemStack::new("test:log", 9)));
        assert_eq!(
            table.place_recipe(&env, "minecraft:big", false, false, None),
            PostPlace::Nothing
        );
        let placed: Vec<_> = (1..=9)
            .map(|s| table.slot(s).map(|s| (&*s.item, s.count)))
            .collect();
        assert!(
            placed.iter().all(|s| *s == Some(("test:log", 1))),
            "the 3x3 grid is filled: {placed:?}"
        );
        assert_eq!(table.player_item(0), None);
        assert_eq!(
            table.slot(0).map(|s| (&*s.item, s.count)),
            Some(("test:planks", 9))
        );
    });
}
