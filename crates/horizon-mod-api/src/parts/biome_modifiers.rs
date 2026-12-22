//! Concrete authoring extracted verbatim from the vocabulary layer.
use super::*;

/// Fixtures that tests of other crates use to install Parts.
#[cfg(any(test, feature = "testing"))]
pub mod tests {
    #[cfg(test)]
    use crate::*;

    /// Every field, as mods published for 26.3 write it: one more stops them compiling.
    #[cfg(test)]
    fn modifier() -> BiomeModifier {
        BiomeModifier {
            biomes: vec!["#minecraft:is_forest".to_string()],
            operation: BiomeModifierOperation::RemoveSpawns {
                entity_types: vec!["minecraft:zombie".to_string()],
            },
        }
    }

    /// A mod's registration reaches the table the game applies once at load.
    #[test]
    pub(crate) fn a_declared_modifier_is_installed_for_the_game_to_apply() {
        struct Quiet;
        #[mod_api::__subscriptions]
        impl Hooks for Quiet {
            fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
                r.declare_biome_modifier("no_zombies", modifier()).unwrap();
            }
        }
        crate::parts::tests::install_parts_fixture(&[ModEntry::new("ruby", Box::new(Quiet))])
            .unwrap();
        let declared = crate::__private::biome_modifier_declarations();
        assert_eq!(declared.len(), 1);
        assert_eq!(declared[0].id, "ruby:no_zombies");
        assert_eq!(declared[0].modifier, modifier());
        assert_eq!(
            declared[0].file(),
            "data/ruby/neoforge/biome_modifier/no_zombies.json"
        );
    }

    #[test]
    fn nonfinite_climate_is_refused_directly_and_at_registration() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for temperature in [true, false] {
                let modifier = BiomeModifier {
                    biomes: vec!["minecraft:plains".into()],
                    operation: BiomeModifierOperation::ModifyBiome {
                        temperature: temperature.then_some(value),
                        downfall: (!temperature).then_some(value),
                        has_precipitation: None,
                        temperature_modifier: None,
                        sky_color: None,
                        fog_color: None,
                        water_color: None,
                        water_fog_color: None,
                        foliage_color: None,
                        grass_color: None,
                        dry_foliage_color: None,
                        ambient_particles: None,
                        ambient_loop: None,
                        ambient_additions: None,
                        ambient_mood: None,
                        background_music: None,
                        music_volume: None,
                    },
                };
                assert_eq!(modifier.check(), Err(BiomeModifierError::InvalidValue));
                let mut registrar = super::PartRegistrar::new("ruby");
                assert_eq!(
                    registrar.declare_biome_modifier("climate", modifier),
                    Err(BiomeModifierError::InvalidValue)
                );
            }
        }
    }

    #[test]
    fn a_selecting_modifier_reads_as_a_selector_file() {
        let mut registrar = super::PartRegistrar::new("ruby");
        let selector = |exclude: &str| BiomeSelector {
            include: vec!["#minecraft:is_forest".into()],
            exclude: vec![exclude.into()],
            all: false,
        };
        registrar
            .declare_biome_modifier_selecting(
                "no_zombies",
                selector("minecraft:dark_forest"),
                modifier().operation,
            )
            .unwrap();
        let file: serde_json::Value =
            serde_json::from_str(&registrar.biome_modifiers[0].json()).unwrap();
        assert_eq!(
            file,
            serde_json::json!({
                "type": "neoforge:remove_spawns",
                "biomes": {
                    "type": "horizon:biome_selector",
                    "include": ["#minecraft:is_forest"],
                    "exclude": ["minecraft:dark_forest"],
                    "all": false,
                },
                "entity_types": "minecraft:zombie",
            })
        );
        assert_eq!(
            registrar.declare_biome_modifier_selecting(
                "unnamed",
                selector("dark_forest"),
                modifier().operation
            ),
            Err(BiomeModifierError::InvalidName)
        );
    }

    #[test]
    pub(crate) fn biome_modifier_declarations_validate_and_refuse_duplicates() {
        let mut registrar = super::PartRegistrar::new("ruby");
        registrar
            .declare_biome_modifier("no_zombies", modifier())
            .unwrap();
        // The same id twice is a duplicate, spelled bare or with the namespace.
        assert_eq!(
            registrar.declare_biome_modifier("ruby:no_zombies", modifier()),
            Err(BiomeModifierError::Duplicate)
        );
        // The id stays in the declaring mod's namespace.
        assert_eq!(
            registrar.declare_biome_modifier("foreign:no_zombies", modifier()),
            Err(BiomeModifierError::InvalidId)
        );
        // The modifier itself is checked.
        let bad = BiomeModifier {
            biomes: Vec::new(),
            ..modifier()
        };
        assert_eq!(
            registrar.declare_biome_modifier("nothing", bad),
            Err(BiomeModifierError::EmptyList)
        );
        // The refusals name the mod; the good declaration stands.
        assert_eq!(registrar.biome_modifiers.len(), 1);
        assert_eq!(registrar.refused.len(), 3);
        assert!(
            registrar
                .refused
                .iter()
                .all(|refusal| refusal.contains("mod ruby"))
        );
    }
}

impl BiomeModifiersRegistrar for PartRegistrar {
    fn declare_biome_modifier(
        &mut self,
        path: &str,
        modifier: crate::BiomeModifier,
    ) -> Result<(), crate::BiomeModifierError> {
        let checked = modifier.check();
        self.declare_modifier(path, modifier, None, checked)
    }

    fn declare_biome_modifier_selecting(
        &mut self,
        path: &str,
        selector: crate::BiomeSelector,
        operation: crate::BiomeModifierOperation,
    ) -> Result<(), crate::BiomeModifierError> {
        let checked = selector.check().and_then(|()| operation.check());
        let modifier = crate::BiomeModifier {
            biomes: Vec::new(),
            operation,
        };
        self.declare_modifier(path, modifier, Some(selector), checked)
    }
}

impl PartRegistrar {
    fn declare_modifier(
        &mut self,
        path: &str,
        modifier: crate::BiomeModifier,
        selector: Option<crate::BiomeSelector>,
        checked: Result<(), crate::BiomeModifierError>,
    ) -> Result<(), crate::BiomeModifierError> {
        let result = (|| {
            let (namespace, name) = path.split_once(':').unwrap_or((self.mod_id, path));
            // The id becomes a file path under the mod's data folder.
            let path_ok = name
                .chars()
                .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/'))
                && !name.contains("..")
                && !name.contains("//")
                && !name.starts_with('/')
                && !name.ends_with('/');
            if namespace.is_empty() || name.is_empty() || namespace != self.mod_id || !path_ok {
                return Err(crate::BiomeModifierError::InvalidId);
            }
            let id = format!("{namespace}:{name}");
            if self.biome_modifiers.iter().any(|d| d.id == id) {
                return Err(crate::BiomeModifierError::Duplicate);
            }
            checked?;
            self.biome_modifiers.push(BiomeModifierDeclaration {
                id,
                modifier,
                selector,
            });
            Ok(())
        })();
        if let Err(error) = &result {
            self.refused.push(format!(
                "mod {} biome modifier {path:?}: {error:?}",
                self.mod_id
            ));
        }
        result
    }
}
