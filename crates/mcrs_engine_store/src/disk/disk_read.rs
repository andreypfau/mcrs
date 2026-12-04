use crate::versioned_chunk::VersionedChunk;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskRead<C> {
    Missing,
    Found(VersionedChunk<C>),
    Recovered(VersionedChunk<C>),
}

impl<C> DiskRead<C> {
    #[must_use]
    pub fn chunk(self) -> Option<VersionedChunk<C>> {
        match self {
            Self::Missing => None,
            Self::Found(chunk) | Self::Recovered(chunk) => Some(chunk),
        }
    }
}
