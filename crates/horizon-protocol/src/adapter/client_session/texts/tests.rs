use super::super::{ClientSession, to_u8};
use super::*;
use crate::{
    adapter::ServerVersion,
    entity_data::serializer,
    item::{Component, Stack, WrittenBook, component},
};
use std::sync::atomic::Ordering;

fn string(value: &str) -> Tag {
    Tag::String(value.into())
}

/// A frostbite's display name, as a selector or a command names it.
fn frostbite() -> Tag {
    Tag::compound([
        ("translate", string("entity.minecraft.frostbite")),
        (
            "hover_event",
            Tag::compound([
                ("action", string("show_entity")),
                ("id", string("minecraft:frostbite")),
                ("uuid", Tag::IntArray(vec![1, 2, 3, 4])),
            ]),
        ),
    ])
}

fn count(body: &[u8], text: &str) -> usize {
    body.windows(text.len())
        .filter(|part| *part == text.as_bytes())
        .count()
}

fn sent(version: ServerVersion, state: State, body: &[u8]) -> Vec<u8> {
    let session = ClientSession::new(version);
    session.writing.store(to_u8(state), Ordering::Release);
    session.clientbound(body).unwrap().unwrap()
}

fn play_packets() -> Vec<(&'static str, usize, play::Clientbound)> {
    use play::Clientbound as P;
    let name = frostbite;
    let text = || play::Text { text: name() };
    let bound = || play::ChatTypeBound {
        chat_type: play::ChatTypeHolder::Registry(1),
        name: name(),
        target: Some(name()),
    };
    let format = || Some(play::NumberFormat::Fixed(name()));
    vec![
        (
            "sign",
            1,
            P::BlockEntityData(play::BlockEntityData {
                pos: [1, 2, 3],
                kind: 7,
                tag: Tag::compound([(
                    "front_text",
                    Tag::compound([("messages", Tag::List(vec![name()]))]),
                )]),
            }),
        ),
        (
            "boss bar",
            1,
            P::BossEvent(play::BossEvent {
                id: 1,
                action: play::BossAction::Add {
                    name: name(),
                    progress: 1.0,
                    color: 0,
                    overlay: 0,
                    darken: false,
                    music: false,
                    fog: false,
                },
            }),
        ),
        (
            "boss bar name",
            1,
            P::BossEvent(play::BossEvent {
                id: 1,
                action: play::BossAction::UpdateName { name: name() },
            }),
        ),
        (
            "disconnect",
            1,
            P::Disconnect(configuration::Disconnect { reason: name() }),
        ),
        (
            "disguised chat",
            3,
            P::DisguisedChat(play::DisguisedChat {
                message: name(),
                chat_type: bound(),
            }),
        ),
        (
            "map decoration",
            1,
            P::MapItemData(play::MapItemData {
                map_id: 0,
                scale: 0,
                locked: false,
                decorations: Some(vec![play::MapDecoration {
                    kind: 0,
                    x: 0,
                    y: 0,
                    rot: 0,
                    name: Some(name()),
                }]),
                patch: None,
            }),
        ),
        (
            "screen title",
            1,
            P::OpenScreen(play::OpenScreen {
                container: 1,
                menu: 0,
                title: name(),
            }),
        ),
        (
            "player chat",
            3,
            P::PlayerChat(play::PlayerChat {
                global_index: 0,
                sender: 1,
                index: 0,
                signature: None,
                content: "hi".into(),
                timestamp: 0,
                salt: 0,
                last_seen: Vec::new(),
                unsigned_content: Some(name()),
                filter: (0, Vec::new()),
                chat_type: bound(),
            }),
        ),
        (
            "death",
            1,
            P::PlayerCombatKill(play::PlayerCombatKill {
                id: 1,
                message: name(),
            }),
        ),
        (
            "player list name",
            1,
            P::PlayerInfoUpdate(play::PlayerInfoUpdate {
                actions: 1 << 5,
                entries: vec![play::PlayerInfo {
                    uuid: 1,
                    display_name: Some(Some(name())),
                    ..Default::default()
                }],
            }),
        ),
        (
            "resource pack",
            1,
            P::ResourcePackPush(configuration::ResourcePackPush {
                id: 1,
                url: "https://example.com".into(),
                hash: String::new(),
                required: false,
                prompt: Some(name()),
            }),
        ),
        (
            "server data",
            1,
            P::ServerData(play::ServerData {
                motd: name(),
                icon: None,
            }),
        ),
        ("server links", 1, P::ServerLinks(links())),
        ("action bar", 1, P::SetActionBarText(text())),
        ("subtitle", 1, P::SetSubtitleText(text())),
        ("title", 1, P::SetTitleText(text())),
        (
            "entity data",
            2,
            P::SetEntityData(play::SetEntityData {
                id: 1,
                values: vec![
                    (
                        2,
                        serializer::OPTIONAL_COMPONENT,
                        Value::OptText(Some(name())),
                    ),
                    (23, serializer::COMPONENT, Value::Text(name())),
                ],
            }),
        ),
        (
            "objective",
            2,
            P::SetObjective(play::SetObjective {
                name: "o".into(),
                method: 0,
                display: Some((name(), 0, format())),
            }),
        ),
        (
            "team",
            3,
            P::SetPlayerTeam(play::SetPlayerTeam {
                name: "t".into(),
                method: 2,
                parameters: Some(play::TeamParameters {
                    display_name: name(),
                    prefix: name(),
                    suffix: name(),
                    name_tag_visibility: 0,
                    collision_rule: 0,
                    color: None,
                    options: 0,
                }),
                players: Vec::new(),
            }),
        ),
        (
            "score",
            2,
            P::SetScore(play::SetScore {
                owner: "a".into(),
                objective: "o".into(),
                score: 1,
                display: Some(name()),
                number_format: format(),
            }),
        ),
        (
            "dialog",
            1,
            P::ShowDialog(play::ShowDialog {
                dialog: play::DialogHolder::Direct(dialog()),
            }),
        ),
        (
            "system chat",
            1,
            P::SystemChat(play::SystemChat {
                content: name(),
                overlay: false,
            }),
        ),
        (
            "tab list",
            2,
            P::TabList(play::TabList {
                header: name(),
                footer: name(),
            }),
        ),
        (
            "test instance",
            1,
            P::TestInstanceBlockStatus(play::TestInstanceBlockStatus {
                status: name(),
                size: None,
            }),
        ),
        (
            "advancement",
            2,
            P::UpdateAdvancements(play::UpdateAdvancements {
                reset: false,
                added: vec![play::Advancement {
                    id: "minecraft:a".into(),
                    parent: None,
                    display: Some(play::AdvancementDisplay {
                        title: name(),
                        description: name(),
                        icon: Stack::new(1, 1),
                        frame: 0,
                        show_toast: false,
                        hidden: false,
                        background: None,
                    }),
                    requirements: Vec::new(),
                    telemetry: false,
                    x: 0.0,
                    y: 0.0,
                }],
                removed: Vec::new(),
                progress: Vec::new(),
                show: false,
            }),
        ),
        (
            "item",
            4,
            P::ContainerSetSlot(play::ContainerSetSlot {
                container: 0,
                state: 0,
                slot: 1,
                item: Some({
                    let mut stack = Stack::new(1, 1);
                    stack.added = vec![
                        (component::CUSTOM_NAME, Component::Text(name())),
                        (component::LORE, Component::Lore(vec![name()])),
                        (
                            component::WRITTEN_BOOK_CONTENT,
                            Component::WrittenBook(WrittenBook {
                                pages: vec![name()],
                                pages_filtered: vec![Some(name())],
                                ..Default::default()
                            }),
                        ),
                    ];
                    stack
                }),
            }),
        ),
    ]
}

fn dialog() -> Tag {
    Tag::compound([("type", string("minecraft:notice")), ("title", frostbite())])
}

fn links() -> configuration::ServerLinks {
    configuration::ServerLinks {
        links: vec![ServerLink {
            kind: ServerLinkKind::Custom(frostbite()),
            link: "https://example.com".into(),
        }],
    }
}

/// 26.3 fails the whole packet on a hover naming an entity it lacks, and disconnects. Every packet with a text
/// goes out without it and with the English name instead; a 26.4 client gets it untouched.
#[test]
fn no_text_names_an_entity_an_older_client_lacks() {
    use configuration::Clientbound as C;
    let configuration = [
        (
            "disconnect",
            C::Disconnect(configuration::Disconnect {
                reason: frostbite(),
            }),
        ),
        (
            "registry",
            C::RegistryData(configuration::RegistryData {
                registry: "minecraft:dialog".into(),
                entries: vec![configuration::RegistryEntry {
                    id: "minecraft:a".into(),
                    data: Some(dialog()),
                }],
            }),
        ),
        (
            "resource pack",
            C::ResourcePackPush(configuration::ResourcePackPush {
                id: 1,
                url: "https://example.com".into(),
                hash: String::new(),
                required: false,
                prompt: Some(frostbite()),
            }),
        ),
        ("server links", C::ServerLinks(links())),
        (
            "dialog",
            C::ShowDialog(configuration::ShowDialog { dialog: dialog() }),
        ),
    ]
    .map(|(name, p)| (name, 1, State::Configuration, p.encode()));
    let packets = play_packets()
        .into_iter()
        .map(|(name, texts, p)| (name, texts, State::Play, p.encode()))
        .chain(configuration);
    for (packet, texts, state, body) in packets {
        assert_eq!(count(&body, "minecraft:frostbite"), texts, "{packet}");
        for version in [
            ServerVersion::V26_3,
            ServerVersion::V26_2,
            ServerVersion::V1_21_11,
        ] {
            let sent = sent(version, state, &body);
            let what = format!("{packet} in {state:?} for {version:?}");
            assert_eq!(count(&sent, "minecraft:frostbite"), 0, "{what}");
            assert_eq!(count(&sent, "Frostbite"), texts, "{what}");
        }
        assert_eq!(sent(ServerVersion::V26_4, state, &body)[1..], body[1..]);
    }
}

/// A shulker box the client has, holding snow bricks it lacks.
#[test]
fn a_hovered_item_holding_one_the_client_lacks_is_left_out() {
    let boxed = |inside: &str| {
        let slot = Tag::compound([
            ("slot", Tag::Int(0)),
            ("item", Tag::compound([("id", string(inside))])),
        ]);
        let hover = Tag::compound([
            ("action", string("show_item")),
            ("id", string("minecraft:shulker_box")),
            (
                "components",
                Tag::compound([("minecraft:container", Tag::List(vec![slot]))]),
            ),
        ]);
        play::Clientbound::SystemChat(play::SystemChat {
            content: Tag::compound([("text", string("box")), ("hover_event", hover)]),
            overlay: false,
        })
        .encode()
    };
    let hover = |inside| {
        count(
            &sent(ServerVersion::V26_3, State::Play, &boxed(inside)),
            "hover_event",
        )
    };
    assert_eq!(hover("minecraft:snow_bricks"), 0);
    assert_eq!(hover("minecraft:stone"), 1);
}
