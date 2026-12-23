//! Player data only its own player's client is sent.
use super::{
    AttachmentCodec, AttachmentError, AttachmentStore, AttachmentType, AttachmentWrite, Holder,
};

/// A key for data on a player that only that player's own client is sent: a quest log or a mana
/// bar others must not read out of their game. [`AttachmentType::sync`] sends to every client
/// that sees the holder instead.
///
/// The owner's client is sent the value when it changes and, with the player's other data, on
/// joining, respawning and changing dimension. The mark is saved with the value, so a loaded
/// value stays private before its mod reads it.
///
/// It is private from other players' clients only: operators read it with `/data get entity`, and
/// it is plain in the save file. Other mods on the server can read it too, and a mod that writes
/// the key through an [`AttachmentType`] with `sync: true` sends it to everyone again.
// no wire: host-local key with callback pointers; attachment calls cross by namespace/name and codec.
pub struct OwnerAttachmentType<T: 'static> {
    key: AttachmentType<T>,
}

impl<T> OwnerAttachmentType<T> {
    /// A key under `namespace:name`. `codec` gives both the saved and the sent form.
    pub const fn new(
        namespace: &'static str,
        name: &'static str,
        default: fn() -> T,
        codec: AttachmentCodec<T>,
    ) -> Self {
        Self {
            key: AttachmentType {
                namespace,
                name,
                default,
                codec: Some(codec),
                copy_on_death: false,
                sync: false,
            },
        }
    }
    /// Keep the value when the player respawns.
    pub const fn copy_on_death(mut self) -> Self {
        self.key.copy_on_death = true;
        self
    }
    /// The same key as a plain type, to query it or to read it from
    /// `player_clone`'s original player.
    pub const fn key(&self) -> &AttachmentType<T> {
        &self.key
    }
}

impl<T: Clone + Send + Sync + 'static> OwnerAttachmentType<T> {
    /// Read `player`'s value, inserting the default if absent; see [`AttachmentType::get`].
    pub fn get<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<T, AttachmentError> {
        if let Some(value) = self.get_existing(store, player)? {
            return Ok(value);
        }
        let holder = Holder::Player(player);
        if store.read_only(holder) {
            return Err(AttachmentError::ReadOnlyHolder);
        }
        let value = (self.key.default)();
        self.key
            .keep(store, holder, value.clone(), AttachmentWrite::Default)?;
        self.mark(store, player, true)?;
        Ok(value)
    }
    /// Whether `player` carries a value; never inserts the default.
    pub fn has<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<bool, AttachmentError> {
        self.key.has(store, Holder::Player(player))
    }
    /// Read `player`'s value only if present; see [`AttachmentType::get_existing`].
    pub fn get_existing<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<Option<T>, AttachmentError> {
        self.claim(store, player)?;
        self.key.get_existing(store, Holder::Player(player))
    }
    /// Replace `player`'s value.
    pub fn set<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
        value: T,
    ) -> Result<(), AttachmentError> {
        self.claim(store, player)?;
        self.key.set(store, Holder::Player(player), value)?;
        self.mark(store, player, true)
    }
    /// Remove `player`'s value; see [`AttachmentType::remove`].
    pub fn remove<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<Option<T>, AttachmentError> {
        self.claim(store, player)?;
        self.key.remove(store, Holder::Player(player))
    }
    /// Send `player`'s current value to their client again.
    pub fn sync_data<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<(), AttachmentError> {
        self.mark(store, player, true)
    }
    /// Makes a value the owner's that a plain type kept under this key, such as one saved by an
    /// older version of the mod. A read-only player's value stays as it is.
    fn claim<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
    ) -> Result<(), AttachmentError> {
        match self.mark(store, player, false) {
            Err(AttachmentError::ReadOnlyHolder) => Ok(()),
            done => done,
        }
    }
    fn mark<S: AttachmentStore + ?Sized>(
        &self,
        store: &mut S,
        player: u128,
        resend: bool,
    ) -> Result<(), AttachmentError> {
        store.sync_to_owner(
            Holder::Player(player),
            self.key.namespace,
            self.key.name,
            resend,
        )
    }
}
