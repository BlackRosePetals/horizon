#[test]
fn derive_shapes_roundtrip_with_golden_bytes() {
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    struct Named {
        x: u32,
        text: String,
    }
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    struct Tuple(u32);
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    struct Unit;
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    enum Plain {
        First = 7,
        Second = 9,
    }
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    enum Payload {
        Unit,
        Tuple(u8),
        Named { value: u32 },
    }
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    struct Generic<T> {
        value: T,
    }
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    struct Recursive {
        children: Vec<Recursive>,
    }
    fn check<T: super::Wire + std::fmt::Debug + PartialEq>(value: T, bytes: &[u8]) {
        let mut out = super::Writer::new();
        out.put(&value);
        assert_eq!(out.bytes(), bytes);
        assert_eq!(super::Reader::decode::<T>(bytes).unwrap(), value);
        let mut owned = super::Writer::new();
        owned.put_owned(value);
        assert_eq!(owned.bytes(), bytes);
    }
    check(
        Named {
            x: 7,
            text: "ab".into(),
        },
        &[7, 0, 0, 0, 2, 0, 0, 0, 97, 98],
    );
    check(Tuple(7), &[7, 0, 0, 0]);
    check(Unit, &[]);
    // Independent FNV-1a fixture: enum shape, Plain seed, First then Second.
    // Explicit discriminants do not replace declaration-order wire tags.
    assert_eq!(Plain::layout(&mut vec![]), 0xc2ea_ba70_1b5e_e4a0);
    let mut visiting = vec![std::any::type_name::<Plain>()];
    assert_eq!(Plain::layout(&mut visiting), 0x1923_c164_45af_9a57);
    assert_eq!(visiting, [std::any::type_name::<Plain>()]);
    check(Plain::First, &[0, 0, 0, 0]);
    check(Plain::Second, &[1, 0, 0, 0]);
    check(Payload::Tuple(5), &[1, 0, 0, 0, 5]);
    check(Payload::Named { value: 7 }, &[2, 0, 0, 0, 7, 0, 0, 0]);
    check(Generic { value: 5u8 }, &[5]);
    check(Recursive { children: vec![] }, &[0, 0, 0, 0]);
    assert_ne!(Recursive::LAYOUT_SEED, 0);
    assert_ne!(
        Generic::<u8>::layout(&mut vec![]),
        Generic::<u32>::layout(&mut vec![])
    );
}
#[test]
fn derived_layout_handles_mutual_recursion_and_encoding_equivalence() {
    #[derive(mod_api::Wire)]
    struct Text {
        content: Content,
        children: Vec<Text>,
    }
    #[derive(mod_api::Wire)]
    enum Content {
        Literal(String),
        Translate {
            arguments: Vec<Text>,
            separator: Option<Box<Text>>,
        },
    }
    let mut visiting = vec![];
    assert_ne!(Text::layout(&mut visiting), 0);
    assert!(visiting.is_empty());
    assert_ne!(Content::layout(&mut visiting), 0);
    assert!(visiting.is_empty());
    assert_eq!(
        Vec::<u8>::layout(&mut visiting),
        VecDeque::<u8>::layout(&mut visiting)
    );
    assert_eq!(
        Vec::<u8>::layout(&mut visiting),
        Box::<[u8]>::layout(&mut visiting)
    );
    assert_eq!(
        Vec::<u8>::layout(&mut visiting),
        Arc::<[u8]>::layout(&mut visiting)
    );
    assert_ne!(
        Vec::<u8>::layout(&mut visiting),
        Vec::<u32>::layout(&mut visiting)
    );
    assert_eq!(String::layout(&mut visiting), <&str>::layout(&mut visiting));
    assert_eq!(
        String::layout(&mut visiting),
        Box::<str>::layout(&mut visiting)
    );
    assert_eq!(
        String::layout(&mut visiting),
        Arc::<str>::layout(&mut visiting)
    );
    assert_eq!(
        String::layout(&mut visiting),
        std::borrow::Cow::<str>::layout(&mut visiting)
    );
    assert_eq!(
        u32::layout(&mut visiting),
        Box::<u32>::layout(&mut visiting)
    );
    assert_eq!(
        u32::layout(&mut visiting),
        Arc::<u32>::layout(&mut visiting)
    );
    assert_eq!(
        BTreeMap::<u8, u32>::layout(&mut visiting),
        HashMap::<u8, u32>::layout(&mut visiting)
    );
}

#[test]
fn recursive_layout_tracks_deep_changes_and_field_order() {
    macro_rules! pair {
        ($module:ident, $value:ty) => {
            mod $module {
                use crate::wire::Wire;
                #[derive(mod_api::Wire)]
                struct Text {
                    content: Content,
                }
                #[derive(mod_api::Wire)]
                enum Content {
                    Child(Vec<Text>),
                    Value($value),
                }
                pub fn hash() -> u64 {
                    Text::layout(&mut vec![])
                }
            }
        };
    }
    pair!(byte, u8);
    pair!(word, u32);
    assert_ne!(byte::hash(), word::hash());
    assert_eq!(byte::hash(), byte::hash());
    macro_rules! shape {
        ($module:ident, $($field:ident: $ty:ty),*) => {
            mod $module {
                use crate::wire::Wire;
                #[derive(mod_api::Wire)]
                struct Node { $($field: $ty),* }
                pub fn hash() -> u64 { Node::layout(&mut vec![]) }
            }
        };
    }
    shape!(list, children: Vec<Node>);
    shape!(optional, children: Option<Box<Node>>);
    shape!(renamed, descendants: Vec<Node>);
    shape!(forward, first: u8, last: u32);
    shape!(reversed, last: u32, first: u8);
    assert_ne!(list::hash(), optional::hash());
    assert_ne!(list::hash(), renamed::hash());
    assert_ne!(forward::hash(), reversed::hash());
}

#[test]
fn derive_field_hygiene_and_unknown_tags() {
    #[derive(mod_api::Wire, Debug, PartialEq)]
    struct Names {
        out: u8,
        input: u32,
    }
    #[derive(mod_api::Wire, Debug, PartialEq)]
    enum Event {
        Data { out: u8, input: u32 },
    }
    round(Names { out: 3, input: 7 });
    round(Event::Data { out: 3, input: 7 });
    assert_eq!(
        Reader::decode::<Event>(&[9, 0, 0, 0]),
        Err(WireError::Tag(9))
    );
    assert!(Reader::decode::<Names>(&[3, 7]).is_err());
}

#[test]
fn derive_via_checks_its_constructor() {
    #[derive(horizon_mod_api_macros::Wire, Debug, PartialEq)]
    #[wire(via = String)]
    struct Nonempty(String);
    impl From<&Nonempty> for String {
        fn from(value: &Nonempty) -> Self {
            value.0.clone()
        }
    }
    impl TryFrom<String> for Nonempty {
        type Error = ();
        fn try_from(value: String) -> Result<Self, Self::Error> {
            if value.is_empty() {
                Err(())
            } else {
                Ok(Self(value))
            }
        }
    }
    #[derive(mod_api::Wire, Debug, PartialEq)]
    struct Outer {
        first: u8,
        checked: Nonempty,
        last: u32,
    }
    assert_eq!(
        Reader::decode::<Outer>(&[1, 0, 0, 0, 0]),
        Err(WireError::Invalid("Nonempty"))
    );
    assert_eq!(Nonempty::layout(&mut vec![]), String::layout(&mut vec![]));
    let mut out = Writer::new();
    out.put(&Nonempty("ab".into()));
    assert_eq!(out.bytes(), &[2, 0, 0, 0, 97, 98]);
    assert_eq!(
        Reader::decode::<Nonempty>(out.bytes()).unwrap(),
        Nonempty("ab".into())
    );
    assert_eq!(
        Reader::decode::<Nonempty>(&[0, 0, 0, 0]),
        Err(WireError::Invalid("Nonempty"))
    );
}

#[test]
fn derived_owned_fields_forward_ownership() {
    struct Resource;
    impl Wire for Resource {
        const MIN: usize = 1;
        const LAYOUT_SEED: u64 = layout_name("test resource");
        fn put(&self, out: &mut Writer) {
            out.put(&1u8);
        }
        fn put_owned(self, out: &mut Writer) {
            out.put(&2u8);
        }
        fn take(input: &mut Reader<'_>) -> Result<Self, WireError> {
            let _: u8 = input.take()?;
            Ok(Self)
        }
    }
    #[derive(mod_api::Wire)]
    struct Owned {
        resource: Resource,
    }
    #[derive(mod_api::Wire)]
    enum Payload {
        Resource(Resource),
    }
    let mut out = Writer::new();
    out.put(&Owned { resource: Resource });
    assert_eq!(out.bytes(), &[1]);
    out.clear();
    out.put_owned(Owned { resource: Resource });
    assert_eq!(out.bytes(), &[2]);
    out.clear();
    out.put_owned(Payload::Resource(Resource));
    assert_eq!(out.bytes(), &[0, 0, 0, 0, 2]);
}

#[test]
fn handwritten_seeds_do_not_depend_on_source_paths() {
    assert_eq!(
        layout_seed("Identifier"),
        layout_seed("crate::text::Identifier")
    );
    assert_eq!(
        layout_seed("Identifier"),
        layout_seed("other :: Identifier")
    );
    assert_ne!(layout_seed("Identifier"), layout_seed("LevelKey"));
}

#[test]
fn golden_value_bytes() {
    fn bytes<T: super::Wire>(value: T, expected: &[u8]) {
        let mut out = super::Writer::new();
        out.put(&value);
        assert_eq!(out.error(), None);
        assert_eq!(out.bytes(), expected);
        let mut owned = super::Writer::new();
        owned.put_owned(value);
        assert_eq!(owned.error(), None);
        assert_eq!(owned.bytes(), expected);
    }
    bytes(
        crate::Vec3 {
            x: 1.0,
            y: 2.0,
            z: -0.5,
        },
        &[
            0, 0, 0, 0, 0, 0, 240, 63, 0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0, 0, 0, 0, 224, 191,
        ],
    );
    bytes(crate::Direction::North, &[2, 0, 0, 0]);
    bytes(crate::BlockStateId(7), &[7, 0, 0, 0]);
    bytes(crate::Tag::Byte(5), &[1, 0, 0, 0, 5]);
    bytes(Some(1u16), &[1, 1, 0]);
    bytes(vec!["ab".to_owned()], &[1, 0, 0, 0, 2, 0, 0, 0, 97, 98]);
    bytes(serde_json::json!(1), &[1, 0, 0, 0, 49]);
}

use super::*;

fn round<T: Wire + PartialEq + std::fmt::Debug>(value: T) {
    let mut out = Writer::new();
    out.put(&value);
    assert_eq!(Reader::decode::<T>(out.bytes()), Ok(value));
}

#[test]
fn reduction_adjustments_survive_wire_in_order() {
    use crate::{Reduction::*, ReductionChange::*};
    let changes = vec![
        (Armor, Add(2.5)),
        (Enchantments, Scale(0.5)),
        (MobEffects, AtLeast(3.0)),
        (Absorption, AtMost(4.0)),
        (Invulnerability, Add(-1.0)),
        (InnateResistance, Scale(2.0)),
    ];
    round(changes);
    assert!(Reader::decode::<crate::Reduction>(&[6]).is_err());
    assert!(Reader::decode::<crate::ReductionChange>(&[4, 0, 0, 0, 0]).is_err());
}

#[test]
fn provider_particle_state_survives_the_wire() {
    round(crate::ModParticle {
        position: [1.25, -2.5, 3.75],
        previous: [0.0, -1.0, 2.0],
        velocity: [0.1, 0.2, -0.3],
        age: 7,
        lifetime: 31,
        size: 0.5,
        rgba: [0.25, 0.5, 0.75, 1.0],
        frame: 3,
        removed: true,
        state: [8.0, -9.0, 10.0, 11.0],
    });
}

#[test]
fn values_survive_a_round_trip() {
    round(7u32);
    round(-3i64);
    round(1.5f64);
    round(u128::MAX);
    round(true);
    round('x');
    round(String::from("héllo"));
    round(Some(vec![1u8, 2, 3]));
    round(None::<u16>);
    round((1u8, String::from("a"), [3u16; 4]));
    round(BTreeMap::from([
        (1u8, String::from("one")),
        (2, String::from("two")),
    ]));
    round(std::time::Duration::new(5, 7));
    round(vec![Some(Box::new(4i32)), None]);
}

#[test]
fn bad_input_is_an_error_not_a_panic_or_a_huge_allocation() {
    // A list that promises four billion items in six bytes.
    assert_eq!(
        Reader::decode::<Vec<u64>>(&[0xff, 0xff, 0xff, 0xff, 0, 0]),
        Err(WireError::Length)
    );
    assert_eq!(Reader::decode::<u32>(&[1, 2]), Err(WireError::Eof));
    assert_eq!(Reader::decode::<bool>(&[2]), Err(WireError::Tag(2)));
    assert_eq!(Reader::decode::<Option<u8>>(&[9]), Err(WireError::Tag(9)));
    assert_eq!(
        Reader::decode::<String>(&[2, 0, 0, 0, 0xff, 0xfe]),
        Err(WireError::Utf8)
    );
    assert_eq!(Reader::decode::<u8>(&[1, 2]), Err(WireError::Trailing));
    assert!(Reader::decode::<char>(&0xd800u32.to_le_bytes()).is_err());
    assert!(
        Reader::decode::<std::time::Duration>(
            &[0; 8]
                .iter()
                .chain(&[0xff; 4])
                .copied()
                .collect::<Vec<u8>>()
        )
        .is_err()
    );
}

#[test]
fn nesting_past_the_limit_is_refused() {
    let mut bytes = vec![1u8; MAX_DEPTH as usize + 1];
    bytes.push(0);
    let mut shallow = bytes[bytes.len() - MAX_DEPTH as usize..].to_vec();
    shallow.push(0);
    // `Box<Option<…>>` chains are not a real type; a depth guard is exercised directly.
    let mut reader = Reader::new(&bytes);
    fn dive(reader: &mut Reader<'_>, left: usize) -> Result<(), WireError> {
        match left {
            0 => Ok(()),
            _ => reader.nested(|r| dive(r, left - 1)),
        }
    }
    assert_eq!(dive(&mut reader, MAX_DEPTH as usize), Ok(()));
    assert_eq!(
        dive(&mut reader, MAX_DEPTH as usize + 1),
        Err(WireError::Depth)
    );
    // The depth unwinds: a refused read leaves the reader reusable.
    assert_eq!(dive(&mut reader, 3), Ok(()));
}
