use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

#[test]
fn gameplay_fluid_tags_read_every_namespace_nested_paths_and_skip_malformed_files() {
    let root = std::env::temp_dir().join(format!(
        "horizon-gameplay-fluid-tags-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/minecraft/tags/fluid/nested")).unwrap();
    fs::create_dir_all(root.join("data/minecraft/tags/fluid/empty_subdir")).unwrap();
    fs::create_dir_all(root.join("data/c/tags/fluid")).unwrap();
    fs::create_dir_all(root.join("data/mymod/tags/fluid/deep")).unwrap();

    fs::write(
        root.join("data/minecraft/tags/fluid/water.json"),
        r##"{"values":["#c:water","#minecraft:nested/extra"]}"##,
    )
    .unwrap();
    fs::write(
        root.join("data/minecraft/tags/fluid/nested/extra.json"),
        r#"{"values":["minecraft:flowing_water"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("data/c/tags/fluid/water.json"),
        r##"{"values":["#mymod:deep/cool"]}"##,
    )
    .unwrap();
    fs::write(
        root.join("data/mymod/tags/fluid/deep/cool.json"),
        r#"{"values":["minecraft:water","mymod:custom_fluid"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("data/minecraft/tags/fluid/lava.json"),
        r#"{"values":["minecraft:lava","minecraft:flowing_lava"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("data/minecraft/tags/fluid/supports_lily_pad.json"),
        r##"{"values":["#c:water"]}"##,
    )
    .unwrap();
    fs::write(
        root.join("data/minecraft/tags/fluid/broken.json"),
        "{not valid json",
    )
    .unwrap();

    let tags = load_fluid_tags(&root).unwrap();
    let _ = fs::remove_dir_all(&root);

    // Vanilla FluidKind bit positions: FlowingWater = 1, Water = 2, FlowingLava = 3, Lava = 4.
    assert_eq!(tags.water, (1 << 1) | (1 << 2));
    assert_eq!(tags.lava, (1 << 3) | (1 << 4));
    assert_eq!(tags.supports_lily_pad, 1 << 2);
    assert_eq!(tags.supports_frogspawn, 0);
}

#[test]
fn cache_source_paths_include_fluid_tags_from_all_namespaces_and_nested_folders() {
    let root = std::env::temp_dir().join(format!(
        "horizon-cache-fluid-paths-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data/minecraft/tags/fluid/nested")).unwrap();
    fs::create_dir_all(root.join("data/c/tags/fluid")).unwrap();
    fs::create_dir_all(root.join("data/mymod/tags/fluid/deep")).unwrap();
    let vanilla = root.join("data/minecraft/tags/fluid/water.json");
    let nested = root.join("data/minecraft/tags/fluid/nested/extra.json");
    let convention = root.join("data/c/tags/fluid/water.json");
    let mod_deep = root.join("data/mymod/tags/fluid/deep/cool.json");
    for path in [&vanilla, &nested, &convention, &mod_deep] {
        fs::write(path, "{}").unwrap();
    }
    let paths = super::cache::source_paths(&root).unwrap();
    let _ = fs::remove_dir_all(&root);
    for expected in [&vanilla, &nested, &convention, &mod_deep] {
        assert!(paths.contains(expected), "missing {}", expected.display());
    }
    assert!(
        !paths.contains(&root.join("data/minecraft/tags/fluid/nested")),
        "directories must not be hashed as source files"
    );
}
