//! Command-tag and portal-cooldown data carried to a converted mob's new
//! entity ID (`ConversionType.convertCommon`).
use horizon_client::entity_nbt;
use horizon_client::nether_portal::{PortalState, Process, copy_portal_cooldown, portal_cooldown};
use horizon_core::nbt::Tag;
use horizon_core::position::BlockPos;
use std::collections::HashMap;
use std::io::Write;

pub fn main() {
    let args: Vec<_> = super::args().collect();
    let input = std::fs::read_to_string(&args[1]).unwrap();
    let mut out = std::fs::File::create(&args[2]).unwrap();
    for line in input.lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        let values: Vec<String> =
            serde_json::from_value(case.get("tags").expect("tags").clone()).unwrap();
        let cooldown = case.get("cooldown").and_then(|c| c.as_i64()).unwrap_or(0) as i32;
        let raw = Tag::compound([
            (
                "Tags",
                Tag::List(
                    values
                        .iter()
                        .map(|s| Tag::String(s.as_str().into()))
                        .collect(),
                ),
            ),
            ("UUID", Tag::IntArray(vec![1, 2, 3, 4])),
            ("id", Tag::String("minecraft:husk".into())),
            ("PortalCooldown", Tag::Int(cooldown)),
        ]);
        let converted = entity_nbt::conversion_tags(Some(&raw))
            .unwrap_or_else(|| Tag::compound([("Tags", Tag::List(Vec::new()))]));
        assert!(converted.get("UUID").is_none() && converted.get("id").is_none());
        let Tag::List(tags) = converted.get("Tags").unwrap() else {
            panic!("missing tags")
        };
        let mut encoded: Vec<String> = tags
            .iter()
            .map(|tag| {
                let Tag::String(tag) = tag else {
                    panic!("not a string")
                };
                tag.0.iter().map(|unit| format!("{unit:04x}")).collect()
            })
            .collect();
        encoded.sort();
        // `convertCommon`: `to.setPortalCooldown(from.getPortalCooldown())`.
        // The cooldown lives in the id-keyed portal state; a process on the
        // old entity does not cross (the oracle's fresh `to` has none).
        let mut entities: HashMap<u32, PortalState> = HashMap::new();
        entities.insert(
            500,
            PortalState {
                cooldown,
                process: Some(Process {
                    entry: BlockPos::new(0, 64, 0),
                    time: 3,
                    inside: true,
                }),
            },
        );
        copy_portal_cooldown(&mut entities, 500, 501);
        writeln!(
            out,
            "{} {}",
            serde_json::to_string(&encoded).unwrap(),
            portal_cooldown(&entities, 501)
        )
        .unwrap();
    }
}
