use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

/// The most a `mod.wasm` may weigh.
pub const MAX_WASM: u64 = 64 << 20;

/// Wasm host calls this build refuses to link (`horizon-mod-wasm` enforces the same list).
/// Sorted by key (`Owner::method`) so serialized index entries are deterministic.
pub const DENIED_CALLS: &[&str] = &[
    "ClientHost::clipboard_text",
    "ClientHost::set_clipboard_text",
];

/// The published SDKs whose mods this build loads though its core hash is another
/// (`horizon-mod-wasm` accepts the same list).
pub use mod_surface::boundary::COMPATIBLE_CORES;
use mod_surface::uses::UsedCalls;

/// What a `mod.wasm`'s `horizon` function imports say about compatibility with this Horizon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WasmImports {
    /// Named Horizon host calls the binary links, including SDK glue absent from uses.json.
    pub calls: std::collections::BTreeSet<String>,
    /// Sorted, deduplicated `Owner::method` keys from [`DENIED_CALLS`] imported by `mod.wasm`.
    pub denied_calls: Vec<String>,
    /// True when `mod.wasm` imports `horizon::host` / `horizon::host_reply` without any named
    /// `Owner::method#<sig>` calls. `index::Wasm::from_imports` only classifies this as legacy
    /// pre-#18253 transport when the package also lacks modern `uses.json` SDK metadata, so
    /// current logging-only guests (`HOST_LOG`) remain compatible.
    pub legacy_transport: bool,
}

impl WasmImports {
    /// Why the game built with `target` refuses this binary, built with SDK `made_for` (`built`):
    /// another transport, or a host call it links or a callback its SDK advertises that changed
    /// or is gone. `uses` names the calls the mod's source uses ([`Package::used_calls`]); a game
    /// that says so ([`Loads::unused_calls`]) refuses no mod for the others. Adding a host call or
    /// callback does not break an older guest. This compares the two source descriptions, never a
    /// compiled hash to a source signature.
    ///
    /// [`Package::used_calls`]: crate::Package::used_calls
    /// [`Loads::unused_calls`]: mod_surface::boundary::Loads::unused_calls
    pub fn mismatch(
        &self,
        made_for: &str,
        built: &mod_surface::boundary::Boundary,
        target: &mod_surface::boundary::Boundary,
        uses: Option<&UsedCalls>,
    ) -> Option<String> {
        let loads = target.loads.as_ref();
        // Its calls say nothing of the codecs they reach, and the game compares none.
        let listed = loads.is_some_and(|loads| loads.sdks.iter().any(|sdk| sdk == made_for));
        if !listed && (built.core != target.core || built.core_owned != target.core_owned) {
            return Some("the Wasm transport layout changed".into());
        }
        let uses = uses.filter(|_| loads.is_some_and(|loads| loads.unused_calls));
        if let Some(key) = self.refused_calls(uses).first() {
            return Some(format!("the current Wasm sandbox blocks {key}"));
        }
        let uses = uses.map(|uses| {
            let wrappers = target.wrappers.iter();
            (uses.clone()).with_wrapped(wrappers.map(|(item, calls)| (item.as_str(), calls)))
        });
        let used = |key: &str| uses.as_ref().is_none_or(|uses| uses.may_use(key));
        let target: std::collections::BTreeMap<_, _> = target
            .calls
            .iter()
            .map(|call| (call.key.as_str(), call))
            .collect();
        let same = |now: &mod_surface::boundary::Call, was: &mod_surface::boundary::Call| {
            now.takes(&was.signature)
                && now.export == was.export
                && now.takes_types(&was.owned)
                && (listed || now.codecs == was.codecs)
        };
        // Asked whatever its source uses: without the answer every callback would be silently off.
        for (owner, method) in mod_surface::boundary::SUBSCRIBED {
            let of = |key: &str| key.split_once("::").is_some_and(|(of, _)| of == *owner);
            if !built.calls.iter().any(|call| call.export && of(&call.key)) {
                continue;
            }
            let query = format!("{owner}::{method}");
            let was = built.calls.iter().find(|call| call.key == query);
            let fits = match (was, target.get(query.as_str())) {
                (Some(was), Some(now)) => same(now, was),
                (None, None) => true,
                _ => false,
            };
            if !fits {
                return Some(format!("the Wasm layout of {query} changed"));
            }
        }
        for key in self.calls.iter().filter(|key| used(key)) {
            if target.get(key.as_str()).is_none_or(|call| call.export) {
                return Some(format!("this game lacks the Wasm import {key}"));
            }
        }
        for call in built.calls.iter().filter(|call| used(&call.key)) {
            if !call.export && !self.calls.contains(&call.key) {
                continue;
            }
            match target.get(call.key.as_str()) {
                Some(other) if same(other, call) => {}
                Some(_) => return Some(format!("the Wasm layout of {} changed", call.key)),
                None => return Some(format!("this game lacks the Wasm callback {}", call.key)),
            }
        }
        None
    }

    /// The [`DENIED_CALLS`] it imports that refuse it: those its source uses, or all when nothing
    /// says what it uses. A game that doesn't load by use refuses all it imports.
    pub fn refused_calls(&self, uses: Option<&UsedCalls>) -> Vec<String> {
        (self.denied_calls.iter())
            .filter(|key| uses.is_none_or(|uses| uses.may_use(key)))
            .cloned()
            .collect()
    }
}

/// Scans a `mod.wasm`'s `horizon` function imports for compatibility metadata.
pub fn inspect_imports(bytes: &[u8]) -> Result<WasmImports, WasmError> {
    let mut denied = std::collections::BTreeSet::new();
    let mut imports_host = false;
    let mut calls = std::collections::BTreeSet::new();
    for payload in wasmparser::Parser::new(0).parse_all(bytes) {
        let payload = payload.map_err(|_| WasmError::InvalidMember)?;
        if let wasmparser::Payload::ImportSection(section) = payload {
            for import in section.into_imports() {
                let import = import.map_err(|_| WasmError::InvalidMember)?;
                if import.module != "horizon" || !matches!(import.ty, wasmparser::TypeRef::Func(_))
                {
                    continue;
                }
                match import.name {
                    "host" | "host_reply" => imports_host = true,
                    name if name.contains("::") && name.contains('#') => {
                        let key = name.split_once('#').map_or(name, |(k, _)| k);
                        calls.insert(key.to_owned());
                        if DENIED_CALLS.contains(&key) {
                            denied.insert(key.to_owned());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(WasmImports {
        denied_calls: denied.into_iter().collect(),
        legacy_transport: imports_host && calls.is_empty(),
        calls,
    })
}

/// A wasm mod's `[wasm]` section, written by `cargo horizon-mod build --wasm` (or a mod converter),
/// never by hand: what its one `mod.wasm` is and what it was built and linked against.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(try_from = "Fields")]
pub struct Wasm {
    sha512: String,
    toolchain: String,
    linked: std::collections::BTreeMap<String, String>,
    built_with: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    sha512: String,
    toolchain: String,
    #[serde(default)]
    linked: std::collections::BTreeMap<String, String>,
    built_with: Option<String>,
}

impl TryFrom<Fields> for Wasm {
    type Error = String;

    fn try_from(fields: Fields) -> Result<Self, Self::Error> {
        sha512_hex(&fields.sha512).map_err(|e| format!("[wasm] sha512 {e}"))?;
        if fields.toolchain.is_empty() {
            return Err("[wasm] toolchain is empty".into());
        }
        for (id, hash) in &fields.linked {
            sha512_hex(hash).map_err(|e| format!("[wasm] linked {id} {e}"))?;
        }
        if fields.built_with.as_deref().is_some_and(str::is_empty) {
            return Err("[wasm] built_with is empty".into());
        }
        Ok(Self {
            sha512: fields.sha512,
            toolchain: fields.toolchain,
            linked: fields.linked,
            built_with: fields.built_with,
        })
    }
}

/// Checks a SHA-512 written as 128 lowercase hex digits, the form `[[jar]]` uses too.
pub(crate) fn sha512_hex(value: &str) -> Result<(), &'static str> {
    if value.len() == 128
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err("must be 128 lowercase hex digits")
    }
}

/// The SHA-512 of `bytes`, as `[wasm]` writes it.
pub fn sha512_of(bytes: &[u8]) -> String {
    Sha512::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Why a package's `mod.wasm` is refused, named on the Mods page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WasmError {
    /// `[wasm]` declared, no `mod.wasm` beside it.
    Missing,
    /// A `mod.wasm` without `[wasm]`.
    Undeclared,
    TooLarge,
    /// Not a WebAssembly file (no `\0asm` header).
    NotWasm,
    /// Not a valid shared group member with the guest entry points.
    InvalidMember,
    /// The bytes aren't the ones `[wasm] sha512` names.
    Hash,
}

impl std::fmt::Display for WasmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missing => "[wasm] is declared but the package has no mod.wasm",
            Self::Undeclared => "mod.wasm needs a [wasm] section",
            Self::TooLarge => "mod.wasm exceeds 64 MiB",
            Self::NotWasm => "mod.wasm is not a WebAssembly file",
            Self::InvalidMember => "mod.wasm is not a valid shared group member",
            Self::Hash => "mod.wasm doesn't match its [wasm] sha512",
        })
    }
}

impl std::error::Error for WasmError {}

impl Wasm {
    /// The SHA-512 of the package's `mod.wasm`.
    pub fn sha512(&self) -> &str {
        &self.sha512
    }

    /// The exact toolchain that built it; every member of a linked group shares one.
    pub fn toolchain(&self) -> &str {
        &self.toolchain
    }

    /// The exact `mod.wasm` (by SHA-512) of each dependency it was linked against.
    pub fn linked(&self) -> &std::collections::BTreeMap<String, String> {
        &self.linked
    }

    /// The converter that made it from a Java mod (`<converter>@<commit>`), when it has no
    /// Rust source of its own.
    pub fn built_with(&self) -> Option<&str> {
        self.built_with.as_deref()
    }

    /// Checks `bytes` are this section's `mod.wasm`. The bytes are hashed on every call; a module
    /// is validated once per process, since the game reads a package several times as it starts.
    pub fn check(&self, bytes: &[u8]) -> Result<(), WasmError> {
        if bytes.len() as u64 > MAX_WASM {
            return Err(WasmError::TooLarge);
        }
        if !bytes.starts_with(b"\0asm") {
            return Err(WasmError::NotWasm);
        }
        if sha512_of(bytes) != self.sha512 {
            return Err(WasmError::Hash);
        }
        let validated = || VALIDATED.lock().unwrap_or_else(|e| e.into_inner());
        if validated().contains(&self.sha512) {
            return Ok(());
        }
        valid_member(bytes)?;
        validated().insert(self.sha512.clone());
        Ok(())
    }
}

/// The SHA-512s of the modules [`Wasm::check`] has found valid members in this process: whether
/// a module is one depends on its bytes alone.
static VALIDATED: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Whether `bytes` are a valid shared group member with the guest entry points.
fn valid_member(bytes: &[u8]) -> Result<(), WasmError> {
    wasmparser::Validator::new()
        .validate_all(bytes)
        .map_err(|_| WasmError::InvalidMember)?;
    let mut shared = false;
    let mut exports = [false; 3];
    for payload in wasmparser::Parser::new(0).parse_all(bytes) {
        match payload.map_err(|_| WasmError::InvalidMember)? {
            wasmparser::Payload::Version {
                encoding: wasmparser::Encoding::Component,
                ..
            } => return Err(WasmError::InvalidMember),
            wasmparser::Payload::CustomSection(section) if section.name() == "dylink.0" => {
                if shared {
                    return Err(WasmError::InvalidMember);
                }
                let wasmparser::KnownCustom::Dylink0(subsections) = section.as_known() else {
                    return Err(WasmError::InvalidMember);
                };
                let mut memory_info = false;
                for subsection in subsections {
                    if let wasmparser::Dylink0Subsection::MemInfo(_) =
                        subsection.map_err(|_| WasmError::InvalidMember)?
                    {
                        if memory_info {
                            return Err(WasmError::InvalidMember);
                        }
                        memory_info = true;
                    }
                }
                if !memory_info {
                    return Err(WasmError::InvalidMember);
                }
                shared = true;
            }
            wasmparser::Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    let import = import.map_err(|_| WasmError::InvalidMember)?;
                    // Each API call's own import, which the game links by name:
                    // `Owner::method#signature`.
                    let call = import.module == "horizon"
                        && import.name.contains("::")
                        && import.name.contains('#')
                        && matches!(import.ty, wasmparser::TypeRef::Func(_));
                    let allowed = matches!(
                        (import.module, import.name, import.ty),
                        ("env", "memory", wasmparser::TypeRef::Memory(_))
                            | (
                                "env",
                                "__indirect_function_table",
                                wasmparser::TypeRef::Table(_)
                            )
                            | (
                                "env",
                                "__stack_pointer" | "__memory_base" | "__table_base",
                                wasmparser::TypeRef::Global(_),
                            )
                            | ("env", _, wasmparser::TypeRef::Func(_))
                            | ("GOT.mem" | "GOT.func", _, wasmparser::TypeRef::Global(_))
                            | (
                                "horizon",
                                "host" | "host_reply",
                                wasmparser::TypeRef::Func(_)
                            )
                    );
                    if !allowed && !call {
                        return Err(WasmError::InvalidMember);
                    }
                }
            }
            wasmparser::Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|_| WasmError::InvalidMember)?;
                    if export.kind == wasmparser::ExternalKind::Func {
                        for (index, name) in ["horizon_layout", "horizon_in", "horizon_hook"]
                            .iter()
                            .enumerate()
                        {
                            if export.name == *name {
                                exports[index] = true;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !shared || !exports.into_iter().all(|found| found) {
        return Err(WasmError::InvalidMember);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(bytes: &[u8]) -> Wasm {
        Wasm::try_from(Fields {
            sha512: sha512_of(bytes),
            toolchain: "1.99.1".into(),
            linked: Default::default(),
            built_with: None,
        })
        .unwrap()
    }

    #[test]
    fn a_module_is_checked_by_header_size_and_hash() {
        let module = b"\0asm\x01\0\0\0".to_vec();
        let wasm = section(&module);
        assert_eq!(wasm.check(&module), Err(WasmError::InvalidMember));
        let mut changed = module.clone();
        changed[7] = 1;
        assert_eq!(wasm.check(&changed), Err(WasmError::Hash));
        assert_eq!(section(b"MZ").check(b"MZ"), Err(WasmError::NotWasm));
    }

    #[test]
    fn member_requires_shared_layout_guest_exports_and_allowed_imports() {
        let module = |imports: &str, exports: &str, dylink: &str| {
            wat::parse_str(format!("(module {dylink} {imports} {exports})")).unwrap()
        };
        let dylink = r#"(@custom "dylink.0" "\01\04\00\00\00\00")"#;
        let exports = r#"(func (export "horizon_layout")) (func (export "horizon_in")) (func (export "horizon_hook"))"#;
        let imports = r#"(import "horizon" "host" (func)) (import "env" "memory" (memory 1))"#;
        let good = module(imports, exports, dylink);
        assert_eq!(section(&good).check(&good), Ok(()));
        let call = module(
            r#"(import "horizon" "Host::level#00000000000000ff" (func)) (import "env" "memory" (memory 1))"#,
            exports,
            dylink,
        );
        assert_eq!(section(&call).check(&call), Ok(()));
        for bad in [
            module(imports, exports, ""),
            module(imports, exports, r#"(@custom "dylink.0" "\01\01\00")"#),
            module(imports, exports, r#"(@custom "dylink.0" "")"#),
            module(
                r#"(import "GOT.other" "thing" (global i32))"#,
                exports,
                dylink,
            ),
            module(r#"(import "env" "unknown" (global i32))"#, exports, dylink),
            module(imports, "", dylink),
            module(
                r#"(import "wasi_snapshot_preview1" "fd_write" (func))"#,
                exports,
                dylink,
            ),
            module(r#"(import "horizon" "other" (func))"#, exports, dylink),
        ] {
            assert_eq!(section(&bad).check(&bad), Err(WasmError::InvalidMember));
        }
    }

    #[test]
    fn the_section_refuses_malformed_hashes() {
        let text = |sha: &str| format!("sha512 = \"{sha}\"\ntoolchain = \"1.99.1\"\n");
        assert!(toml::from_str::<Wasm>(&text(&"a".repeat(128))).is_ok());
        assert!(toml::from_str::<Wasm>(&text(&"A".repeat(128))).is_err());
        assert!(toml::from_str::<Wasm>(&text("abc")).is_err());
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;
    use mod_surface::boundary::{Boundary, Call, Loads, Owned};

    fn fixture() -> (WasmImports, Boundary) {
        let bytes = wat::parse_str(
            r#"(module
            (import "horizon" "Host::called#abcd" (func))
            (import "horizon" "host_reply" (func))
            (import "env" "Host::unrelated#abcd" (func)))"#,
        )
        .unwrap();
        let calls = [
            ("Host::called", false),
            ("Host::unused", false),
            ("Hooks::tick", true),
        ]
        .map(|(key, export)| Call {
            key: key.into(),
            signature: "1234".into(),
            narrower: vec![],
            codecs: None,
            export,
            owned: vec![],
        });
        (
            inspect_imports(&bytes).unwrap(),
            Boundary {
                schema: 1,
                core: "initial".into(),
                core_owned: vec![],
                calls: calls.into(),
                wrappers: Default::default(),
                loads: None,
                revision: None,
            },
        )
    }

    #[test]
    fn new_calls_and_unused_host_changes_are_compatible() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.calls[1].key = "Host::new".into();
        assert_eq!(imports.mismatch("built", &built, &game, None), None);
    }

    #[test]
    fn an_import_from_sdk_glue_must_exist_on_an_older_game() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.calls.remove(0);
        assert!(
            imports
                .mismatch("built", &built, &game, None)
                .unwrap()
                .contains("Host::called")
        );
    }

    #[test]
    fn a_changed_owned_layout_rejects_an_unchanged_method_signature() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.calls[0].owned.push(Owned {
            path: "Ticket".into(),
            shape: Some("abc".into()),
            older: vec![],
        });
        assert!(
            imports
                .mismatch("built", &built, &game, None)
                .unwrap()
                .contains("Host::called")
        );
    }

    #[test]
    fn guest_callbacks_count_even_though_they_are_not_imports() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.calls[2].signature = "changed".into();
        assert!(
            imports
                .mismatch("built", &built, &game, None)
                .unwrap()
                .contains("Hooks::tick")
        );
    }

    #[test]
    fn transport_changes_break_an_otherwise_identical_sdk() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.core = "changed".into();
        assert!(
            imports
                .mismatch("built", &built, &game, None)
                .unwrap()
                .contains("transport")
        );
    }

    /// A game that loads mods by what they use refuses a changed call or callback only to a mod
    /// whose source names it, or that says nothing of what it uses.
    #[test]
    fn an_unused_change_fits_a_game_that_loads_by_use() {
        let uses = |calls: &[&str]| Some(calls.iter().collect());
        let (imports, built) = fixture();
        for index in [0, 2] {
            let mut game = built.clone();
            game.calls[index].signature = "changed".into();
            let name = built.calls[index].key.as_str();
            let fits = |game: &Boundary, uses: Option<UsedCalls>| {
                imports
                    .mismatch("built", &built, game, uses.as_ref())
                    .is_none()
            };
            assert!(
                !fits(&game, uses(&["Host::other"])),
                "an older game takes no uses"
            );
            game.loads = Some(Loads {
                sdks: vec![],
                unused_calls: true,
            });
            assert!(fits(&game, uses(&["Host::other"])));
            assert!(!fits(&game, uses(&[name])));
            assert!(!fits(&game, None));
        }
    }

    /// A listed SDK's core and codecs are the game's to know: its calls are still compared.
    #[test]
    fn a_listed_sdk_fits_another_core() {
        let (imports, built) = fixture();
        let mut game = built.clone();
        game.core = "changed".into();
        game.calls[0].codecs = Some("ab".into());
        game.loads = Some(Loads {
            sdks: vec!["built".into()],
            unused_calls: false,
        });
        assert_eq!(imports.mismatch("built", &built, &game, None), None);
        assert!(imports.mismatch("other", &built, &game, None).is_some());
        game.calls[0].signature = "changed".into();
        assert!(imports.mismatch("built", &built, &game, None).is_some());
    }

    /// The game refuses a mod it can't ask what a part subscribes to, whatever its source names.
    #[test]
    fn a_changed_or_missing_subscription_query_never_fits() {
        let (imports, mut built) = fixture();
        let uses: UsedCalls = std::iter::once("Host::other").collect();
        let query = Call {
            key: "BlockPart::block_subscribed".into(),
            ..built.calls[2].clone()
        };
        let callback = Call {
            key: "BlockPart::tick_block".into(),
            ..query.clone()
        };
        built.calls.extend([query, callback]);
        let mut game = built.clone();
        game.loads = Some(Loads {
            sdks: vec![],
            unused_calls: true,
        });
        let mismatch =
            |built: &Boundary, game: &Boundary| imports.mismatch("built", built, game, Some(&uses));
        assert_eq!(mismatch(&built, &game), None);
        let mut changed = game.clone();
        changed.calls[3].signature = "changed".into();
        let mut lacking = built.clone();
        lacking.calls.remove(3);
        for why in [mismatch(&built, &changed), mismatch(&lacking, &game)] {
            assert!(why.unwrap().contains("BlockPart::block_subscribed"));
        }
        // An SDK without the part has nothing to ask.
        lacking.calls.pop();
        assert_eq!(mismatch(&lacking, &game), None);
    }

    /// The clipboard calls an older SDK links refuse a mod to a game that judges it by its imports.
    #[test]
    fn an_unused_denied_call_fits_only_a_game_that_loads_by_use() {
        let (mut imports, built) = fixture();
        imports.denied_calls = vec![DENIED_CALLS[0].to_owned()];
        let uses: UsedCalls = std::iter::once("Host::other").collect();
        let mut game = built.clone();
        let why = imports.mismatch("built", &built, &game, Some(&uses));
        assert!(why.unwrap().contains(DENIED_CALLS[0]));
        game.loads = Some(Loads {
            sdks: vec![],
            unused_calls: true,
        });
        assert_eq!(imports.mismatch("built", &built, &game, Some(&uses)), None);
        assert!(imports.mismatch("built", &built, &game, None).is_some());
    }

    /// A uses table names what the source writes: a function of the API, not the call it makes.
    #[test]
    fn a_changed_call_refuses_the_mods_that_make_it_through_the_api() {
        let (imports, built) = fixture();
        let uses = |id: &str| {
            let entry = serde_json::json!({ "id": id, "hash": "00" });
            let table = serde_json::json!({ "schema": 1, "made_for": "built", "entries": [entry] });
            (mod_surface::uses::UsesTable::read(table.to_string().as_bytes()).unwrap()).calls()
        };
        let mut game = built.clone();
        game.loads = Some(Loads {
            sdks: vec![],
            unused_calls: true,
        });
        let changed = game.calls[0].key.clone();
        game.calls[0].signature = "abcd".into();
        for id in [
            "handle:payload::Sender<T>::send",
            "fn:payload::quick",
            "type:Sender",
        ] {
            assert_eq!(
                imports.mismatch("built", &built, &game, Some(&uses(id))),
                None
            );
        }
        for item in ["Sender::send", "fn:quick", "type:Sender"] {
            game.wrappers.insert(item.into(), vec![changed.clone()]);
        }
        for (id, refused) in [
            ("handle:payload::Sender<T>::send", true),
            ("fn:payload::quick", true),
            ("type:Sender", true),
            ("handle:payload::Other::send", false),
            ("fn:payload::slow", false),
        ] {
            let why = imports.mismatch("built", &built, &game, Some(&uses(id)));
            assert_eq!(
                why.is_some_and(|why| why.contains(&changed)),
                refused,
                "{id}"
            );
        }
    }

    #[test]
    fn a_denied_call_counts_for_the_mods_that_use_it() {
        let imports = WasmImports {
            denied_calls: DENIED_CALLS.iter().map(|call| (*call).to_owned()).collect(),
            ..Default::default()
        };
        let uses = |call: &str| std::iter::once(call).collect::<UsedCalls>();
        assert_eq!(imports.refused_calls(None), DENIED_CALLS);
        assert_eq!(
            imports.refused_calls(Some(&uses("ClientHost::clipboard_text"))),
            DENIED_CALLS[..1]
        );
        assert_eq!(
            imports.refused_calls(Some(&uses("Hooks::tick"))),
            Vec::<String>::new()
        );
    }
}
