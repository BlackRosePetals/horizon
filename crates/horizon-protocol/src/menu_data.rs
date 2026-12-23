//! A mod menu's data slot values whole, where `ClientboundContainerSetDataPacket`s fall short.
//!
//! That packet's value is a short, which is what a vanilla client can store,
//! but a native mod's data slots are `i32`. A value outside `i16` changes
//! there (`100000` arrives as `-31072`), and a value kept in two slots arrives
//! one half at a time. When a broadcast changed more than one slot, or one
//! whose value is outside the short, or was, a Horizon server sends a Horizon
//! client this payload with every slot the broadcast changed, whole, and then
//! the shorts as always. The client sets the payload's slots together and
//! keeps a value its short then matches, so it never holds a short, or half
//! of a change, in between. One change inside the short goes as its short
//! alone, and a vanilla client gets the shorts alone. The counterpart of
//! `horizon:anvil_cost` for the anvil's cost. Clientbound only.
//!
//! A payload is the window id, then how many slots follow, then each slot's
//! id and value.
use crate::{
    Error, Result,
    buf::{Reader, Writer},
};

/// The custom payload channel.
pub const CHANNEL: &str = "horizon:menu_data";
/// Data slots a menu has at most: a mod menu type declares 0 to 256, and a
/// client keeps ids under this.
pub const MAX_SLOTS: usize = 256;
/// The longest a VarInt is on the wire.
const MAX_VARINT_BYTES: usize = 5;
/// The largest payload [`decode`] takes: the window id, the slot count and
/// [`MAX_SLOTS`] slots, every VarInt at its longest. A larger one is refused
/// before it is copied.
pub const MAX_BYTES: usize =
    2 * MAX_VARINT_BYTES + MAX_SLOTS * (MAX_VARINT_BYTES + size_of::<i32>());

/// The values of window `window`'s data slots a broadcast changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Values {
    /// The window the shorts that follow are for.
    pub window: i32,
    /// `(slot id, value)`, each id under [`MAX_SLOTS`].
    pub slots: Vec<(u16, i32)>,
}

/// The value `ContainerSetData` sends for `value`, and whether `value` is
/// outside it, so that this payload goes first even for one slot.
pub fn short(value: i32) -> (i16, bool) {
    match i16::try_from(value) {
        Ok(short) => (short, false),
        Err(_) => (value as i16, true),
    }
}

/// A message's payload.
pub fn encode(values: &Values) -> Vec<u8> {
    let mut w = Writer::new();
    w.varint(values.window);
    w.varint(values.slots.len() as i32);
    for &(id, value) in &values.slots {
        w.varint(i32::from(id));
        w.i32(value);
    }
    w.data
}

/// A payload's values; an error for one that is cut, has trailing bytes, more
/// than [`MAX_SLOTS`] slots or a slot id outside them.
pub fn decode(data: &[u8]) -> Result<Values> {
    let mut r = Reader::new(data);
    let window = r.varint()?;
    let count = usize::try_from(r.varint()?)
        .ok()
        .filter(|&count| count <= MAX_SLOTS)
        .ok_or_else(|| Error::new("menu data: bad slot count"))?;
    let mut slots = Vec::with_capacity(count);
    for _ in 0..count {
        let id = u16::try_from(r.varint()?)
            .ok()
            .filter(|&id| usize::from(id) < MAX_SLOTS)
            .ok_or_else(|| Error::new("menu data: bad slot id"))?;
        slots.push((id, r.i32()?));
    }
    if r.remaining() > 0 {
        return Err(Error::new("menu data: trailing bytes"));
    }
    Ok(Values { window, slots })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_outside_the_short_follows_whole() {
        // The short alone is the regression: 100000 becomes -31072, -70000 becomes -4464.
        assert_eq!(short(100_000), (-31_072, true));
        assert_eq!(short(-70_000), (-4_464, true));
        assert_eq!(short(i32::MAX), (-1, true));
        assert_eq!(short(i32::MIN), (0, true));
        assert_eq!(short(32_767), (32_767, false));
        assert_eq!(short(-32_768), (-32_768, false));
        assert_eq!(short(7), (7, false));
    }

    #[test]
    fn values_round_trip() {
        let values = Values {
            window: 3,
            slots: vec![(0, 100_000), (255, i32::MIN), (17, i32::MAX)],
        };
        assert_eq!(decode(&encode(&values)).unwrap(), values);
        let none = Values {
            window: 1,
            slots: Vec::new(),
        };
        assert_eq!(decode(&encode(&none)).unwrap(), none);
    }

    #[test]
    fn a_bad_payload_is_refused() {
        let mut full = encode(&Values {
            window: 3,
            slots: vec![(1, 100_000)],
        });
        assert!(decode(&full[..full.len() - 1]).is_err(), "cut");
        full.push(0);
        assert!(decode(&full).is_err(), "trailing bytes");

        let mut w = Writer::new();
        w.varint(3);
        w.varint(MAX_SLOTS as i32 + 1);
        assert!(decode(&w.data).is_err(), "more slots than a menu has");

        let mut w = Writer::new();
        w.varint(3);
        w.varint(-1);
        assert!(decode(&w.data).is_err(), "a negative count");

        for id in [MAX_SLOTS as i32, -1, 65_536] {
            let mut w = Writer::new();
            w.varint(3);
            w.varint(1);
            w.varint(id);
            w.i32(5);
            assert!(decode(&w.data).is_err(), "slot id {id}");
        }
    }
}
