//! Prints what the game compares with a wasm mod's own when it loads, as this build compiled it:
//! the core layout (`mod_api::wire::LAYOUT`) and every call's key, hash and whether it is an
//! export, with how many calls it wrote, so a truncated copy is told
//! apart. `tools/ci/surface_report.py` compares a pull request's with
//! its base's (`mod_surface::boundary::Compiled`). The hashes leave out the hand-written codecs a call
//! reaches (`mod_api::call_layouts_before_codecs`): the boundary document names those call by call. `older` lists the hashes a call had
//! in earlier builds whose mods the game loads too: while its access was narrower, and before a
//! type it reaches got what `#[wire(since)]` marks.
fn main() {
    let mut calls = mod_api::call_layouts_before_codecs();
    calls.sort();
    let mut older = Vec::new();
    for revision in 0..=mod_api::wire::REVISION {
        mod_api::wire::layouts_of(revision, || {
            let now = mod_api::call_layouts_before_codecs().into_iter();
            older.extend(now.map(|(call, hash, _)| (call, hash)));
            let narrower = mod_api::call_layouts_of_narrower_access().into_iter();
            older.extend(narrower.map(|(call, hash, _)| (call, hash)));
        });
    }
    older.sort_unstable();
    older.dedup();
    let mut out = format!(
        "{{\n  \"schema\": 1,\n  \"core\": \"{:016x}\",\n  \"count\": {},\n  \"calls\": [",
        *mod_api::wire::LAYOUT,
        calls.len()
    );
    for (index, (key, hash, export)) in calls.iter().enumerate() {
        let comma = if index == 0 { "" } else { "," };
        let was: Vec<_> = older
            .iter()
            .filter(|(call, was)| call == key && was != hash)
            .map(|(_, was)| format!("\"{was:016x}\""))
            .collect();
        let was = match was.is_empty() {
            true => String::new(),
            false => format!(" \"older\": [{}],", was.join(", ")),
        };
        out.push_str(&format!(
            "{comma}\n    {{ \"key\": {key:?}, \"layout\": \"{hash:016x}\",{was} \"export\": {export} }}"
        ));
    }
    out.push_str("\n  ]\n}\n");
    print!("{out}");
}
