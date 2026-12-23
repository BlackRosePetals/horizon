//! The text components of clientbound packets, and what an older client can't read in them
//! ([`stand_in::text_down`]). A stack's texts are readied where the stack is written ([`stand_in::mark`]).
use super::stand_in;
use crate::{
    Result, State,
    adapter::ids::Ids,
    buf::Reader,
    entity_data::Value,
    ids as packet_ids,
    packets::{
        configuration::{self, ServerLink, ServerLinkKind},
        play,
    },
};
use horizon_core::nbt::Tag;

/// The packet `id`, still in the pinned layout, with its texts readied for the client of `ids`; `None` when it
/// goes as it is.
pub(super) fn down(ids: &Ids, state: State, id: i32, payload: &[u8]) -> Result<Option<Vec<u8>>> {
    use packet_ids::{configuration::clientbound as cfg, play::clientbound as cb};
    let carries_text = match state {
        State::Configuration => matches!(
            id,
            cfg::DISCONNECT
                | cfg::REGISTRY_DATA
                | cfg::RESOURCE_PACK_PUSH
                | cfg::SERVER_LINKS
                | cfg::SHOW_DIALOG
        ),
        State::Play => matches!(
            id,
            cb::BLOCK_ENTITY_DATA
                | cb::BOSS_EVENT
                | cb::DISCONNECT
                | cb::DISGUISED_CHAT
                | cb::MAP_ITEM_DATA
                | cb::OPEN_SCREEN
                | cb::PLAYER_CHAT
                | cb::PLAYER_COMBAT_KILL
                | cb::PLAYER_INFO_UPDATE
                | cb::RESOURCE_PACK_PUSH
                | cb::SERVER_DATA
                | cb::SERVER_LINKS
                | cb::SET_ACTION_BAR_TEXT
                | cb::SET_ENTITY_DATA
                | cb::SET_OBJECTIVE
                | cb::SET_PLAYER_TEAM
                | cb::SET_SCORE
                | cb::SET_SUBTITLE_TEXT
                | cb::SET_TITLE_TEXT
                | cb::SHOW_DIALOG
                | cb::SYSTEM_CHAT
                | cb::TAB_LIST
                | cb::TEST_INSTANCE_BLOCK_STATUS
                | cb::UPDATE_ADVANCEMENTS
        ),
        _ => false,
    };
    // Most of these packets have neither key: they aren't decoded.
    let has = |key: &[u8]| payload.windows(key.len()).any(|part| part == key);
    if !carries_text || !(has(b"translate") || has(b"hover_event")) {
        return Ok(None);
    }
    let mut changed = false;
    let mut ready = |tag: &mut Tag| changed |= stand_in::text_down(ids, tag);
    let body = if state == State::Play {
        let mut p = play::Clientbound::decode(id, payload)?;
        play_texts(&mut p, &mut ready);
        changed.then(|| p.encode())
    } else {
        let mut p = configuration::Clientbound::decode(id, payload)?;
        configuration_texts(&mut p, &mut ready);
        changed.then(|| p.encode())
    };
    body.map(|body| {
        let mut r = Reader::new(&body);
        r.varint()?;
        Ok(r.rest().to_vec())
    })
    .transpose()
}

/// Calls `f` on each text of a play packet.
pub(super) fn play_texts(p: &mut play::Clientbound, f: &mut impl FnMut(&mut Tag)) {
    use play::Clientbound as P;
    match p {
        P::BlockEntityData(b) => f(&mut b.tag),
        P::BossEvent(b) => {
            if let play::BossAction::Add { name, .. } | play::BossAction::UpdateName { name } =
                &mut b.action
            {
                f(name);
            }
        }
        P::Disconnect(d) => f(&mut d.reason),
        P::DisguisedChat(c) => {
            f(&mut c.message);
            chat_type(&mut c.chat_type, f);
        }
        P::MapItemData(m) => m
            .decorations
            .iter_mut()
            .flatten()
            .filter_map(|d| d.name.as_mut())
            .for_each(f),
        P::OpenScreen(o) => f(&mut o.title),
        P::PlayerChat(c) => {
            c.unsigned_content.iter_mut().for_each(&mut *f);
            chat_type(&mut c.chat_type, f);
        }
        P::PlayerCombatKill(k) => f(&mut k.message),
        P::PlayerInfoUpdate(u) => u
            .entries
            .iter_mut()
            .filter_map(|e| e.display_name.as_mut()?.as_mut())
            .for_each(f),
        P::ResourcePackPush(push) => push.prompt.iter_mut().for_each(f),
        P::ServerData(d) => f(&mut d.motd),
        P::ServerLinks(s) => server_links(&mut s.links, f),
        P::SetActionBarText(t) | P::SetSubtitleText(t) | P::SetTitleText(t) => f(&mut t.text),
        P::SetEntityData(d) => {
            for (_, _, value) in &mut d.values {
                if let Value::Text(tag) | Value::OptText(Some(tag)) = value {
                    f(tag);
                }
            }
        }
        P::SetObjective(o) => {
            if let Some((name, _, format)) = &mut o.display {
                f(name);
                number_format(format, f);
            }
        }
        P::SetPlayerTeam(t) => {
            if let Some(p) = &mut t.parameters {
                f(&mut p.display_name);
                f(&mut p.prefix);
                f(&mut p.suffix);
            }
        }
        P::SetScore(s) => {
            s.display.iter_mut().for_each(&mut *f);
            number_format(&mut s.number_format, f);
        }
        P::ShowDialog(d) => {
            if let play::DialogHolder::Direct(dialog) = &mut d.dialog {
                f(dialog);
            }
        }
        P::SystemChat(c) => f(&mut c.content),
        P::TabList(t) => {
            f(&mut t.header);
            f(&mut t.footer);
        }
        P::TestInstanceBlockStatus(t) => f(&mut t.status),
        P::UpdateAdvancements(a) => {
            for display in a.added.iter_mut().filter_map(|a| a.display.as_mut()) {
                f(&mut display.title);
                f(&mut display.description);
            }
        }
        _ => {}
    }
}

/// Calls `f` on each text of a configuration packet, and on each registry entry, which may hold some (a dialog).
pub(super) fn configuration_texts(
    p: &mut configuration::Clientbound,
    f: &mut impl FnMut(&mut Tag),
) {
    use configuration::Clientbound as C;
    match p {
        C::Disconnect(d) => f(&mut d.reason),
        C::RegistryData(r) => r
            .entries
            .iter_mut()
            .filter_map(|e| e.data.as_mut())
            .for_each(f),
        C::ResourcePackPush(push) => push.prompt.iter_mut().for_each(f),
        C::ServerLinks(s) => server_links(&mut s.links, f),
        C::ShowDialog(d) => f(&mut d.dialog),
        _ => {}
    }
}

/// The names in a chat line, and the styles of a chat type sent with it.
fn chat_type(bound: &mut play::ChatTypeBound, f: &mut impl FnMut(&mut Tag)) {
    f(&mut bound.name);
    bound.target.iter_mut().for_each(&mut *f);
    if let play::ChatTypeHolder::Direct(inline) = &mut bound.chat_type {
        f(&mut inline.chat.style);
        f(&mut inline.narration.style);
    }
}

fn number_format(format: &mut Option<play::NumberFormat>, f: &mut impl FnMut(&mut Tag)) {
    if let Some(play::NumberFormat::Styled(tag) | play::NumberFormat::Fixed(tag)) = format {
        f(tag);
    }
}

fn server_links(links: &mut [ServerLink], f: &mut impl FnMut(&mut Tag)) {
    for link in links {
        if let ServerLinkKind::Custom(label) = &mut link.kind {
            f(label);
        }
    }
}

#[cfg(test)]
#[path = "texts/tests.rs"]
mod tests;
