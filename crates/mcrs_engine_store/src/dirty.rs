use mcrs_engine_link::TaskId;

use crate::versioned_chunk::VersionedChunk;
use crate::write_order::WritePlace;

pub(crate) struct Dirty<C, E> {
    pub(crate) chunk: VersionedChunk<C>,
    pub(crate) place: WritePlace,
    pub(crate) encode: EncodeState<E>,
    pub(crate) attempt: Attempt,
}

impl<C, E> Dirty<C, E> {
    pub(crate) fn new(chunk: VersionedChunk<C>, place: WritePlace) -> Self {
        Self {
            chunk,
            place,
            encode: EncodeState::Due,
            attempt: Attempt::First,
        }
    }
}

pub(crate) enum EncodeState<E> {
    Due,
    Running(TaskId),
    Ready(E),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attempt {
    First,
    Retry,
}
