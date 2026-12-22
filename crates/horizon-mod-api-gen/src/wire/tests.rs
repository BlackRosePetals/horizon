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

/// The gate compares what grew only between builds of one revision, so a revision it took as
/// absent would let every growth pass.
#[test]
fn a_wire_revision_is_read_in_every_spelling_or_refused() {
    use super::read_revision;
    for (source, revision) in [
        ("pub const REVISION: u32 = 4;", Some(4)),
        ("pub const REVISION: u32 = 4u32;", Some(4)),
        ("pub(crate) const REVISION : u32 =\n    1_0_u32;", Some(10)),
        ("pub const REVISION: u32 = 0x1F;", Some(31)),
        (
            "//! No [`REVISION`] yet.\n/// REVISION\npub const OTHER: u32 = 4;",
            None,
        ),
    ] {
        assert_eq!(read_revision(source), Ok(revision), "{source}");
    }
    for source in [
        "pub const REVISION: u32 = OTHER + 1;",
        "pub const REVISION: u32 = 4i64 as u32;",
        "pub const REVISION: u32 = 5_000_000_000;",
        "pub static REVISION: u32 = 4;",
        "pub use crate::other::REVISION;",
        "revision! { REVISION = 4 }",
        "#[cfg(a)]\npub const REVISION: u32 = 4;\n#[cfg(b)]\npub const REVISION: u32 = 5;",
        "pub const REVISION: u32 = ;",
    ] {
        assert!(read_revision(source).is_err(), "{source}");
    }
}
