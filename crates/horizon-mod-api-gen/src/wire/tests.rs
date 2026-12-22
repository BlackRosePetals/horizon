/// The core hash covers what a codec module encodes beyond its `impl Wire` blocks
/// (`tag_tree`'s NBT discriminants), the same in a CRLF checkout as in an LF one.
#[test]
fn the_core_hash_covers_codec_helpers_whatever_the_line_ends() {
    let root = std::env::temp_dir().join(format!("horizon-codecs-{}", std::process::id()));
    let wire = root.join("crates/horizon-mod-vocab/src/wire");
    std::fs::create_dir_all(&wire).unwrap();
    std::fs::create_dir_all(root.join("crates/horizon-mod-api/src")).unwrap();
    std::fs::create_dir_all(root.join("crates/horizon-core/src")).unwrap();
    std::fs::write(root.join(super::NBT), NBT).unwrap();
    let hash = |tag_tree: &str| {
        std::fs::write(wire.join("tag_tree.rs"), tag_tree).unwrap();
        super::codecs(&root).unwrap().0
    };
    let helper = "pub fn tag(kind: u8) -> u8 {\n    match kind { 1 => 10, _ => 0 }\n}\nconst NOTE: &str = \"one\ntwo\";\n";
    let before = hash(helper);
    assert_ne!(before, hash(&helper.replace("10", "11")));
    assert_eq!(before, hash(&helper.replace('\n', "\r\n")));
    // The embedded network NBT's tag ids and limits.
    let nbt = |text: &str| {
        std::fs::write(root.join(super::NBT), text).unwrap();
        hash(helper)
    };
    assert_eq!(before, nbt(&NBT.replace("fn get", "fn find")));
    assert_ne!(before, nbt(&NBT.replace("=> 3", "=> 13")));
    assert_ne!(before, nbt(&NBT.replace("512", "511")));
    std::fs::write(root.join(super::NBT), NBT).unwrap();
    // The JSON shape of a type crossing as a string: its serde items, not the file's code.
    let models = root.join("crates/horizon-mod-vocab/src/models.rs");
    let json = |text: &str| {
        std::fs::write(&models, text).unwrap();
        hash(helper)
    };
    let shape = "#[derive(serde::Serialize, mod_api::Wire)]\n#[wire(via = String)]\npub struct Mesh { parts: Vec<Part> }\n#[derive(serde::Deserialize)]\nstruct Part { size: f32 }\nfn helper() {}\n";
    let with_shape = json(shape);
    assert_eq!(with_shape, json(&shape.replace("fn helper", "fn other")));
    assert_ne!(with_shape, json(&shape.replace("size", "width")));
    // The reported sources are the files the scan reads, not the `src`
    // directory roots, whose recursive fingerprint would subsume them.
    let sources = super::codecs(&root).unwrap().1;
    assert!(sources.contains(&wire.join("tag_tree.rs")), "{sources:?}");
    assert!(sources.iter().all(|path| path.is_file()), "{sources:?}");
    std::fs::remove_dir_all(&root).ok();
}

const NBT: &str = "impl Tag {\n    pub fn id(&self) -> u8 { match self { Self::End => 0, Self::Int(_) => 3 } }\n    pub fn get(&self) {}\n}\nimpl Default for Limits {\n    fn default() -> Self { Self { max_depth: 512 } }\n}\n";

/// `codecs` reads a file outside the codec module only when its text says `Wire for`, so an
/// `impl Wire` whose header splits that over two lines would cross unhashed (#18400). Every
/// hand-written codec of the tree it reads must be in a file it reads.
#[test]
fn every_hand_written_codec_is_in_a_file_the_core_hash_reads() {
    use syn::Item;
    fn test_only(attrs: &[syn::Attribute]) -> bool {
        attrs.iter().any(|a| {
            a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|id| id == "test")
        })
    }
    /// Whether `items` hold what `codecs`' `items` hashes: a `Wire` impl or a macro writing one.
    fn codec(items: &[Item]) -> bool {
        items.iter().any(|item| match item {
            Item::Impl(block) => {
                !test_only(&block.attrs)
                    && block.trait_.as_ref().is_some_and(|(_, path, _)| {
                        path.segments.last().is_some_and(|s| s.ident == "Wire")
                    })
            }
            Item::Macro(mac) => {
                mac.mac.path.is_ident("macro_rules")
                    && mac.mac.tokens.to_string().contains("Wire for")
            }
            Item::Mod(module) if !test_only(&module.attrs) => module
                .content
                .as_ref()
                .is_some_and(|(_, content)| codec(content)),
            _ => false,
        })
    }
    fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    // `codecs`' directories; below, the files it skips and the codec module it reads whole.
    for dir in ["crates/horizon-mod-vocab/src", "crates/horizon-mod-api/src"] {
        walk(&root.join(dir), &mut files);
    }
    let (mut read, mut unread) = (0, Vec::new());
    for path in files {
        let key = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if key.contains("tests")
            || key.contains("golden")
            || key.starts_with("crates/horizon-mod-vocab/src/wire/")
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        if !codec(&syn::parse_file(&text).unwrap().items) {
            continue;
        }
        // Read by the production filter: the file's codecs move the hash `codecs` gives.
        if core_hash_of(&key, &text) != core_hash_of(&key, "") {
            read += 1;
        } else {
            unread.push(key);
        }
    }
    assert!(
        unread.is_empty(),
        "codecs the core hash doesn't read: {unread:?}"
    );
    assert!(
        read > 0,
        "no hand-written codec found outside the codec module"
    );
}

#[test]
fn only_a_real_json_wire_attribute_pulls_in_serde_shapes() {
    let hash = |source: &str| core_hash_of("crates/horizon-mod-vocab/src/mesh.rs", source);
    let mesh = "#[derive(serde::Serialize, Wire)] struct Mesh { width: u32 }";
    let annotated = mesh.replace("struct Mesh", "#[wire(via = String)] struct Mesh");
    assert_eq!(
        hash(mesh),
        hash(&format!("/// Example: #[wire(via = String)]\n{mesh}"))
    );
    let compact = annotated.replace("via = String", "via=String");
    assert_eq!(hash(&annotated), hash(&compact));
    assert_ne!(hash(&compact), hash(&compact.replace("width", "height")));
    let nested = format!("mod inner {{ {compact} }}");
    assert_ne!(hash(&nested), hash(&nested.replace("width", "height")));
    assert_eq!(
        hash(mesh),
        hash(&format!("{mesh} #[cfg(test)] mod example {{ {compact} }}"))
    );
}

#[test]
fn production_and_conditional_json_types_keep_their_shape_checks() {
    let hash = |source: &str| core_hash_of("crates/horizon-mod-vocab/src/mesh.rs", source);
    for attrs in [
        "#[cfg(not(test))] #[wire(via = String)]",
        "#[cfg_attr(all(), wire(via = String))]",
        "#[cfg_attr(unix, cfg_attr(feature = \"mesh\", wire(via = String)))]",
    ] {
        let source = format!(
            "#[derive(serde::Serialize, Wire)] {attrs} struct Mesh {{ part: Part }}
                #[cfg_attr(all(), derive(serde::Serialize))] struct Part {{ width: u32 }}"
        );
        assert_ne!(
            hash(&source),
            hash(&source.replace("width", "height")),
            "{attrs}"
        );
    }
}

/// `codecs`' hash of a tree holding only `text` at `key` (and the real network NBT codec).
fn core_hash_of(key: &str, text: &str) -> u64 {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static RUN: AtomicUsize = AtomicUsize::new(0);
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::env::temp_dir().join(format!(
        "horizon-core-hash-{}-{}",
        std::process::id(),
        RUN.fetch_add(1, Ordering::Relaxed)
    ));
    let file = root.join(key);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(root.join("crates/horizon-mod-vocab/src")).unwrap();
    std::fs::create_dir_all(root.join("crates/horizon-mod-api/src")).unwrap();
    std::fs::create_dir_all(root.join(super::NBT).parent().unwrap()).unwrap();
    std::fs::copy(repo.join(super::NBT), root.join(super::NBT)).unwrap();
    std::fs::write(&file, text).unwrap();
    let hash = super::codecs(&root).unwrap().0;
    std::fs::remove_dir_all(&root).ok();
    hash
}

/// A codec written with a qualified path (`impl crate::wire::Wire for …`) is in the core
/// hash: an edit to its body alone, the bytes it writes, moves it (#18400).
#[test]
fn a_qualified_wire_impls_body_is_in_the_core_hash() {
    let key = "crates/horizon-mod-vocab/src/entity/attachment_query.rs";
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(repo.join(key)).unwrap();
    assert!(text.contains("impl crate::wire::Wire for AttachmentWriteToken {"));
    let body = "out.put(&generation);";
    assert_eq!(text.matches(body).count(), 1);
    assert_ne!(
        core_hash_of(key, &text),
        core_hash_of(key, &text.replace(body, "out.put(&(generation + 1));"))
    );
}

/// A wasm guest builds an `EntityTypeKey` from its slot without the native `from_slot`
/// (`entity/types.rs`), in code neither hash reads and no native test runs (#18400). It is
/// pinned here as written; it is the only wasm-only branch of the projections
/// `wire_layout_tests` covers outside the codec module (`AttachmentBatch::query`'s is no codec).
#[test]
fn a_guest_keeps_an_entity_type_keys_slot() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let wasm_only = "#[cfg(target_arch = \"wasm32\")]";
    let read = |key: &str| std::fs::read_to_string(repo.join(key)).unwrap();
    let branches: Vec<(&str, usize)> = [
        "crates/horizon-core/src/identifier.rs",
        "crates/horizon-mod-runtime/src/attachments/index.rs",
        "crates/horizon-mod-vocab/src/client/keyframe_animation.rs",
        "crates/horizon-mod-vocab/src/client/model_instance.rs",
        "crates/horizon-mod-vocab/src/client/posed_parts.rs",
        "crates/horizon-mod-vocab/src/client/render_pipeline.rs",
        "crates/horizon-mod-vocab/src/content/registry_keys.rs",
        "crates/horizon-mod-vocab/src/entity/attachment_query.rs",
        "crates/horizon-mod-vocab/src/entity/types.rs",
        "crates/horizon-mod-vocab/src/item/item_stack.rs",
        "crates/horizon-mod-vocab/src/item/storage.rs",
        "crates/horizon-mod-vocab/src/item/types.rs",
        "crates/horizon-mod-vocab/src/world/ticket_controller.rs",
    ]
    .into_iter()
    .map(|key| (key, read(key).matches(wasm_only).count()))
    .filter(|(_, count)| *count > 0)
    .collect();
    assert_eq!(
        branches,
        [
            ("crates/horizon-mod-vocab/src/entity/attachment_query.rs", 1),
            ("crates/horizon-mod-vocab/src/entity/types.rs", 1),
        ],
        "a new wasm-only branch in a projection's helpers needs pinning here"
    );
    let file = syn::parse_file(&read("crates/horizon-mod-vocab/src/entity/types.rs")).unwrap();
    let try_from = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Impl(block)
                if quote::ToTokens::to_token_stream(&block.self_ty).to_string()
                    == "EntityTypeKey"
                    && block.trait_.as_ref().is_some_and(|(_, path, _)| {
                        quote::ToTokens::to_token_stream(path).to_string() == "TryFrom < u32 >"
                    }) =>
            {
                block.items.iter().find_map(|item| match item {
                    syn::ImplItem::Fn(f) if f.sig.ident == "try_from" => Some(f),
                    _ => None,
                })
            }
            _ => None,
        })
        .expect("EntityTypeKey's TryFrom<u32>");
    let guest: Vec<String> = try_from
        .block
        .stmts
        .iter()
        .filter_map(|stmt| match stmt {
            syn::Stmt::Expr(syn::Expr::Block(block), _)
                if block.attrs.iter().any(|attr| {
                    quote::ToTokens::to_token_stream(attr).to_string()
                        == "# [cfg (target_arch = \"wasm32\")]"
                }) =>
            {
                Some(quote::ToTokens::to_token_stream(&block.block).to_string())
            }
            _ => None,
        })
        .collect();
    let expected = syn::parse_str::<syn::Block>("{ Ok(Self(slot)) }").unwrap();
    assert_eq!(
        guest,
        [quote::ToTokens::to_token_stream(&expected).to_string()]
    );
}

/// The core hash covers the file roots' selectors: swapping two refuses mods built before.
#[test]
fn swapped_file_roots_change_the_core_hash() {
    let mut roots = super::FILE_ROOTS.to_vec();
    let before = super::core(0, &roots);
    let (config, data) = (roots[0].0, roots[1].0);
    roots[0].0 = data;
    roots[1].0 = config;
    assert_ne!(before, super::core(0, &roots));
}

/// The generated impls depend on the hand-written `Wire` impls the generator skips, so an
/// edit to that file must rerun the build script.
#[test]
#[ignore = "daily"]
fn enchantment_damage_registrar_and_callback_cross_to_wire() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let generated = crate::sources(&root, crate::FillMode::Require).unwrap();
            let included = [
                ("mod_api_generated.rs", generated.hooks.as_str()),
                ("mod_api_generated_host.rs", generated.host.as_str()),
                ("mod_api_host_areas.rs", generated.areas.as_str()),
            ];
            let providers = crate::capability_providers::generate(&root, &included)
                .unwrap()
                .0;
            let mut surface_included = included.to_vec();
            surface_included.push(("capability_providers_generated.rs", providers.as_str()));
            let surface = super::surface(&root, &surface_included).unwrap();
            for (owner, name) in [
                ("EnchantmentDamageEffects", "register"),
                ("EnchantmentDamageEffect", "apply"),
                ("Hooks", "register_enchantment_damage_effects"),
            ] {
                assert!(
                    surface
                        .methods
                        .iter()
                        .any(|method| method.owner == owner && method.name == name)
                );
            }
            super::generate(&root, &included).unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
#[ignore = "daily"]
fn a_worldgen_part_method_crosses_and_waits_for_its_group_as_a_worker_call() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let generated = crate::sources(&root, crate::FillMode::Require).unwrap();
            let included = [
                ("mod_api_generated.rs", generated.hooks.as_str()),
                ("mod_api_generated_host.rs", generated.host.as_str()),
                ("mod_api_host_areas.rs", generated.areas.as_str()),
            ];
            let providers = crate::capability_providers::generate(&root, &included)
                .unwrap()
                .0;
            let mut surface_included = included.to_vec();
            surface_included.push(("capability_providers_generated.rs", providers.as_str()));
            let surface = super::surface(&root, &surface_included).unwrap();
            let class = |name: &str| {
                let method = surface
                    .methods
                    .iter()
                    .find(|method| method.owner == "BlockPart" && method.name == name)
                    .unwrap_or_else(|| panic!("BlockPart::{name} does not cross"));
                super::call_class(&surface.types, method)
            };
            assert_eq!(class("on_tree_grow"), "super::Call::Worker");
            assert_eq!(class("is_ladder"), "super::Call::Hook");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
#[ignore = "daily"]
fn the_hand_written_wire_impls_are_tracked_sources() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let generated = crate::sources(&root, crate::FillMode::Require).unwrap();
            let included = [
                ("mod_api_generated.rs", generated.hooks.as_str()),
                ("mod_api_generated_host.rs", generated.host.as_str()),
                ("mod_api_host_areas.rs", generated.areas.as_str()),
            ];
            let sources = super::generate(&root, &included).unwrap().sources;
            assert!(
                sources
                    .iter()
                    .any(|p| p.ends_with("crates/horizon-mod-vocab/src/wire/wire_types.rs"))
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
#[ignore = "daily"]
fn layout_includes_private_borrowed_shapes() {
    // What the calls carry: each call's signature, which covers the borrowed shapes.
    fn layout(surface: &super::Surface<'_>) -> Vec<u64> {
        surface
            .methods
            .iter()
            .map(|m| super::names::signature(&surface.types, m))
            .collect()
    }
    let run = || {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let generated = crate::sources(&root, crate::FillMode::Require).unwrap();
        let providers = crate::capability_providers::generate(&root, &[]).unwrap().0;
        let included = [
            ("mod_api_generated.rs", generated.hooks.as_str()),
            ("mod_api_generated_host.rs", generated.host.as_str()),
            ("mod_api_host_areas.rs", generated.areas.as_str()),
            ("capability_providers_generated.rs", providers.as_str()),
        ];
        let mut surface = super::surface(&root, &included).unwrap();
        let baseline = layout(&surface);
        assert!(
            surface
                .types
                .defs
                .iter()
                .filter(|def| def.lifetimes == 0)
                .all(|def| matches!(def.borrowed, super::ty::BorrowedShape::None)),
            "owned fields must not be classified by the call generator"
        );
        let append = surface
            .types
            .defs
            .iter()
            .position(|d| d.append.is_some())
            .unwrap();
        assert!(matches!(
            surface.types.defs[append].borrowed,
            super::ty::BorrowedShape::None
        ));
        surface.types.defs[append].append.as_mut().unwrap().field += 1;
        assert_ne!(baseline, layout(&surface));
        surface.types.defs[append].append.as_mut().unwrap().field -= 1;
        let projection = surface
            .types
            .defs
            .iter_mut()
            .find(|d| d.projection.is_some())
            .unwrap();
        assert!(matches!(
            projection.borrowed,
            super::ty::BorrowedShape::None
        ));
        projection.projection.as_mut().unwrap()[0].ty = super::ty::Ty::Unit;
        assert_ne!(baseline, layout(&surface));
        let before_borrowed = layout(&surface);
        let borrowed = surface
            .types
            .defs
            .iter_mut()
            .find_map(|def| {
                if def.lifetimes == 0 {
                    return None;
                }
                match &mut def.borrowed {
                    super::ty::BorrowedShape::Record(fields) => fields.first_mut(),
                    _ => None,
                }
            })
            .expect("a borrowed call record");
        borrowed.ty = super::ty::Ty::Unit;
        assert_ne!(before_borrowed, layout(&surface));
    };
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
/// The book renders the coverage page from the generator at build time; what the page
/// promises is checked here, against the generator itself.
#[test]
#[ignore = "daily"]
fn coverage_page_is_well_formed() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let page = super::generate_coverage(&root).unwrap();
            let mut lines = page.lines();
            assert_eq!(lines.next(), Some("# Wire boundary coverage"));
            let header = "| Method | Status | Reason |";
            let rows: Vec<Vec<&str>> = page
                .lines()
                .skip_while(|line| *line != header)
                .skip(2)
                .take_while(|line| line.starts_with('|'))
                .filter(|line| !line.trim().is_empty())
                .map(|line| line.trim_matches('|').split(" | ").map(str::trim).collect())
                .collect();
            assert!(
                rows.len() > 100,
                "the table lists the surface: {} rows",
                rows.len()
            );
            let mut methods = std::collections::BTreeSet::new();
            for row in &rows {
                assert_eq!(row.len(), 3, "three cells: {row:?}");
                assert!(
                    row.iter().all(|cell| !cell.is_empty()),
                    "no empty cell: {row:?}"
                );
                assert!(matches!(row[1], "crosses" | "gap"), "a status: {row:?}");
                assert!(methods.insert(row[0]), "each method once: {}", row[0]);
            }
            for owner in ["Host", "ServerHost", "ClientHost", "Registrar"] {
                assert!(
                    methods
                        .iter()
                        .any(|m| m.starts_with(&format!("`{owner}::"))),
                    "the page lists {owner}'s methods"
                );
            }
            assert!(
                page.contains("Required gap total: 0."),
                "required boundary methods must not silently lose coverage"
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
