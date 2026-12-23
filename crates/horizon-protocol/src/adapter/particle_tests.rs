//! Every particle type by name between 26.3 and the pinned version, and the ones whose id or options
//! changed for every older release. Names, order and options are read off `ParticleTypes` of 26.3 and
//! 26.4.1 and the registries reports by hand, not from the generated tables.
use super::{ServerVersion, client_session::ClientSession, ids, session::Session, translate};
use crate::{
    State,
    buf::{Codec, Reader, Writer},
    entity_data::{Particle, ParticleData},
    ids::play::clientbound::LEVEL_PARTICLES,
    packets::play,
};
use Options::*;

/// The option layouts of `ParticleType.streamCodec`.
#[derive(Clone, Copy, PartialEq)]
enum Options {
    Plain,
    Block,
    Int,
    Float,
    IntFloat,
    TwoIntsFloat,
    Item,
    Vibration,
    Trail,
    Delay,
}
impl Options {
    /// A value on the wire. The stone state (1) and the stone item (1) are numbered alike in every version.
    fn bytes(self) -> Vec<u8> {
        let mut w = Writer::new();
        match self {
            Plain => {}
            Block => w.varint(1),
            Int => w.i32(0x1122_3344),
            Float => w.f32(0.25),
            IntFloat => {
                w.i32(0x0022_3344);
                w.f32(0.25);
            }
            TwoIntsFloat => {
                w.i32(0x0022_3344);
                w.i32(0x0055_6677);
                w.f32(0.25);
            }
            // ItemStackTemplate: the item, one of it, no components added or removed.
            Item => w.bytes(&[1, 1, 0, 0]),
            // A block source, its packed position, the ticks.
            Vibration => {
                w.varint(0);
                w.i64(0x0000_1234_5678_9012);
                w.varint(20);
            }
            Trail => {
                [1.5, 64.0, -2.5].into_iter().for_each(|v| w.f64(v));
                w.i32(0x0022_3344);
                w.varint(40);
            }
            Delay => w.varint(6),
        }
        w.data
    }
}

/// `ParticleTypes` of 26.3 in registration order: the position is the id.
#[rustfmt::skip]
const PARTICLES_26_3: [(&str, Options); 128] = [
    ("angry_villager", Plain),
    ("block", Block),
    ("block_marker", Block),
    ("bubble", Plain),
    ("sulfur_bubbles", Plain),
    ("noxious_gas", Plain),
    ("noxious_gas_cloud", Plain),
    ("geyser", Int),
    ("geyser_base", IntFloat),
    ("geyser_poof", IntFloat),
    ("geyser_plume", Int),
    ("cloud", Plain),
    ("copper_fire_flame", Plain),
    ("crit", Plain),
    ("damage_indicator", Plain),
    ("dragon_breath", Float),
    ("dripping_lava", Plain),
    ("falling_lava", Plain),
    ("landing_lava", Plain),
    ("dripping_water", Plain),
    ("falling_water", Plain),
    ("dust", IntFloat),
    ("dust_color_transition", TwoIntsFloat),
    ("effect", IntFloat),
    ("elder_guardian", Plain),
    ("enchanted_hit", Plain),
    ("enchant", Plain),
    ("end_rod", Plain),
    ("entity_effect", Int),
    ("explosion_emitter", Plain),
    ("explosion", Plain),
    ("gust", Plain),
    ("small_gust", Plain),
    ("gust_emitter_large", Plain),
    ("gust_emitter_small", Plain),
    ("sonic_boom", Plain),
    ("falling_dust", Block),
    ("firework", Plain),
    ("fishing", Plain),
    ("flame", Plain),
    ("infested", Plain),
    ("cherry_leaves", Plain),
    ("pale_oak_leaves", Plain),
    ("red_poplar_leaves", Plain),
    ("orange_poplar_leaves", Plain),
    ("yellow_poplar_leaves", Plain),
    ("tinted_leaves", Int),
    ("sculk_soul", Plain),
    ("sculk_charge", Float),
    ("sculk_charge_pop", Plain),
    ("soul_fire_flame", Plain),
    ("soul", Plain),
    ("flash", Int),
    ("happy_villager", Plain),
    ("composter", Plain),
    ("heart", Plain),
    ("instant_effect", IntFloat),
    ("item", Item),
    ("vibration", Vibration),
    ("trail", Trail),
    ("pause_mob_growth", Plain),
    ("reset_mob_growth", Plain),
    ("item_slime", Plain),
    ("item_cobweb", Plain),
    ("item_snowball", Plain),
    ("large_smoke", Plain),
    ("lava", Plain),
    ("mycelium", Plain),
    ("note", Plain),
    ("poof", Plain),
    ("portal", Plain),
    ("rain", Plain),
    ("smoke", Plain),
    ("white_smoke", Plain),
    ("sneeze", Plain),
    ("spit", Plain),
    ("squid_ink", Plain),
    ("sweep_attack", Plain),
    ("totem_of_undying", Plain),
    ("underwater", Plain),
    ("splash", Plain),
    ("witch", Plain),
    ("bubble_pop", Plain),
    ("current_down", Plain),
    ("bubble_column_up", Plain),
    ("nautilus", Plain),
    ("dolphin", Plain),
    ("campfire_cosy_smoke", Plain),
    ("campfire_signal_smoke", Plain),
    ("dripping_honey", Plain),
    ("falling_honey", Plain),
    ("landing_honey", Plain),
    ("falling_nectar", Plain),
    ("falling_spore_blossom", Plain),
    ("ash", Plain),
    ("crimson_spore", Plain),
    ("warped_spore", Plain),
    ("spore_blossom_air", Plain),
    ("dripping_obsidian_tear", Plain),
    ("falling_obsidian_tear", Plain),
    ("landing_obsidian_tear", Plain),
    ("reverse_portal", Plain),
    ("white_ash", Plain),
    ("small_flame", Plain),
    ("snowflake", Plain),
    ("dripping_dripstone_lava", Plain),
    ("falling_dripstone_lava", Plain),
    ("dripping_dripstone_water", Plain),
    ("falling_dripstone_water", Plain),
    ("glow_squid_ink", Plain),
    ("glow", Plain),
    ("wax_on", Plain),
    ("wax_off", Plain),
    ("electric_spark", Plain),
    ("scrape", Plain),
    ("shriek", Delay),
    ("egg_crack", Plain),
    ("dust_plume", Plain),
    ("trial_spawner_detection", Plain),
    ("trial_spawner_detection_ominous", Plain),
    ("vault_connection", Plain),
    ("dust_pillar", Block),
    ("ominous_spawning", Plain),
    ("raid_omen", Plain),
    ("trial_omen", Plain),
    ("block_crumble", Block),
    ("firefly", Plain),
    ("sulfur_cube_goo", Plain),
];

/// The pinned registry: 26.4 registered `freezing` before `gust`, dropped `item_snowball` and gave
/// `current_down` and `bubble_column_up` a float.
fn pinned() -> Vec<(&'static str, Options)> {
    let mut list = PARTICLES_26_3.to_vec();
    list.retain(|(name, _)| *name != "item_snowball");
    let gust = list.iter().position(|(name, _)| *name == "gust").unwrap();
    list.insert(gust, ("freezing", Plain));
    for (name, options) in &mut list {
        if matches!(*name, "current_down" | "bubble_column_up") {
            *options = Float;
        }
    }
    list
}

fn id(list: &[(&str, Options)], name: &str) -> i32 {
    list.iter().position(|(n, _)| *n == name).unwrap() as i32
}

/// `ClientboundLevelParticlesPacket` around a particle, laid out alike in 26.3 and the pinned version:
/// the particle comes first.
fn packet(id: i32, options: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    play::LevelParticles::write(
        &play::LevelParticles {
            particle: Particle { id, data: None },
            override_limiter: true,
            always_show: false,
            pos: [1.5, 64.0, -3.25],
            dist: [0.5, 0.25, 0.5],
            max_speed: [0.1; 3],
            count: 12,
            randomization: 0,
        },
        &mut w,
    );
    let mut particle = Writer::new();
    particle.varint(id);
    let after = w.data.split_off(particle.data.len());
    [w.data, options.to_vec(), after].concat()
}

#[test]
fn every_26_3_particle_reaches_the_client_by_name() {
    let pinned = pinned();
    let session = Session::new(ServerVersion::V26_3);
    for (old, (name, options)) in PARTICLES_26_3.iter().enumerate() {
        let sent = packet(old as i32, &options.bytes());
        let (packet_id, body) =
            translate::clientbound(&session, State::Play, LEVEL_PARTICLES, &sent)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .unwrap();
        let expected = match *name {
            // The crumbs of a snowball (item 1155 of 26.4.1), as an item particle.
            "item_snowball" => packet(id(&pinned, "item"), &[0x83, 0x09, 1, 0, 0]),
            // What 26.3's particle did: a radius of 0.6, and bubbles that never pop.
            "current_down" => packet(id(&pinned, name), &0.6f32.to_be_bytes()),
            "bubble_column_up" => packet(id(&pinned, name), &0.0f32.to_be_bytes()),
            _ => packet(id(&pinned, name), &options.bytes()),
        };
        assert_eq!(packet_id, LEVEL_PARTICLES);
        assert_eq!(body.unwrap_or(sent), expected, "{name}");
    }
}

#[test]
fn every_particle_reaches_a_26_3_client_by_name() {
    let session = ClientSession::in_play(ServerVersion::V26_3);
    for (new, (name, options)) in pinned().iter().enumerate() {
        let mut sent = vec![LEVEL_PARTICLES as u8];
        sent.extend(packet(new as i32, &options.bytes()));
        let got = session
            .clientbound(&sent)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap_or_else(|| panic!("{name} was dropped"));
        // 26.3 has no `freezing`: its stand-in is `snowflake`.
        let known = if *name == "freezing" {
            "snowflake"
        } else {
            name
        };
        let old = id(&PARTICLES_26_3, known);
        let expected = packet(old, &PARTICLES_26_3[old as usize].1.bytes());
        assert_eq!(got[0], 48, "level_particles in 26.3");
        assert_eq!(got[1..], expected, "{name}");
    }
}

/// The three particles 26.4 changed, in the ids of each older release.
#[test]
fn the_particles_26_4_changed_come_through_from_and_to_every_older_release() {
    use ServerVersion::*;
    // The release, then its ids of item_snowball, current_down and bubble_column_up.
    for (version, snowball, down, up) in [
        (V26_3, 64, 83, 84),
        (V26_2, 61, 80, 81),
        (V26_1, 54, 73, 74),
        (V1_21_11, 52, 71, 72),
        (V1_21_10, 52, 71, 72),
        (V1_21_8, 51, 70, 71),
        (V1_21_6, 51, 70, 71),
        (V1_21_5, 51, 70, 71),
        (V1_21_4, 50, 69, 70),
        (V1_21_3, 49, 68, 69),
        (V1_21_1, 48, 67, 68),
        (V1_20_6, 48, 67, 68),
        (V1_20_3, 45, 64, 65),
        (V1_20_2, 43, 61, 62),
    ] {
        for (old, id, data) in [
            (
                snowball,
                58,
                ParticleData::Item(crate::item::Stack::new(1155, 1)),
            ),
            (down, 83, ParticleData::Scalar(0.6)),
            (up, 84, ParticleData::Scalar(0.0)),
        ] {
            let _up = ids::renumbering(version.ids().unwrap(), ids::Way::Up);
            let mut w = Writer::new();
            w.varint(old);
            let particle = Particle::read(&mut Reader::new(&w.data)).unwrap();
            let data = Some(data);
            assert_eq!(particle, Particle { id, data }, "{version:?} {old}");
        }
        // Older clients can't join: a Horizon server takes 1.20.6 and up. 26.3's packet is tested above.
        if matches!(version, V26_3 | V1_20_3 | V1_20_2) {
            continue;
        }
        let session = ClientSession::in_play(version);
        for (old, id) in [(down, 83), (up, 84)] {
            let mut sent = vec![LEVEL_PARTICLES as u8];
            sent.extend(packet(id, &Float.bytes()));
            let got = session.clientbound(&sent).unwrap().unwrap();
            // Up to 26.2 the particle ends the packet, after the count (an int).
            assert!(got.ends_with(&[0, 0, 0, 12, old as u8]), "{version:?} {id}");
        }
    }
}
