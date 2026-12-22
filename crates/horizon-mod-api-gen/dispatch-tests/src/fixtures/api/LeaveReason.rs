#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    Killed,
    Discarded,
    UnloadedToChunk,
    UnloadedWithPlayer,
    ChangedDimension,
}
