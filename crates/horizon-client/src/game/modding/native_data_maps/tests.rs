use super::*;
use serde_json::json;

#[test]
fn data_map_read_refuses_lossy_payloads_instead_of_successful_substitutes() {
    for value in [
        json!({"nested": [null]}),
        json!(9223372036854775809_u64),
        json!(u64::MAX),
    ] {
        let maps = DataMaps {
            maps: BTreeMap::from([(
                "minecraft:item".to_owned(),
                HashMap::from([(
                    "test:map".to_owned(),
                    MapValues::Json(BTreeMap::from([("minecraft:stone".to_owned(), value)])),
                )]),
            )]),
            ..DataMaps::default()
        };
        assert_eq!(
            maps.value("minecraft:item", "test:map", "minecraft:stone"),
            Err(mod_api::DataMapError::Undecodable)
        );
        assert_eq!(
            maps.value("minecraft:item", "test:map", "minecraft:air"),
            Ok(None)
        );
    }
}

#[test]
fn builtin_store_is_registered_without_mod_types() {
    let builtin = super::super::neoforge_mob_maps::load(
        &horizon_world::loot::PackOverlay::NONE,
        |_| None,
        |_, _| true,
        Default::default(),
    )
    .unwrap();
    let maps = DataMaps::default().with_builtins(builtin);
    assert_eq!(maps.registries().len(), 5);
    assert_eq!(
        maps.value(
            "minecraft:item",
            "neoforge:villager_compostables",
            "minecraft:wheat_seeds"
        ),
        Ok(Some(Tag::compound([(
            "can_villager_compost",
            Tag::Byte(1)
        )])))
    );
}

/// Registries for tests: items, blocks and entity types; entity type ids
/// listed, item and block ids not, and the tags given by registry.
#[derive(Default)]
struct Fixture {
    tags: HashMap<(&'static str, &'static str), Vec<&'static str>>,
}
impl Fixture {
    fn with(tags: &[(&'static str, &'static str, &[&'static str])]) -> Self {
        Self {
            tags: tags
                .iter()
                .map(|(registry, tag, members)| ((*registry, *tag), members.to_vec()))
                .collect(),
        }
    }
}
impl MapRegistries for Fixture {
    fn known(&self, registry: &str) -> bool {
        ["minecraft:item", "minecraft:block", "minecraft:entity_type"].contains(&registry)
    }
    fn contains(&self, registry: &str, entry: &str) -> bool {
        registry != "minecraft:entity_type"
            || [
                "minecraft:pig",
                "minecraft:stray",
                "minecraft:skeleton",
                "minecraft:cow",
            ]
            .contains(&entry)
    }
    fn tag(&self, registry: &str, tag: &str) -> Vec<String> {
        self.tags
            .iter()
            .filter(|((r, t), _)| *r == registry && *t == tag)
            .flat_map(|(_, members)| members.iter().map(|m| (*m).to_owned()))
            .collect()
    }
}

fn ty(id: &str, registry: &str) -> DataMapType {
    DataMapType::new(id, registry)
}

fn files(list: &[(&str, &[Value])]) -> Vec<(String, Vec<Vec<u8>>)> {
    list.iter()
        .map(|(key, versions)| {
            (
                (*key).to_owned(),
                versions
                    .iter()
                    .map(|v| v.to_string().into_bytes())
                    .collect(),
            )
        })
        .collect()
}

fn load(files: &[(String, Vec<Vec<u8>>)]) -> DataMaps {
    let registries = Fixture::with(&[(
        "minecraft:item",
        "minecraft:logs",
        &["minecraft:oak_log", "minecraft:birch_log"],
    )]);
    DataMaps::load(
        &[ty("mymod:fuel", "minecraft:item")],
        &horizon_world::loot::PackOverlay {
            files,
            ..horizon_world::loot::PackOverlay::NONE
        },
        &registries,
    )
}

fn get<'a>(maps: &'a DataMaps, entry: &str) -> Option<&'a Value> {
    let MapValues::Json(values) = &maps.maps["minecraft:item"]["mymod:fuel"] else {
        panic!("JSON map");
    };
    values.get(entry)
}

#[test]
fn a_value_reads_as_nbt_and_a_map_no_mod_registered_is_refused() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[json!({"values": {
            "minecraft:coal": 1600,
            "minecraft:stick": {"burn": 3_000_000_000_i64}
        }})],
    )]);
    let maps = load(&f);
    let value = |registry: &str, type_id: &str, entry: &str| maps.value(registry, type_id, entry);
    assert_eq!(
        value("minecraft:item", "mymod:fuel", "minecraft:coal"),
        Ok(Some(Tag::Int(1600)))
    );
    assert_eq!(
        value("minecraft:item", "mymod:fuel", "minecraft:stick"),
        Ok(Some(Tag::Compound(
            [("burn".into(), Tag::Long(3_000_000_000))]
                .into_iter()
                .collect()
        )))
    );
    assert_eq!(
        value("minecraft:item", "mymod:fuel", "minecraft:stone"),
        Ok(None)
    );
    assert_eq!(
        value("minecraft:block", "mymod:fuel", "minecraft:coal"),
        Err(mod_api::DataMapError::UnknownType)
    );
    assert_eq!(
        value("minecraft:item", "mymod:other", "minecraft:coal"),
        Err(mod_api::DataMapError::UnknownType)
    );
}

#[test]
fn registries_with_a_type_are_listed_once_in_id_order() {
    let maps = DataMaps::load(
        &[
            ty("mymod:b", "minecraft:block"),
            ty("mymod:a", "minecraft:item"),
            ty("mymod:c", "minecraft:block"),
            ty("mymod:d", "test:nowhere"),
        ],
        &horizon_world::loot::PackOverlay::NONE,
        &Fixture::default(),
    );
    assert_eq!(maps.registries(), ["minecraft:block", "minecraft:item"]);
}

#[test]
fn a_map_on_any_registry_resolves_ids_tags_and_lists_whole() {
    // `minecraft:ghost` is not in the fixture's entity types: a tag naming
    // an id the registry doesn't hold publishes nothing for it.
    let registries = Fixture::with(&[(
        "minecraft:entity_type",
        "minecraft:skeletons",
        &["minecraft:skeleton", "minecraft:stray", "minecraft:ghost"],
    )]);
    let f = files(&[(
        "data_maps/test:entity_type/weight",
        &[json!({"values": {
            "minecraft:pig": 3,
            "#minecraft:skeletons": 5,
            "minecraft:missing": 9
        }})],
    )]);
    let maps = DataMaps::load(
        &[ty("test:weight", "minecraft:entity_type")],
        &horizon_world::loot::PackOverlay {
            files: &f,
            ..horizon_world::loot::PackOverlay::NONE
        },
        &registries,
    );
    let value = |entry| maps.value("minecraft:entity_type", "test:weight", entry);
    assert_eq!(value("minecraft:pig"), Ok(Some(Tag::Int(3))));
    assert_eq!(value("minecraft:stray"), Ok(Some(Tag::Int(5))));
    assert_eq!(value("minecraft:cow"), Ok(None));
    // An id the registry doesn't hold is skipped.
    assert_eq!(value("minecraft:missing"), Ok(None));
    // A tag member the registry doesn't hold is skipped with the plain ids.
    assert_eq!(value("minecraft:ghost"), Ok(None));
    assert_eq!(
        maps.entries("minecraft:entity_type", "test:weight"),
        Ok(vec![
            ("minecraft:pig".to_owned(), Tag::Int(3)),
            ("minecraft:skeleton".to_owned(), Tag::Int(5)),
            ("minecraft:stray".to_owned(), Tag::Int(5)),
        ])
    );
    assert_eq!(maps.registries(), ["minecraft:entity_type"]);
}

/// A mod-declared datapack registry the command ids do not list is checked
/// against the world's loaded entries; a registry with no source of ids
/// still accepts an entry, as before.
#[test]
fn a_declared_datapack_registry_rejects_unknown_ids() {
    // The declaration the process reads, as a registering mod's would be.
    mod_api::__private::install_process_datapack_registry_declarations(vec![
        mod_api::DatapackRegistryDeclaration {
            mod_id: "example".into(),
            key: "example:spell".into(),
            fields: vec![mod_api::DatapackField::required(
                "power",
                mod_api::DatapackFieldKind::Int { min: 0, max: 100 },
            )],
            sync: mod_api::DatapackRegistrySync::Required,
        },
    ]);
    let set =
        mod_api::DatapackRegistrySet::with_entries_for_testing("example:spell", &["example:fire"]);
    let items = horizon_client::items::Items::empty();
    let registries = WorldRegistries::new(
        [],
        Some(&set),
        &items,
        std::path::Path::new("unused"),
        &horizon_world::loot::PackOverlay::NONE,
    );
    assert!(
        !registries.contains("example:spell", "example:ice"),
        "an id the world never loaded is refused"
    );
    assert!(registries.contains("example:spell", "example:fire"));
    // No source of ids, no refusal: a typed registry the sync did not
    // list (the ids branch above covers the listed ones).
    assert!(registries.contains("minecraft:some_typed", "whatever"));
}

#[test]
fn a_value_counts_only_when_its_own_conditions_hold() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[json!({"values": {
            "minecraft:coal": 1,
            "minecraft:stick": {"neoforge:conditions": [
                {"type": "neoforge:mod_loaded", "modid": "absent"}], "value": 2},
            "minecraft:planks": {"neoforge:conditions": [
                {"type": "neoforge:true"}], "value": 3}
        }})],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!(1)));
    assert_eq!(get(&maps, "minecraft:stick"), None);
    assert_eq!(get(&maps, "minecraft:planks"), Some(&json!(3)));
}

#[test]
fn values_attach_to_entries_and_to_every_member_of_a_tag() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[json!({"values": {
            "minecraft:coal": {"burn": 1600},
            "stick": 100,
            "#minecraft:logs": {"burn": 300}
        }})],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!({"burn": 1600})));
    // An id without a namespace is a `minecraft` one.
    assert_eq!(get(&maps, "minecraft:stick"), Some(&json!(100)));
    assert_eq!(get(&maps, "minecraft:oak_log"), Some(&json!({"burn": 300})));
    assert_eq!(
        get(&maps, "minecraft:birch_log"),
        Some(&json!({"burn": 300}))
    );
    assert_eq!(get(&maps, "minecraft:stone"), None);
}

#[test]
fn a_newer_file_overrides_and_replace_clears_what_came_before() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[
            json!({"values": {"minecraft:coal": 1, "minecraft:stick": 2}}),
            json!({"values": {"minecraft:coal": 10}}),
        ],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!(10)));
    assert_eq!(get(&maps, "minecraft:stick"), Some(&json!(2)));
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[
            json!({"values": {"minecraft:coal": 1, "minecraft:stick": 2}}),
            json!({"replace": true, "values": {"minecraft:coal": 10}}),
        ],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!(10)));
    assert_eq!(get(&maps, "minecraft:stick"), None);
}

#[test]
fn remove_takes_entries_and_tags_away_after_the_files_own_values() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[
            json!({"values": {"#minecraft:logs": 5, "minecraft:coal": 1}}),
            // The file's own value for coal is attached, then removed.
            json!({"values": {"minecraft:coal": 9}, "remove": ["minecraft:coal", "#minecraft:logs"]}),
        ],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), None);
    assert_eq!(get(&maps, "minecraft:oak_log"), None);
}

#[test]
fn the_wrapper_form_gives_its_value_and_a_plain_object_is_a_value() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[json!({"values": {
            "minecraft:coal": {"value": {"burn": 3}, "replace": true},
            "minecraft:stick": {"value": 1, "other": 2}
        }})],
    )]);
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!({"burn": 3})));
    // More than `value` and `replace`: the object is the data.
    assert_eq!(
        get(&maps, "minecraft:stick"),
        Some(&json!({"value": 1, "other": 2}))
    );
}

#[test]
fn a_bad_file_is_skipped_alone_and_bad_types_are_left_out() {
    let mut f = files(&[(
        "data_maps/mymod:item/fuel",
        &[json!({"values": {"minecraft:coal": 1}})],
    )]);
    f[0].1.insert(0, b"{nope".to_vec());
    f[0].1
        .push(json!({"nothing": true}).to_string().into_bytes());
    let maps = load(&f);
    assert_eq!(get(&maps, "minecraft:coal"), Some(&json!(1)));
    let maps = DataMaps::load(
        &[
            ty("minecraft:fuel", "minecraft:item"),
            ty("mymod:x", "test:nowhere"),
            ty("nonamespace", "minecraft:item"),
            ty("mymod:a", "minecraft:block"),
            ty("mymod:a", "minecraft:block"),
        ],
        &horizon_world::loot::PackOverlay::NONE,
        &Fixture::default(),
    );
    // Only the one good type, registered once, empty.
    assert_eq!(maps.maps.len(), 1);
    let blocks = &maps.maps["minecraft:block"];
    assert_eq!(blocks.len(), 1);
    assert!(matches!(&blocks["mymod:a"], MapValues::Json(values) if values.is_empty()));
}

#[test]
fn conditional_layers_are_skipped_before_replace_and_remove() {
    let f = files(&[(
        "data_maps/mymod:item/fuel",
        &[
            json!({"values":{"minecraft:coal":1}}),
            json!({"neoforge:conditions":[{"type":"unsupported"}],"replace":true}),
            json!({"neoforge:conditions":[{"type":"neoforge:mod_loaded","modid":"provider"}],"remove":["minecraft:coal"],"values":{"minecraft:stick":2}}),
        ],
    )]);
    let off = load(&f);
    assert_eq!(get(&off, "minecraft:coal"), Some(&json!(1)));
    assert!(get(&off, "minecraft:stick").is_none());
    let enabled = horizon_world::conditions::LoadConditions::new(["provider"]);
    let on = DataMaps::load(
        &[ty("mymod:fuel", "minecraft:item")],
        &horizon_world::loot::PackOverlay {
            files: &f,
            conditions: &enabled,
            hidden: &[],
        },
        &Fixture::default(),
    );
    assert!(get(&on, "minecraft:coal").is_none());
    assert_eq!(get(&on, "minecraft:stick"), Some(&json!(2)));
}

#[test]
fn block_maps_read_the_block_tags() {
    let registries =
        Fixture::with(&[("minecraft:block", "minecraft:logs", &["minecraft:oak_log"])]);
    let f = files(&[(
        "data_maps/mymod:block/hardness",
        &[json!({"values": {"#minecraft:logs": 2}})],
    )]);
    let maps = DataMaps::load(
        &[ty("mymod:hardness", "minecraft:block")],
        &horizon_world::loot::PackOverlay {
            files: &f,
            ..horizon_world::loot::PackOverlay::NONE
        },
        &registries,
    );
    let MapValues::Json(map) = &maps.maps["minecraft:block"]["mymod:hardness"] else {
        panic!("JSON map");
    };
    assert_eq!(map.get("minecraft:oak_log"), Some(&json!(2)));
}

#[test]
fn mergers_per_entry_replace_partial_removals_and_literal_keys() {
    let f = files(&[
        (
            "data_maps/mymod:item/tags_list",
            &[
                json!({
                    "values": {
                        "minecraft:coal": ["a", "b"],
                        "minecraft:stick": ["x", "y"]
                    }
                }),
                json!({
                    "values": {
                        "minecraft:coal": ["b", "c"],
                        "minecraft:stick": {"value": ["z"], "replace": true}
                    },
                    "remove": [
                        {"key": "minecraft:coal", "remover": ["a"]}
                    ]
                }),
            ],
        ),
        (
            "data_maps/mymod:item/props",
            &[
                json!({
                    "values": {
                        "minecraft:coal": {"a": 1, "nested": {"k1": true, "k2": false}}
                    }
                }),
                json!({
                    "values": {
                        "minecraft:coal": {"b": 2, "nested": {"k2": true, "k3": 3}}
                    },
                    "remove": [
                        {"key": "minecraft:coal", "remover": ["a"]}
                    ]
                }),
            ],
        ),
        (
            "data_maps/mymod:item/scores",
            &[
                json!({"values": {"custom/key": 10}}),
                json!({"values": {"custom/key": 15}}),
            ],
        ),
    ]);
    let types = [
        DataMapType::new("mymod:tags_list", "minecraft:item")
            .merger(DataMapMerger::ListUnique)
            .remover(DataMapRemover::ListItems),
        DataMapType::new("mymod:props", "minecraft:item")
            .merger(DataMapMerger::ObjectDeepMerge)
            .remover(DataMapRemover::ObjectKeys),
        DataMapType::new("mymod:scores", "minecraft:item")
            .merger(DataMapMerger::Sum)
            .entry_key(DataMapEntryKey::Literal),
    ];
    let maps = DataMaps::load(
        &types,
        &horizon_world::loot::PackOverlay {
            files: &f,
            ..horizon_world::loot::PackOverlay::NONE
        },
        &Fixture::default(),
    );
    let MapValues::Json(list_map) = &maps.maps["minecraft:item"]["mymod:tags_list"] else {
        panic!("list map");
    };
    assert_eq!(list_map.get("minecraft:coal"), Some(&json!(["b", "c"])));
    assert_eq!(list_map.get("minecraft:stick"), Some(&json!(["z"])));

    let MapValues::Json(props_map) = &maps.maps["minecraft:item"]["mymod:props"] else {
        panic!("props map");
    };
    assert_eq!(
        props_map.get("minecraft:coal"),
        Some(&json!({"b": 2, "nested": {"k1": true, "k2": true, "k3": 3}}))
    );

    assert_eq!(
        maps.value("minecraft:item", "mymod:scores", "custom/key"),
        Ok(Some(Tag::Int(25)))
    );
}

#[test]
fn merged_synced_map_decodes_on_server_and_client_reporting_malformed_entry() {
    struct TraitsMap;
    impl mod_api::DataMap for TraitsMap {
        type Entry = mod_api::ItemKey;
        type Value = Vec<String>;
        fn id(&self) -> &str {
            "mymod:traits"
        }
        fn merger(&self) -> DataMapMerger {
            DataMapMerger::ListAppend
        }
        fn remover(&self) -> DataMapRemover {
            DataMapRemover::ListItems
        }
        fn sync(&self) -> DataMapSync {
            DataMapSync::Optional
        }
        fn decode(&self, value: &Tag) -> Option<Vec<String>> {
            let Tag::List(items) = value else {
                return None;
            };
            items
                .iter()
                .map(|item| match item {
                    Tag::String(s) => s.to_string().ok(),
                    _ => None,
                })
                .collect()
        }
    }

    struct StoreHost<'a>(&'a DataMaps);
    impl mod_api::prelude::DataMapsBackend for StoreHost<'_> {
        fn data_map_value(
            &self,
            registry: &str,
            entry: &str,
            map: &str,
        ) -> Result<Option<Tag>, mod_api::DataMapError> {
            self.0.value(registry, map, entry)
        }
        fn data_map_entries(
            &self,
            registry: &str,
            map: &str,
        ) -> Result<Vec<(String, Tag)>, mod_api::DataMapError> {
            self.0.entries(registry, map)
        }
    }
    use mod_api::__private::game::BackendRefOf;
    impl mod_api::Host for StoreHost<'_> {
        fn backend(&self) -> Option<mod_api::BackendRef<'_>> {
            Some(mod_api::BackendRef::of(self))
        }
    }
    mod_api::impl_host_areas!(StoreHost<'_>);
    impl mod_api::Backend for StoreHost<'_> {}
    mod_api::impl_backend_areas!(StoreHost<'_>, except(data_maps));

    let f = files(&[(
        "data_maps/mymod:item/traits",
        &[
            json!({
                "values": {
                    "minecraft:apple": ["sweet", "crisp"],
                    "minecraft:coal": "not_a_list",
                    "minecraft:stick": ["wood"]
                }
            }),
            json!({
                "values": {
                    "minecraft:apple": ["red"],
                    "minecraft:stick": ["fuel"]
                },
                "remove": [
                    {"key": "minecraft:apple", "remover": ["crisp"]}
                ]
            }),
        ],
    )]);
    let server_maps = DataMaps::load(
        &[mod_api::DataMapType::new("mymod:traits", "minecraft:item")
            .merger(DataMapMerger::ListAppend)
            .remover(DataMapRemover::ListItems)
            .sync(DataMapSync::Optional)],
        &horizon_world::loot::PackOverlay {
            files: &f,
            ..horizon_world::loot::PackOverlay::NONE
        },
        &Fixture::default(),
    );

    let expected = vec![
        Ok((
            "minecraft:apple".to_owned(),
            vec!["sweet".to_owned(), "red".to_owned()],
        )),
        Err("minecraft:coal".to_owned()),
        Ok((
            "minecraft:stick".to_owned(),
            vec!["wood".to_owned(), "fuel".to_owned()],
        )),
    ];
    let summarize =
        |items: Vec<Result<(String, Vec<String>), mod_api::DataMapEntryDecodeError>>| {
            items
                .iter()
                .map(|item| item.clone().map_err(|error| error.entry))
                .collect::<Vec<_>>()
        };

    // Server-side decoded walk reports malformed coal while apple and stick arrive.
    let server_items: Vec<_> =
        mod_api::data_map_decoded_entries(&StoreHost(&server_maps), &TraitsMap)
            .expect("server map")
            .collect();
    assert_eq!(summarize(server_items), expected);

    // Sync across the wire (encode -> chunk -> reassemble -> decode -> client DataMaps).
    let snapshot = server_maps
        .sync_snapshot()
        .unwrap()
        .expect("synced snapshot");
    let encoded = snapshot.encode().expect("encodes");
    let mut decoded_snapshot = None;
    let mut transfer = horizon_client::data_maps_net::Assembly::default();
    for chunk in horizon_client::data_maps_net::chunks(&encoded).expect("chunks") {
        if let Some(done) = transfer.push(&chunk).expect("chunk accepted") {
            decoded_snapshot = Some(done);
        }
    }
    let client_maps =
        DataMaps::from_synced(SyncedDataMaps::decode(&decoded_snapshot.expect("synced")).unwrap());
    let client_items: Vec<_> =
        mod_api::data_map_decoded_entries(&StoreHost(&client_maps), &TraitsMap)
            .expect("client map")
            .collect();
    assert_eq!(summarize(client_items), expected);
}
