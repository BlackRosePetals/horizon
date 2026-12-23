#![forbid(unsafe_code)]
//! Runs tools/test_advancement_predicate_parity.py's cases through
//! `horizon_client::advancements::distance` and the `InputPredicate` arm of
//! `advancements::entity` (the `minecraft:type_specific/player` input), with
//! the held inputs given once as booleans and once as the `Input` flag byte
//! (`InputView::from_flags`).
use horizon_client::{
    Result,
    advancements::{EntityView, InputView, World, distance, entity},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

/// Nothing but the entity: a distance or player-input predicate reads only
/// the view (and, for distance, the origin it is given).
struct Empty;
impl World for Empty {
    fn dimension(&self) -> &str {
        "minecraft:overworld"
    }
    fn weather(&self) -> (bool, bool) {
        (false, false)
    }
    fn biome(&self, _: [i32; 3]) -> String {
        "minecraft:plains".into()
    }
    fn structures(&self, _: [i32; 3]) -> Vec<String> {
        Vec::new()
    }
    fn block(&self, _: [i32; 3]) -> (String, BTreeMap<String, String>) {
        ("minecraft:air".into(), BTreeMap::new())
    }
    fn fluid(&self, _: [i32; 3]) -> Option<String> {
        None
    }
    fn can_see_sky(&self, _: [i32; 3]) -> bool {
        true
    }
    fn light(&self, _: [i32; 3]) -> i32 {
        15
    }
    fn smokey(&self, _: [i32; 3]) -> bool {
        false
    }
    fn in_tag(&self, _: &str, _: &str, _: &str) -> bool {
        false
    }
}

fn point(v: &Value) -> [f64; 3] {
    let coordinate = |i: usize| v[i].as_f64().unwrap();
    [coordinate(0), coordinate(1), coordinate(2)]
}

fn held(v: &Value) -> InputView {
    let field = |key: &str| v[key].as_bool().unwrap();
    InputView {
        forward: field("forward"),
        backward: field("backward"),
        left: field("left"),
        right: field("right"),
        jump: field("jump"),
        shift: field("shift"),
        sprint: field("sprint"),
    }
}

pub fn main() -> Result<()> {
    let args: Vec<String> = crate::args().collect();
    let input = BufReader::new(File::open(&args[1])?);
    let mut out = BufWriter::new(File::create(&args[2])?);
    for (n, line) in input.lines().enumerate() {
        let c: Value = serde_json::from_str(&line?)?;
        writeln!(out, "== {n}")?;
        let d = &c["distance"];
        let matched = distance(&d["bounds"], point(&d["a"]), point(&d["b"]));
        writeln!(out, "{matched}")?;
        let asked = json!({"minecraft:type_specific/player": {"input": c["input"]["predicate"]}});
        let player = |input: InputView| EntityView {
            kind: "minecraft:player".into(),
            input,
            ..Default::default()
        };
        let view = player(held(&c["input"]["held"]));
        writeln!(out, "{}", entity(&asked, &view, &Empty, [0.0; 3]))?;
        let flags = u8::try_from(c["input"]["flags"].as_u64().unwrap()).unwrap();
        let flagged = player(InputView::from_flags(flags));
        writeln!(out, "{}", entity(&asked, &flagged, &Empty, [0.0; 3]))?;
    }
    out.flush()?;
    Ok(())
}
