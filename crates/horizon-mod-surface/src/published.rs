//! The types a published SDK lets mods write out in full keep their field and variant sets
//! (`docs/design/mod-api/struct-kinds.md`).
use crate::{Surface, Type, TypeKind, leaf};
use std::collections::BTreeSet;

/// What in `new` breaks a literal or a `match` written for the SDK `published`: (the id of the
/// field, variant or type, what happened to it), by id. An event type, which mods only receive,
/// may gain fields, and so may a `#[non_exhaustive]` type. A type that is gone or an enum's lost
/// variant is a breaking change of its own ([`crate::diff`]).
pub fn broken_shapes(published: &Surface, new: &Surface) -> Vec<(String, &'static str)> {
    // A hook's refs name the event type its method passes.
    let events: BTreeSet<&str> = (published.hooks.iter().chain(&new.hooks))
        .flat_map(|hook| &hook.contract.refs)
        .map(String::as_str)
        .filter(|id| id.starts_with("type:") && id.ends_with("Event"))
        .collect();
    let mut broken = Vec::new();
    for was in &published.types {
        if !was.contract.constructible || events.contains(was.id.as_str()) {
            continue;
        }
        let Ok(at) = new.types.binary_search_by(|t| t.id.cmp(&was.id)) else {
            continue;
        };
        let now = &new.types[at];
        let (before, after) = (members(was), members(now));
        let mut found: Vec<_> = (after.difference(&before))
            .map(|name| (format!("{}.{name}", was.id), "is new"))
            .collect();
        if was.contract.kind != TypeKind::Enum {
            found.extend(
                (before.difference(&after)).map(|name| (format!("{}.{name}", was.id), "is gone")),
            );
            if !now.contract.constructible {
                found.push((was.id.clone(), "can no longer be written as a literal"));
            } else if found.is_empty()
                && was.fields_hash != now.fields_hash
                && visible(was) == visible(now)
            {
                found.push((was.id.clone(), "gained or lost a `#[doc(hidden)]` field"));
            }
        }
        broken.extend(found);
    }
    broken.sort();
    broken
}

/// The names of its fields and variants. `#[doc(hidden)]` ones have no record; an exhaustive enum's
/// contract lists its hidden variants too (`Name`, `Name(A)`, `Name { a: A }`).
fn members(ty: &Type) -> BTreeSet<&str> {
    let listed =
        (ty.contract.members.iter()).map(|m| m.split(['(', '{']).next().unwrap_or(m).trim_end());
    (ty.fields.iter().map(|f| leaf(&f.id)))
        .chain(ty.variants.iter().map(|v| leaf(&v.id)))
        .chain(listed)
        .collect()
}

/// Its recorded fields and their types, in any order.
fn visible(ty: &Type) -> BTreeSet<(&str, &str)> {
    (ty.fields.iter())
        .map(|f| (f.id.as_str(), f.hash.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    struct Shape<'a> {
        name: &'a str,
        kind: TypeKind,
        open: bool,
        members: &'a [&'a str],
        /// Of the exporter's: over `#[doc(hidden)]` fields too.
        hidden: &'a str,
    }

    fn surface(shapes: &[Shape<'_>]) -> Surface {
        let types = shapes.iter().map(|s| {
            let id = format!("type:{}", s.name);
            let member = |name: &&str| format!("{id}.{name}");
            let is_enum = s.kind == TypeKind::Enum;
            let (fields, variants) = if is_enum {
                (&[][..], s.members)
            } else {
                (s.members, &[][..])
            };
            let mut ty = Type::new(
                id.clone(),
                "",
                None,
                TypeContract {
                    kind: s.kind,
                    generics: String::new(),
                    wire: false,
                    wire_form: None,
                    constructible: s.open,
                    non_exhaustive: !s.open,
                    target: None,
                    members: vec![],
                    refs: vec![],
                },
                (fields.iter())
                    .map(|f| {
                        Field::new(
                            member(f),
                            "",
                            FieldContract {
                                ty: (*f).into(),
                                refs: vec![],
                            },
                        )
                    })
                    .collect(),
                (variants.iter())
                    .map(|v| {
                        Variant::new(
                            member(v),
                            "",
                            VariantContract {
                                fields: vec![],
                                named: false,
                                refs: vec![],
                            },
                        )
                    })
                    .collect(),
            );
            if !s.hidden.is_empty() {
                ty.fields_hash = Some(s.hidden.to_owned());
            }
            ty
        });
        let hook = Hook::new(
            "hook:heal",
            "",
            HookEngine::default(),
            Counterparts::default(),
            serde_json::from_value(serde_json::json!({
                "version": 1, "side": "both", "contract": "listen", "arguments": [], "refs": ["type:HealEvent"]
            }))
            .unwrap(),
        );
        Surface::new(
            vec![hook],
            vec![],
            vec![],
            vec![],
            vec![],
            types.collect(),
            vec![],
            vec![],
        )
    }

    #[test]
    fn a_type_mods_write_out_keeps_its_members() {
        let shape = |name, kind, open, members, hidden| Shape {
            name,
            kind,
            open,
            members,
            hidden,
        };
        use TypeKind::{Enum, Struct};
        let published = surface(&[
            shape("Closed", Struct, true, &["a"], ""),
            shape("Gains", Struct, true, &["a"], ""),
            shape("Grows", Struct, false, &["a"], ""),
            shape("GrowsEnum", Enum, false, &["A"], ""),
            shape("HealEvent", Struct, true, &["a"], ""),
            shape("Hides", Struct, true, &["a"], "1"),
            shape("Kind", Enum, true, &["A"], ""),
            shape("Moves", Struct, true, &["a", "b"], "1"),
            shape("Renames", Struct, true, &["a", "b"], ""),
            shape("Same", Struct, true, &["a"], ""),
        ]);
        let new = surface(&[
            shape("Closed", Struct, false, &["a"], ""),
            shape("Gains", Struct, true, &["a", "b"], ""),
            shape("Grows", Struct, false, &["a", "b"], ""),
            shape("GrowsEnum", Enum, false, &["A", "B"], ""),
            shape("HealEvent", Struct, true, &["a", "b"], ""),
            shape("Hides", Struct, true, &["a"], "2"),
            shape("Kind", Enum, true, &["A", "B"], ""),
            shape("Moves", Struct, true, &["b", "a"], "2"),
            shape("NewType", Struct, true, &["a"], ""),
            shape("Renames", Struct, true, &["a", "c"], ""),
            shape("Same", Struct, true, &["a"], ""),
        ]);
        let found = broken_shapes(&published, &new);
        let found: Vec<_> = found
            .iter()
            .map(|(id, what)| (id.as_str(), *what))
            .collect();
        assert_eq!(
            found,
            [
                ("type:Closed", "can no longer be written as a literal"),
                ("type:Gains.b", "is new"),
                ("type:Hides", "gained or lost a `#[doc(hidden)]` field"),
                ("type:Kind.B", "is new"),
                ("type:Moves", "gained or lost a `#[doc(hidden)]` field"),
                ("type:Renames.b", "is gone"),
                ("type:Renames.c", "is new"),
            ]
        );
        assert!(broken_shapes(&published, &published).is_empty());

        // The exporter gives a hidden variant no record, only its place in the contract.
        let mut hidden = published.clone();
        let kind = (hidden.types.iter_mut())
            .find(|t| t.id == "type:Kind")
            .unwrap();
        kind.contract.members = vec!["A".into(), "Hidden(u32)".into()];
        assert_eq!(
            broken_shapes(&published, &hidden),
            [("type:Kind.Hidden".to_owned(), "is new")]
        );
    }
}
