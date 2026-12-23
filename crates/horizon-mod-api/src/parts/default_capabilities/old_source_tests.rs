//! Source as mods published for 26.3 wrote it. A change that stops it compiling stops those
//! mods: give what is new a name of its own.
use crate::parts::capabilities::tests::{Marked, ordered_world};
use crate::parts::tests::here;
use crate::parts::*;
use crate::{
    BlockProperties, DimensionSettings, ENERGY, ITEMS, ModContainer, ModEnergyBuffer, ModEntry,
    RegistrationContext, Screen,
};

/// Every field, with no `..Default::default()`.
struct Literals;
#[mod_api::__subscriptions]
impl Hooks for Literals {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let press = r.block_key("old:press");
        r.block_container(
            &press,
            ModContainer {
                slots: 2,
                faces: std::array::from_fn(|_| vec![0, 1]),
                inputs: vec![0],
                outputs: vec![1],
                menu: Some("old:press".to_owned()),
            },
        );
        r.block_energy(
            &press,
            ModEnergyBuffer {
                capacity: 1000,
                max_insert: 100,
                max_extract: 0,
                insert_faces: [true; 6],
                extract_faces: [false; 6],
            },
        );
        r.block_part(press, Parts26);
        let cup = r.item_key("old:cup");
        r.item_part(cup, Parts26);
        assert!(r.is_block_capability_registered(&ITEMS, &press));
        assert!(r.is_block_capability_registered(&ENERGY, &press));
    }
}

#[test]
fn full_struct_literals_compile_and_register() {
    let mods: crate::Mods = vec![ModEntry::new("old", Box::new(Literals))].into();
    crate::__private::part_tests::install_parts_fixture(&mods).unwrap();
    let screen = Screen {
        width: 176.0,
        height: 166.0,
        slots: vec![Some([8.0, 18.0]), None],
        inventory_y: 84.0,
        inventory_x: 8.0,
        own_labels: false,
        own_background: false,
        recipe_book: None,
        recipe_book_toggle: None,
    };
    assert_eq!(screen.slots[0], Some([8.0, 18.0]));
}

/// Capability providers that return their handler.
struct Providers;
#[mod_api::__subscriptions]
impl Hooks for Providers {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r.block_entity_type_key("test:ordered");
        r.block_entity_capability(&ITEMS, &kind, |host, at| {
            host.block_entity(at.level, at.pos)?;
            (at.pos[0] == 7).then(|| Box::new(Marked(41)) as _)
        });
        let bin = r.block_key("test:void_bin");
        r.block_capability(&ITEMS, &bin, |_host, at, _state, entity| {
            (entity.is_none() && at.side.is_some()).then(|| Box::new(Marked(5)) as _)
        });
    }
}

#[test]
fn providers_that_return_their_handler_answer_a_lookup() {
    let mods: crate::Mods = vec![ModEntry::new("old", Box::new(Providers))].into();
    crate::__private::install(mods.clone());
    install_parts(&mods, &crate::parts::tests::rule_schema(), |_| false).unwrap();
    mod_vocab::__private::resolve_block_keys(["minecraft:air", "test:void_bin"], |_| {
        horizon_mod_runtime::block_definitions::BlockDefinition::new(&[&Default::default()], 0)
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap();
    mark_game_thread();
    let mut world = ordered_world();
    world.level.set_block([3, 64, 0], "test:void_bin");
    let host: &mut dyn ServerHost = &mut world;
    let mut size = |x, side| {
        let found = here().capability(host, &ITEMS, [x, 64, 0], side)?;
        Some(found.size(host))
    };
    assert_eq!(size(7, None), Some(41));
    assert_eq!(size(9, None), Some(27), "the game answers first");
    assert_eq!(size(3, Some(Direction::Up)), Some(5));
    assert_eq!(size(3, None), None);
}

/// Attached to a block and an item: part methods with the hosts they had, and the flat fields of a placement.
struct Parts26;
#[mod_api::horizon_part]
impl BlockPart for Parts26 {
    fn neighbor_changed(
        &self,
        level: &mut dyn crate::LevelTicksHost,
        event: &mut crate::NeighborChangedEvent,
    ) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if level.has_neighbor_signal(pos) {
            level.schedule_block_tick(pos, event.state.block(), 2);
        }
    }
    fn state_for_placement(
        &self,
        _: &dyn crate::LevelHost,
        event: &mut crate::StateForPlacementEvent,
    ) -> Option<Option<crate::BlockState>> {
        let (yaw, pitch) = (event.context.yaw, event.context.pitch);
        (event.context.sneaking && yaw + pitch > 0.0).then_some(None)
    }
}
#[mod_api::horizon_part]
impl crate::ItemPart for Parts26 {
    fn use_animation(&self, _: &dyn crate::ClientHost, event: &mut crate::UseAnimationEvent<'_>) {
        *event.animation = crate::UseAnimation::Drink;
    }
}

/// The game sets a placement's source; the flat fields repeat it, a dispenser's as
/// `DirectionalPlaceContext.getRotation` gives them.
#[test]
fn a_placements_flat_fields_follow_its_source() {
    use crate::{BlockPos, PlacementContext, PlacementSource};
    let pos = BlockPos::new(0, 0, 0);
    let mut context = PlacementContext::new(pos, Direction::Up, None);
    context.set_source(PlacementSource::Player {
        yaw: 90.0,
        pitch: -30.0,
        sneaking: true,
    });
    let flat = |c: &PlacementContext| (c.yaw, c.pitch, c.sneaking);
    assert_eq!(flat(&context), (90.0, -30.0, true));
    for (direction, yaw) in [
        (Direction::South, 0.0),
        (Direction::West, 90.0),
        (Direction::North, 180.0),
        (Direction::East, 270.0),
        (Direction::Up, -90.0),
        (Direction::Down, -90.0),
    ] {
        let placed = PlacementContext::directional(pos, direction, Direction::Up, None);
        assert_eq!(flat(&placed), (yaw, 0.0, false));
    }
}

/// Written for the last game and this one: both forms of a hook, which do the same.
struct Both;
thread_local! {
    static ASKED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn asked(form: &'static str) {
    ASKED.with_borrow_mut(|asked| asked.push(form));
}
#[mod_api::horizon_part]
impl crate::ItemPart for Both {
    fn use_animation(&self, _: &dyn crate::ClientHost, _: &mut crate::UseAnimationEvent<'_>) {
        asked("old");
    }
    fn use_animation_v2(&self, _: &dyn crate::Host, _: &mut crate::UseAnimationV2Event<'_>) {
        asked("new");
    }
}
#[mod_api::horizon_part]
impl BlockPart for Both {
    fn neighbor_changed(
        &self,
        _: &mut dyn crate::LevelTicksHost,
        _: &mut crate::NeighborChangedEvent,
    ) {
        asked("old");
    }
    fn neighbor_changed_v2(
        &self,
        _: &mut dyn crate::LevelWriteHost,
        _: &mut crate::NeighborChangedV2Event,
    ) {
        asked("new");
    }
}
struct BothForms;
#[mod_api::__subscriptions]
impl Hooks for BothForms {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let cup = r.item_key("old:cup");
        r.item_part(cup, Both);
        let press = r.block_key("old:press");
        r.block_part(press, Both);
    }
}

struct OldForm;
#[mod_api::__subscriptions]
impl Hooks for OldForm {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let mug = r.item_key("old:mug");
        r.item_part(mug, Parts26);
    }
}

/// The game asks a part that has both forms of a hook at the newer one only: at both, what it
/// does would happen twice. A part with the older form alone still hears it.
/// So the client-side `use_animation` keeps a server mod out only where the game asks it.
#[test]
fn a_part_with_both_forms_of_a_hook_is_asked_once() {
    use crate::{HookId, UseAnimation};
    let mods: crate::Mods = vec![
        ModEntry::new("both", Box::new(BothForms)),
        ModEntry::new("old", Box::new(OldForm)),
    ]
    .into();
    crate::__private::install(mods.clone());
    crate::__private::part_tests::install_parts_fixture(&mods).unwrap();
    let requires = mod_vocab::__private::client_requirement;
    assert_eq!(requires("both"), None);
    assert!(
        requires("old")
            .unwrap()
            .ends_with("the client hook use_animation")
    );
    mod_vocab::__private::resolve_items(["old:cup", "old:mug"]).unwrap();
    mark_game_thread();
    let ask = |item: &str| {
        let item = mod_vocab::__private::item_key(item).unwrap();
        let stack = crate::ItemStack::new(item, 1).unwrap();
        let mut animation = UseAnimation::None;
        crate::dispatch_use_animation(&crate::parts::tests::NoHost, &stack, &mut animation);
        crate::dispatch_use_animation_v2(&crate::parts::tests::NoHost, &stack, &mut animation);
        (animation, ASKED.take())
    };
    assert_eq!(ask("old:cup"), (UseAnimation::None, vec!["new"]));
    assert_eq!(ask("old:mug"), (UseAnimation::Drink, vec![]));
    let told = |hook| crate::parts::parts(hook, "test").for_hook(hook).is_some();
    assert!(!told(HookId::NeighborChanged));
    assert!(told(HookId::NeighborChangedV2));
}

/// The fields the SDK of c666da0ce8 had, all of them. One it lacked goes elsewhere:
/// `Block::redstone_conductor`, `Registrar::dimension_fixed_time`.
#[test]
fn full_declaration_literals_compile() {
    let properties = BlockProperties {
        hardness: None,
        explosion_resistance: None,
        light: None,
        dynamic_light: None,
        requires_tool: None,
        friction: None,
        map_color: None,
        sounds: None,
        random_ticks: None,
        render_shape: None,
        push_reaction: None,
        occludes: None,
        destroy_overlay: None,
        instrument: None,
        ignited_by_lava: None,
        replaceable: None,
        skip_same_block_faces: None,
    };
    assert_eq!(properties, BlockProperties::default());
    let settings = DimensionSettings {
        min_y: -64,
        height: 384,
        logical_height: 384,
        has_skylight: true,
        has_ceiling: false,
        generator: "minecraft:noise".into(),
        flat: Default::default(),
        noise_settings: "minecraft:overworld".into(),
        biome: "minecraft:plains".into(),
        biome_source: crate::BiomeSourceKind::Fixed,
        mod_biome_source: None,
        biomes: Vec::new(),
        biome_points: Vec::new(),
        biome_scale: 2,
        biome_preset: "minecraft:overworld".into(),
        has_fixed_time: false,
        has_ender_dragon_fight: false,
        coordinate_scale: 1.0,
        ambient_light: 0.0,
        infiniburn: "#minecraft:infiniburn_overworld".into(),
        monster_spawn_light_level: (0, 7),
        monster_spawn_block_light_limit: 0,
        skybox: "overworld".into(),
        hide_sun: false,
        hide_moon: false,
        hide_sunrise: false,
        cardinal_light: "default".into(),
        water_evaporates: false,
        fast_lava: false,
        respawn_anchor_works: false,
        nether_portal_spawns_piglin: true,
        piglins_zombify: true,
        snow_golem_melts: false,
        can_start_raid: true,
        sky_light_level: 15.0,
        sea_level: None,
        bed_can_sleep: "when_dark".into(),
        bed_can_set_spawn: "always".into(),
        bed_destroy_on_use: false,
        bed_destroy_on_leave: false,
        straw_bed_can_sleep: "when_dark".into(),
        straw_bed_can_set_spawn: "never".into(),
        straw_bed_destroy_on_use: false,
        straw_bed_destroy_on_leave: true,
        sky_color: None,
        fog_color: None,
        cloud_height: None,
        day_cycle: "overworld".into(),
    };
    assert_eq!(settings, DimensionSettings::default());
}
