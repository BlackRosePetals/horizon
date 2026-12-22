//! The `neighbor_changed_v2` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// An authoritative server is about to deliver `neighborChanged`.
    /// State and block IDs are valid in this level's registries for this call.
    /// Asked after every `neighbor_changed`, whose host cannot write. A part that has both, for
    /// older games too, is asked here only.
    /// The host is the mutable level with its ticks (`&mut dyn LevelWriteHost`), as
    /// vanilla's `neighborChanged` gets the level: a part may read its inputs
    /// (`signal`, `has_neighbor_signal`), schedule its tick, or write blocks
    /// immediately (`set_block`, `remove_block`, `set_block_property`). Follow-up
    /// neighbour updates queue on the active `NeighborUpdater` rather than recursing
    /// synchronously and stay bounded by vanilla's `maxChainedNeighborUpdates`.
    #[hook(
        side = "server",
        contract = "listen",
        scope = "block",
        key = "state",
        wire = "neighbor_changed",
        version = 2,
        target = "horizon_client::game::native_hooks::neighbor_changed_v2::GameLevel<'_>::native_neighbor_changed_v2",
        neoforge = "none (vanilla Block.neighborChanged; NeoForge adds no event or extension for it); BlockEvent.NeighborNotifyEvent is the neighbour broadcast, a different point"
    )]
    fn neighbor_changed_v2();
}
