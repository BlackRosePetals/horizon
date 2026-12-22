//! Prints what the game compares with a wasm mod's own when it loads, as this build compiled it:
//! the core layout (`mod_api::wire::LAYOUT`) and every call's key, hash and whether it is an
//! export, with how many calls it wrote, so a truncated copy is told
//! apart. `tools/ci/surface_report.py` compares a pull request's with
//! its base's (`mod_surface::boundary::Compiled`). The hashes leave out the hand-written codecs a call
//! reaches (`mod_api::call_layouts_before_codecs`): the boundary document names those call by call. `older` lists the hashes a call had
//! in earlier builds whose mods the game loads too: while its access was narrower, and before a
//! type it reaches got what `#[wire(since)]` marks. `revisions` lists, by revision of the wire
//! form, the hashes the game takes from that revision's mods, for a call that had others.
fn main() {
    let mut calls = mod_api::call_layouts_before_codecs();
    calls.sort();
    let revisions: Vec<Vec<_>> = (0..=mod_api::wire::REVISION)
        .map(|revision| {
            mod_api::wire::layouts_of(revision, || {
                let now = mod_api::call_layouts_before_codecs().into_iter();
                let narrower = mod_api::call_layouts_of_narrower_access().into_iter();
                (now.map(|(call, hash, _)| (call, hash)))
                    .chain(narrower.map(|(call, hash, _)| (call, hash)))
                    .collect()
            })
        })
        .collect();
    let list = |hashes: &[u64]| {
        let hashes: Vec<_> = hashes.iter().map(|h| format!("\"{h:016x}\"")).collect();
        format!("[{}]", hashes.join(", "))
    };
    let mut out = format!(
        "{{\n  \"schema\": 1,\n  \"core\": \"{:016x}\",\n  \"count\": {},\n  \"revisions\": {},\n  \"calls\": [",
        *mod_api::wire::LAYOUT,
        calls.len(),
        revisions.len()
    );
    for (index, (key, hash, export)) in calls.iter().enumerate() {
        let comma = if index == 0 { "" } else { "," };
        let taken: Vec<Vec<u64>> = (revisions.iter())
            .map(|calls| {
                calls
                    .iter()
                    .filter(|(call, _)| call == key)
                    .map(|(_, hash)| *hash)
                    .collect()
            })
            .collect();
        let mut older: Vec<u64> = taken.concat();
        older.retain(|was| was != hash);
        older.sort_unstable();
        older.dedup();
        let was = match older.is_empty() {
            true => String::new(),
            false => {
                let taken: Vec<_> = taken.iter().map(|hashes| list(hashes)).collect();
                format!(
                    " \"older\": {}, \"revisions\": [{}],",
                    list(&older),
                    taken.join(", ")
                )
            }
        };
        out.push_str(&format!(
            "{comma}\n    {{ \"key\": {key:?}, \"layout\": \"{hash:016x}\",{was} \"export\": {export} }}"
        ));
    }
    out.push_str("\n  ]\n}\n");
    print!("{out}");
}
