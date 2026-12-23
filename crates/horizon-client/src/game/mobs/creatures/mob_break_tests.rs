//! `Level.destroyBlock(pos, true, mob)`, as a wither breaks blocks: the drops
//! copy from the block entity, and a container spills what it held.
use super::{MobEvent, SpawnSite};
use crate::game::native_entity_refs::tests::with_game;
use horizon_client::items::ItemStack;
use horizon_core::nbt::Tag;
use std::sync::Arc;

#[test]
#[ignore = "daily"]
fn a_block_a_wither_breaks_drops_what_its_block_entity_holds() {
    with_game(|game| {
        game.options.dedicated = Some(Vec::new());
        game.set_allow_commands(true);
        game.build_registries();
        game.world
            .chunks
            .insert((0, 0), Arc::new(horizon_client::chunk::Chunk::empty(0, 0)));
        let wither = game
            .spawn_mob(
                "minecraft:wither",
                [2.5, 70.0, 2.5],
                false,
                SpawnSite::Plain,
            )
            .unwrap();
        let mut break_block = |block: &str| -> Vec<ItemStack> {
            assert!(game.run_command(&format!("setblock 8 64 8 {block}")));
            game.dropped.clear();
            game.handle_mob_events(vec![MobEvent::BreakBlock {
                pos: [8, 64, 8],
                drop: true,
                by: Some(wither),
                breaker: None,
            }])
            .unwrap();
            assert_eq!(game.world.block(8, 64, 8), game.world.air);
            game.dropped.iter().map(|d| d.stack.clone()).collect()
        };
        let named = |stack: &ItemStack| {
            let name = stack.data().and_then(|d| d.custom_name.as_ref());
            name == Some(&Tag::String("Loot".into()))
        };
        let held = |stack: &ItemStack| -> Vec<(u8, String, u32)> {
            let slots = stack.data().map(|d| d.container.iter());
            slots
                .into_iter()
                .flatten()
                .map(|(slot, s)| (*slot, s.item.to_string(), s.count))
                .collect()
        };

        // A shulker box keeps its contents, name and lock in its own drop.
        let boxes = break_block(
            r#"minecraft:shulker_box{CustomName:"Loot",lock:{items:"minecraft:tripwire_hook"},Items:[{Slot:3b,id:"minecraft:diamond",count:5}]}"#,
        );
        assert_eq!(boxes.len(), 1, "{boxes:?}");
        assert_eq!(&*boxes[0].item, "minecraft:shulker_box");
        assert_eq!(held(&boxes[0]), [(3, "minecraft:diamond".to_owned(), 5)]);
        assert!(named(&boxes[0]), "{:?}", boxes[0]);
        let lock = Tag::compound([("items", Tag::String("minecraft:tripwire_hook".into()))]);
        let kept = boxes[0].data().and_then(|d| d.other("minecraft:lock"));
        assert_eq!(kept, Some(&lock), "{:?}", boxes[0]);

        // A chest spills its contents and names its own drop.
        let drops = break_block(
            r#"minecraft:chest{CustomName:"Loot",Items:[{Slot:0b,id:"minecraft:diamond",count:5}]}"#,
        );
        let diamonds: u32 = drops
            .iter()
            .filter(|s| &*s.item == "minecraft:diamond")
            .map(|s| s.count)
            .sum();
        assert_eq!(diamonds, 5, "{drops:?}");
        let chests: Vec<_> = drops
            .iter()
            .filter(|s| &*s.item == "minecraft:chest")
            .collect();
        assert_eq!(chests.len(), 1, "{drops:?}");
        assert!(named(chests[0]), "{drops:?}");

        // A decorated pot keeps its sherds, a banner its layers.
        let pots = break_block(
            r#"minecraft:decorated_pot{sherds:{left:"minecraft:angler_pottery_sherd"}}"#,
        );
        assert_eq!(pots.len(), 1, "{pots:?}");
        let sides = pots[0].data().and_then(|d| d.pot_decorations.as_ref());
        assert!(
            format!("{sides:?}").contains("angler_pottery_sherd"),
            "{:?}",
            pots[0]
        );
        let banners = break_block(
            r#"minecraft:white_banner{patterns:[{pattern:"minecraft:creeper",color:"lime"}]}"#,
        );
        assert_eq!(banners.len(), 1, "{banners:?}");
        let layers = banners[0]
            .data()
            .and_then(|d| d.other("minecraft:banner_patterns"));
        assert!(
            format!("{:?}{layers:?}", banners[0]).contains("creeper"),
            "{:?}",
            banners[0]
        );
    });
}
