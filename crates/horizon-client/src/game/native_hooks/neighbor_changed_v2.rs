use super::*;

impl GameLevel<'_> {
    /// `neighborChanged` for the parts that write blocks in it: the host is the mutable
    /// level with its ticks. Follow-up neighbour updates queue on the active
    /// `NeighborUpdater` and stay bounded by `maxChainedNeighborUpdates`.
    #[inline(always)]
    pub(in crate::game) fn native_neighbor_changed_v2(
        &mut self,
        ticks: &mut Ticks,
        dimension: LevelDimension,
        pos: BlockPos,
        state: BlockStateId,
        changed: mod_api::BlockKey,
        moved: bool,
    ) {
        self.fire_neighbor_changed_v2(ticks, dimension, pos, state, changed, moved);
    }
}
