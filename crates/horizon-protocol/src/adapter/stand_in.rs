//! What an older client is told a stand-in item is, and the way back. A stack of an item the client's release
//! lacks reaches it as a similar item ([`super::ids::Substitutes`]) under the real item's name, marked in its
//! custom data; a creative client that hands the stack back ([`restore`]) gives the server the real item again.
//! A translated text naming such an item or mob carries its English name as the fallback.

use std::{borrow::Cow, cell::Cell};

use horizon_core::nbt::{Compound, JavaString, Tag};

use super::{
    ids::{self, Ids, Way, down_or_substitute},
    pinned_ids::{
        data_component_type::{CUSTOM_DATA, ITEM_NAME},
        entity_type,
    },
    v1_20_6_ids::LACKED_NAMES,
};
use crate::item::{Component, Stack};

/// The custom data key naming the item a stand-in stack stands for.
const MARKER: &str = "horizon:stand_in";
/// Set beside [`MARKER`] when [`mark`] wrote the stack's name, for [`restore`] to undo: [`ADDED`] a name, or
/// put the fallback on the stack's own translation of the item's name.
const NAMED: &str = "horizon:stand_in_named";
const ADDED: i8 = 1;
const COMPLETED: i8 = 2;

fn java(text: &str) -> JavaString {
    JavaString::from(text)
}

/// The name an older client reads: its own translation where it has one, else the English one.
fn name(key: &str, english: &str) -> Tag {
    let mut tag = Compound::default();
    tag.insert(java("translate"), Tag::String(java(key)));
    tag.insert(java("fallback"), Tag::String(java(english)));
    Tag::Compound(tag)
}

/// The compound of `text` when it translates `key`.
fn translating<'a>(text: &'a mut Tag, key: &str) -> Option<&'a mut Compound> {
    match text {
        Tag::Compound(text) if text.get(&java("translate")) == Some(&Tag::String(java(key))) => {
            Some(text)
        }
        _ => None,
    }
}

/// `stack` as it is written for the client: its texts readable there, and renamed and marked if its item goes out
/// as a stand-in.
pub(crate) fn mark(stack: &Stack) -> Cow<'_, Stack> {
    let Some((ids, Way::Down)) = ids::active() else {
        return Cow::Borrowed(stack);
    };
    let stack = readable(ids, stack);
    if ids.item.down(stack.item).is_some()
        || down_or_substitute(ids.item, ids.substitutes.item, stack.item).is_none()
    {
        return stack;
    }
    let Some(&(_, key, english)) = LACKED_NAMES.iter().find(|n| n.0 == stack.item) else {
        return stack;
    };
    let mut marked = stack.into_owned();
    let mut data = match marked.component(CUSTOM_DATA) {
        Some(Component::Nbt(Tag::Compound(data))) => data.clone(),
        _ => Compound::default(),
    };
    data.insert(java(MARKER), Tag::String(java(key)));
    // A name of the stack's own keeps its style; one that translates the item's name without a fallback gets
    // one, and any other goes as it is.
    let how = match marked.added.iter_mut().find(|(kind, _)| *kind == ITEM_NAME) {
        Some((_, Component::Text(own))) => translating(own, key)
            .filter(|own| !own.contains_key(&java("fallback")))
            .map(|own| {
                own.insert(java("fallback"), Tag::String(java(english)));
                COMPLETED
            }),
        Some(_) => None,
        None => {
            marked
                .added
                .push((ITEM_NAME, Component::Text(name(key, english))));
            Some(ADDED)
        }
    };
    if let Some(how) = how {
        data.insert(java(NAMED), Tag::Byte(how));
    }
    marked.added.retain(|(kind, _)| *kind != CUSTOM_DATA);
    marked
        .added
        .push((CUSTOM_DATA, Component::Nbt(Tag::Compound(data))));
    marked
        .removed
        .retain(|kind| *kind != CUSTOM_DATA && *kind != ITEM_NAME);
    marked.wire = Default::default();
    Cow::Owned(marked)
}

thread_local! {
    static RESTORING: Cell<bool> = const { Cell::new(false) };
}

/// While this lives, every stack read on this thread, those inside a container or bundle included, is
/// [`restore`]d: for what a client sends.
pub(crate) struct Restoring(());

impl Restoring {
    pub(crate) fn start() -> Self {
        RESTORING.set(true);
        Self(())
    }
}

impl Drop for Restoring {
    fn drop(&mut self) {
        RESTORING.set(false);
    }
}

/// Gives a stack read from a client, while [`Restoring`], the item it stands for, without the mark and the
/// name [`mark`] added.
pub(crate) fn restore(stack: &mut Stack) {
    if !RESTORING.get() {
        return;
    }
    let Some(Component::Nbt(Tag::Compound(data))) = stack.component(CUSTOM_DATA) else {
        return;
    };
    let mut data = data.clone();
    let Some(Tag::String(key)) = data.remove(&java(MARKER)) else {
        return;
    };
    let named = data.remove(&java(NAMED));
    let key = key.to_string_lossy();
    let Some(&(item, key, _)) = LACKED_NAMES.iter().find(|n| n.0 >= 0 && n.1 == key) else {
        return;
    };
    // Only on the stack that stands in for the named item: the same data on another one is its own.
    let Some((ids, _)) = ids::active() else {
        return;
    };
    let stands_in = down_or_substitute(ids.item, ids.substitutes.item, item);
    if ids.item.down(item).is_some() || stands_in != ids.item.down(stack.item) {
        return;
    }
    stack.item = item;
    stack.added.retain(|(kind, _)| {
        *kind != CUSTOM_DATA && !(named == Some(Tag::Byte(ADDED)) && *kind == ITEM_NAME)
    });
    if named == Some(Tag::Byte(COMPLETED)) {
        for (kind, value) in &mut stack.added {
            if *kind == ITEM_NAME
                && let Component::Text(own) = value
                && let Some(own) = translating(own, key)
            {
                own.remove(&java("fallback"));
            }
        }
    }
    if !data.is_empty() {
        stack
            .added
            .push((CUSTOM_DATA, Component::Nbt(Tag::Compound(data))));
    }
    stack.wire = Default::default();
}

/// The name a trade's cost carries for a client shown a stand-in for its item, as that client's own stacks of
/// the item are named: what its merchant screen shows, and matches its inventory against.
pub(crate) fn cost_name(item: i32) -> Option<(i32, Component)> {
    let (ids, Way::Down) = ids::active()? else {
        return None;
    };
    if ids.item.down(item).is_some() {
        return None;
    }
    down_or_substitute(ids.item, ids.substitutes.item, item)?;
    let &(_, key, english) = LACKED_NAMES.iter().find(|n| n.0 == item)?;
    Some((ITEM_NAME, Component::Text(name(key, english))))
}

thread_local! {
    static EXACT: Cell<bool> = const { Cell::new(false) };
}

/// While this lives, an item the other side lacks is written as nothing, not as a stand-in: for what a client
/// writes into an older server's inventory, which would keep the stand-in as the item.
pub(crate) struct Exact(());

impl Exact {
    pub(crate) fn start() -> Self {
        EXACT.set(true);
        Self(())
    }

    pub(crate) fn active() -> bool {
        EXACT.get()
    }
}

impl Drop for Exact {
    fn drop(&mut self) {
        EXACT.set(false);
    }
}

/// Whether a hover names an entity or item the client has no id for. It reads the id against its own registry
/// and fails the whole text on an unknown one.
fn hover_lacked(ids: &Ids, hover: &Tag) -> bool {
    let Tag::Compound(hover) = hover else {
        return false;
    };
    let text = |key: &str| match hover.get(&java(key)) {
        Some(Tag::String(value)) => Some(value.to_string_lossy()),
        _ => None,
    };
    let Some(id) = text("id") else {
        return false;
    };
    match text("action").as_deref() {
        Some("show_entity") => entity_type::NAMES
            .iter()
            .position(|name| *name == id)
            .is_some_and(|kind| ids.entity_type.down(kind as i32).is_none()),
        Some("show_item") => {
            hover.values().any(|part| names_lacked_item(ids, part)) || lacked_item(ids, &id)
        }
        _ => false,
    }
}

/// Whether `id` is an item the client has no id for.
fn lacked_item(ids: &Ids, id: &str) -> bool {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    LACKED_NAMES.iter().any(|&(item, key, _)| {
        item >= 0 && key.rsplit('.').next() == Some(path) && ids.item.down(item).is_none()
    })
}

/// Whether a stack in `tag` (a hovered item's components: what a container or bundle holds) is of an item the
/// client has no id for.
fn names_lacked_item(ids: &Ids, tag: &Tag) -> bool {
    match tag {
        Tag::List(list) => list.iter().any(|t| names_lacked_item(ids, t)),
        Tag::Compound(part) => {
            matches!(part.get(&java("id")), Some(Tag::String(id)) if lacked_item(ids, &id.to_string_lossy()))
                || part.values().any(|t| names_lacked_item(ids, t))
        }
        _ => false,
    }
}

/// Readies a text for the client of `ids`: a translation naming an item or mob newer than it carries the
/// English name as the fallback, and a hover naming one it has no id for is left out. Whether that changed it.
pub(crate) fn text_down(ids: &Ids, tag: &mut Tag) -> bool {
    match tag {
        Tag::List(list) => list
            .iter_mut()
            .fold(false, |changed, t| text_down(ids, t) | changed),
        Tag::Compound(text) => {
            let mut changed = false;
            if let Some(Tag::String(key)) = text.get(&java("translate"))
                && !text.contains_key(&java("fallback"))
            {
                let key = key.to_string_lossy();
                if let Some(&(_, _, english)) = LACKED_NAMES.iter().find(|n| n.1 == key) {
                    text.insert(java("fallback"), Tag::String(java(english)));
                    changed = true;
                }
            }
            if text
                .get(&java("hover_event"))
                .is_some_and(|hover| hover_lacked(ids, hover))
            {
                text.remove(&java("hover_event"));
                changed = true;
            }
            text.values_mut()
                .fold(changed, |changed, t| text_down(ids, t) | changed)
        }
        _ => false,
    }
}

/// Whether a hover the client can't read is anywhere in `tag`.
fn unreadable(ids: &Ids, tag: &Tag) -> bool {
    match tag {
        Tag::List(list) => list.iter().any(|t| unreadable(ids, t)),
        Tag::Compound(text) => {
            text.get(&java("hover_event"))
                .is_some_and(|hover| hover_lacked(ids, hover))
                || text.values().any(|t| unreadable(ids, t))
        }
        _ => false,
    }
}

/// `stack` with the texts it carries readied ([`text_down`]) if the client can't read one of them.
fn readable<'a>(ids: &Ids, stack: &'a Stack) -> Cow<'a, Stack> {
    fn texts(component: &mut Component) -> Vec<&mut Tag> {
        match component {
            Component::Text(text) => vec![text],
            Component::Lore(lines) => lines.iter_mut().collect(),
            Component::WrittenBook(book) => (book.pages.iter_mut())
                .chain(book.pages_filtered.iter_mut().flatten())
                .collect(),
            _ => Vec::new(),
        }
    }
    let fails = stack.added.iter().any(|(_, component)| match component {
        Component::Text(text) => unreadable(ids, text),
        Component::Lore(lines) => lines.iter().any(|t| unreadable(ids, t)),
        Component::WrittenBook(book) => (book.pages.iter())
            .chain(book.pages_filtered.iter().flatten())
            .any(|t| unreadable(ids, t)),
        _ => false,
    });
    if !fails {
        return Cow::Borrowed(stack);
    }
    let mut stack = stack.clone();
    for text in stack.added.iter_mut().flat_map(|(_, c)| texts(c)) {
        text_down(ids, text);
    }
    stack.wire = Default::default();
    Cow::Owned(stack)
}

#[cfg(test)]
#[path = "stand_in/tests.rs"]
mod tests;
