use super::*;
use std::fs;
use std::path::Path;

fn write_mod(dir: &Path, manifest: &str, files: &[(&str, &[u8])]) -> (Manifest, Content) {
    fs::write(dir.join("horizon-mod.toml"), manifest).unwrap();
    for (rel, body) in files {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let manifest = Manifest::parse(manifest).unwrap();
    let content = Content::read(dir, &manifest).unwrap();
    (manifest, content)
}

const BASE_MANIFEST: &str = "\
id = \"glow\"
name = \"Glow\"
version = \"0.1.0\"
api = \"0.2\"
side = \"both\"
capabilities = [\"registries\"]
";

fn complete_mod_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "data/glow/horizon/block/glow_stone.json",
            br#"{"template": "minecraft:stone"}"#,
        ),
        (
            "data/glow/horizon/item/glow_shard.json",
            br#"{"template": "minecraft:diamond"}"#,
        ),
        (
            "assets/glow/blockstates/glow_stone.json",
            br#"{"variants": {"": {"model": "glow:block/glow_stone"}}}"#,
        ),
        (
            "assets/glow/models/block/glow_stone.json",
            br#"{"parent": "minecraft:block/cube_all", "textures": {"all": "glow:block/glow_stone"}}"#,
        ),
        (
            "assets/glow/textures/block/glow_stone.png",
            b"\x89PNG\r\n\x1a\n",
        ),
        (
            "assets/glow/items/glow_stone.json",
            br#"{"model": {"type": "minecraft:model", "model": "glow:block/glow_stone"}}"#,
        ),
        (
            "assets/glow/items/glow_shard.json",
            br#"{"model": {"type": "minecraft:model", "model": "minecraft:item/diamond"}}"#,
        ),
        (
            "assets/glow/lang/en_us.json",
            br#"{"block.glow.glow_stone": "Glow Stone", "item.glow.glow_shard": "Glow Shard"}"#,
        ),
        (
            "data/glow/loot_table/blocks/glow_stone.json",
            br#"{"type": "minecraft:block", "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "glow:glow_stone"}]}]}"#,
        ),
        (
            "data/glow/recipe/glow_stone.json",
            br#"{"type": "minecraft:crafting_shaped", "pattern": ["SS"], "key": {"S": "glow:glow_shard"}, "result": {"id": "glow:glow_stone"}}"#,
        ),
        (
            "data/minecraft/tags/block/mineable/pickaxe.json",
            br#"{"values": ["glow:glow_stone"]}"#,
        ),
    ]
}

#[test]
fn valid_content_mod_passes_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &complete_mod_files());
    let report = check(&content, &manifest).unwrap();
    assert!(
        report.is_empty(),
        "unexpected findings: {:?}",
        report.findings
    );
}

#[test]
fn reports_missing_texture_with_file_field_and_expected_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    files.retain(|(p, _)| *p != "assets/glow/textures/block/glow_stone.png");
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    let errors: Vec<_> = report.errors().collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].file, "assets/glow/models/block/glow_stone.json");
    assert!(
        errors[0].message.contains(r#"textures["all"]"#),
        "{}",
        errors[0]
    );
    assert!(
        errors[0]
            .message
            .contains("assets/glow/textures/block/glow_stone.png"),
        "{}",
        errors[0]
    );
}

#[test]
fn reports_missing_blockstate_model_and_model_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "assets/glow/blockstates/glow_stone.json" {
            *body = br#"{"variants": {"": {"model": "glow:block/missing_model"}}}"#;
        }
        if *p == "assets/glow/models/block/glow_stone.json" {
            *body = br#"{"parent": "glow:block/missing_parent", "textures": {"all": "glow:block/glow_stone"}}"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    let errors: Vec<_> = report.errors().collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| {
        e.file == "assets/glow/blockstates/glow_stone.json"
            && e.message.contains(r#"variants[""].model"#)
            && e.message
                .contains("assets/glow/models/block/missing_model.json")
    }));
    assert!(errors.iter().any(|e| {
        e.file == "assets/glow/models/block/glow_stone.json"
            && e.message.contains("parent")
            && e.message
                .contains("assets/glow/models/block/missing_parent.json")
    }));
}

#[test]
fn reports_undeclared_recipe_item_with_suggestion_and_ignores_external_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "data/glow/recipe/glow_stone.json" {
            *body = br#"{
                    "type": "minecraft:crafting_shaped",
                    "pattern": ["SE"],
                    "key": {"S": "glow:glow_shrad", "E": "other_mod:essence"},
                    "result": {"id": "minecraft:stone"}
                }"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    let errors: Vec<_> = report.errors().collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].file, "data/glow/recipe/glow_stone.json");
    assert!(errors[0].message.contains(r#"key["S"]"#), "{}", errors[0]);
    assert!(
        errors[0].message.contains("Did you mean glow:glow_shard?"),
        "{}",
        errors[0]
    );
}

#[test]
fn reports_broken_tag_entry_and_missing_nested_tag_and_skips_custom_registry_tag_folders() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    files.push((
        "data/glow/tags/block/bright.json",
        br##"{"values": [{"id": "glow:nope"}, "#glow:missing_sub"]}"##,
    ));
    files.push((
        "data/glow/tags/custom_mod/custom_reg/anything.json",
        br##"{"values": ["glow:unverified", "#glow:also_unverified"]}"##,
    ));
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    let errors: Vec<_> = report.errors().collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| {
        e.file == "data/glow/tags/block/bright.json"
            && e.message.contains("values[0].id")
            && e.message.contains("glow:nope")
    }));
    assert!(errors.iter().any(|e| {
        e.file == "data/glow/tags/block/bright.json"
            && e.message.contains("values[1]")
            && e.message.contains("data/glow/tags/block/missing_sub.json")
    }));
}

#[test]
fn reports_undeclared_loot_table_item_and_block() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "data/glow/loot_table/blocks/glow_stone.json" {
            *body = br#"{
                    "type": "minecraft:block",
                    "pools": [{
                        "rolls": 1,
                        "conditions": [{"condition": "minecraft:block_state_property", "block": "glow:no_block"}],
                        "entries": [{"type": "minecraft:item", "name": "glow:no_item"}]
                    }]
                }"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    let errors: Vec<_> = report.errors().collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("pools[0].conditions[0].block"))
    );
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("pools[0].entries[0].name"))
    );
}

#[test]
fn missing_blockstate_is_error_unless_invisible() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    files.retain(|(p, _)| *p != "assets/glow/blockstates/glow_stone.json");
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(report.errors().any(|e| {
        e.file == "data/glow/horizon/block/glow_stone.json"
            && e.message
                .contains("assets/glow/blockstates/glow_stone.json")
    }));

    // Invisible render shape needs no blockstate.
    let dir2 = tempfile::tempdir().unwrap();
    for (p, body) in &mut files {
        if *p == "data/glow/horizon/block/glow_stone.json" {
            *body =
                br#"{"template": "minecraft:stone", "properties": {"render_shape": "INVISIBLE"}}"#;
        }
    }
    let (manifest2, content2) = write_mod(dir2.path(), BASE_MANIFEST, &files);
    let report2 = check(&content2, &manifest2).unwrap();
    assert!(!report2.has_errors(), "{:?}", report2.findings);
}

#[test]
fn warns_for_missing_loot_table_lang_item_def_and_client_side() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = "\
id = \"glow\"
name = \"Glow\"
version = \"0.1.0\"
api = \"0.2\"
capabilities = [\"registries\"]
";
    let mut files = complete_mod_files();
    files.retain(|(p, _)| {
        *p != "data/glow/loot_table/blocks/glow_stone.json"
            && *p != "assets/glow/lang/en_us.json"
            && *p != "assets/glow/items/glow_shard.json"
    });
    let (manifest, content) = write_mod(dir.path(), manifest, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(!report.has_errors(), "{:?}", report.findings);
    assert!(
        report
            .warnings()
            .any(|w| w.file == "horizon-mod.toml" && w.message.contains("side = \"both\""))
    );
    assert!(
        report
            .warnings()
            .any(|w| w.message.contains("no local loot table"))
    );
    assert!(report.warnings().any(|w| w.message.contains("en_us.json")));
    assert!(
        report
            .warnings()
            .any(|w| w.message.contains("no item definition"))
    );
}

#[test]
fn composite_child_override_downgrades_missing_parent_texture_to_warning() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "assets/glow/models/block/glow_stone.json" {
            *body = br#"{
                    "loader": "neoforge:composite",
                    "textures": {"all": "glow:block/missing_parent_tex"},
                    "children": {
                        "part": {"textures": {"all": "glow:block/glow_stone"}}
                    }
                }"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(!report.has_errors(), "{:?}", report.findings);
    assert!(
        report
            .warnings()
            .any(|w| w.message.contains("missing_parent_tex"))
    );
}

#[test]
fn compound_ingredient_reads_ingredients_only_when_children_absent() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "data/glow/recipe/glow_stone.json" {
            *body = br#"{
                    "type": "minecraft:crafting_shapeless",
                    "ingredients": [{
                        "neoforge:ingredient_type": "neoforge:compound",
                        "children": ["glow:glow_shard"],
                        "ingredients": ["glow:ignored_when_children_present"]
                    }],
                    "result": {"id": "glow:glow_stone"}
                }"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(!report.has_errors(), "{:?}", report.findings);

    // Control: when `children` is absent, `ingredients` IS checked.
    let dir2 = tempfile::tempdir().unwrap();
    for (p, body) in &mut files {
        if *p == "data/glow/recipe/glow_stone.json" {
            *body = br#"{
                    "type": "minecraft:crafting_shapeless",
                    "ingredients": [{
                        "neoforge:ingredient_type": "neoforge:compound",
                        "ingredients": ["glow:missing_item"]
                    }],
                    "result": {"id": "glow:glow_stone"}
                }"#;
        }
    }
    let (manifest2, content2) = write_mod(dir2.path(), BASE_MANIFEST, &files);
    let report2 = check(&content2, &manifest2).unwrap();
    assert!(
        report2
            .errors()
            .any(|e| e.message.contains("glow:missing_item"))
    );
}

#[test]
fn recipe_filter_downgrades_missing_recipe_ids_to_warning() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    files.push(("data/glow/recipe_filter/swap.json", br#"{"filters": []}"#));
    for (p, body) in &mut files {
        if *p == "data/glow/recipe/glow_stone.json" {
            *body = br#"{"type": "minecraft:crafting_shapeless", "ingredients": ["glow:filtered_out"], "result": {"id": "glow:glow_stone"}}"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(!report.has_errors(), "{:?}", report.findings);
    assert!(
        report
            .warnings()
            .any(|w| w.message.contains("glow:filtered_out"))
    );
}

#[test]
fn model_decoder_accepts_trailing_content_like_game_loader() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = complete_mod_files();
    for (p, body) in &mut files {
        if *p == "assets/glow/models/block/glow_stone.json" {
            *body = br#"{"parent": "minecraft:block/cube_all", "textures": {"all": "glow:block/glow_stone"}} {"trailing": true}"#;
        }
    }
    let (manifest, content) = write_mod(dir.path(), BASE_MANIFEST, &files);
    let report = check(&content, &manifest).unwrap();
    assert!(!report.has_errors(), "{:?}", report.findings);
}
