use super::*;
use crate::adapter::pinned_ids::data_component_type::CONTAINER;
use crate::{
    adapter::ServerVersion,
    buf::{Codec, Reader, Writer},
    item::{DelimitedSlot, Template},
};

#[test]
fn a_stand_in_keeps_its_name_and_comes_back_as_the_real_item() {
    let ids = ServerVersion::V26_3.ids().unwrap();
    let key = "block.minecraft.snow_bricks";
    let snow_bricks = LACKED_NAMES.iter().find(|n| n.1 == key).unwrap().0;
    let real = Stack::new(snow_bricks, 6);
    let mut sent = Writer::new();
    {
        let _down = ids::renumbering(ids, Way::Down);
        DelimitedSlot::write(&Some(real.clone()), &mut sent);
    }
    let _up = ids::renumbering(ids, Way::Up);
    let marked = DelimitedSlot::read(&mut Reader::new(&sent.data))
        .unwrap()
        .expect("a stand-in, not an empty slot");
    assert_ne!(marked.item, snow_bricks);
    assert_eq!(
        marked.component(ITEM_NAME),
        Some(&Component::Text(name(key, "Snow Bricks")))
    );
    let _restoring = Restoring::start();
    let back = DelimitedSlot::read(&mut Reader::new(&sent.data))
        .unwrap()
        .unwrap();
    assert_eq!(back, real);
}

#[test]
fn a_stand_in_inside_a_container_comes_back_too() {
    let ids = ServerVersion::V26_3.ids().unwrap();
    let slab = LACKED_NAMES
        .iter()
        .find(|n| n.1 == "block.minecraft.calcite_slab")
        .unwrap()
        .0;
    // A shulker box's contents: one slot, holding three calcite slabs.
    let mut contents = Writer::new();
    contents.varint(1);
    contents.bool(true);
    Template::write(&Stack::new(slab, 3), &mut contents);
    let mut boxed = Stack::new(1, 1);
    boxed.added = vec![(CONTAINER, Component::Raw(contents.data.clone()))];
    let mut sent = Writer::new();
    {
        let _down = ids::renumbering(ids, Way::Down);
        DelimitedSlot::write(&Some(boxed), &mut sent);
    }
    let _up = ids::renumbering(ids, Way::Up);
    let _restoring = Restoring::start();
    let back = DelimitedSlot::read(&mut Reader::new(&sent.data))
        .unwrap()
        .unwrap();
    assert_eq!(
        back.component(CONTAINER),
        Some(&Component::Raw(contents.data))
    );
}

#[test]
fn a_text_naming_a_new_mob_gets_its_english_name_and_loses_the_hover() {
    let ids = ServerVersion::V26_3.ids().unwrap();
    let string = |value: &str| Tag::String(java(value));
    let compound = |entries: &[(&str, Tag)]| {
        let mut out = Compound::default();
        for (key, value) in entries {
            out.insert(java(key), value.clone());
        }
        Tag::Compound(out)
    };
    let hover =
        |entity: &str| compound(&[("action", string("show_entity")), ("id", string(entity))]);
    let key = "entity.minecraft.frostbite";
    let mut message = Tag::List(vec![
        compound(&[
            ("translate", string(key)),
            ("hover_event", hover("minecraft:frostbite")),
        ]),
        compound(&[("hover_event", hover("minecraft:pig"))]),
    ]);
    text_down(ids, &mut message);
    assert_eq!(
        message,
        Tag::List(vec![
            name(key, "Frostbite"),
            compound(&[("hover_event", hover("minecraft:pig"))]),
        ])
    );
}

/// A stack the server named itself keeps that name through the creative round trip, whether or not it had the
/// fallback the client is sent.
#[test]
fn a_name_the_stack_already_had_comes_back_as_it_was() {
    let ids = ServerVersion::V26_3.ids().unwrap();
    let key = "block.minecraft.snow_bricks";
    let snow_bricks = LACKED_NAMES.iter().find(|n| n.1 == key).unwrap().0;
    let mut bare = Compound::default();
    bare.insert(java("translate"), Tag::String(java(key)));
    let mut styled = bare.clone();
    styled.insert(java("color"), Tag::String(java("red")));
    for own in [
        name(key, "Snow Bricks"),
        Tag::Compound(bare),
        Tag::Compound(styled),
    ] {
        let mut real = Stack::new(snow_bricks, 1);
        real.added = vec![(ITEM_NAME, Component::Text(own))];
        let mut sent = Writer::new();
        {
            let _down = ids::renumbering(ids, Way::Down);
            DelimitedSlot::write(&Some(real.clone()), &mut sent);
        }
        let _up = ids::renumbering(ids, Way::Up);
        let _restoring = Restoring::start();
        let back = DelimitedSlot::read(&mut Reader::new(&sent.data))
            .unwrap()
            .unwrap();
        assert_eq!(back, real);
    }
}
