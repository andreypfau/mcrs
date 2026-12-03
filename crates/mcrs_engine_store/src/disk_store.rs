use core::fmt::Display;
use core::hash::Hash;

use crate::versioned_chunk::VersionedChunk;

pub trait DiskStore: Send + 'static {
    type Key: Copy + Eq + Hash + Send + 'static;
    type Chunk: Clone + Send + 'static;
    type Error: Display + Send + 'static;
    type Region: Copy + Eq + Hash + Send + 'static;

    fn region_of(key: Self::Key) -> Self::Region;

    fn read(&mut self, key: Self::Key) -> Result<Option<VersionedChunk<Self::Chunk>>, Self::Error>;

    fn write_region<'a>(
        &mut self,
        region: Self::Region,
        columns: impl Iterator<Item = (Self::Key, &'a VersionedChunk<Self::Chunk>)>,
    ) -> Result<(), Self::Error>
    where
        Self::Chunk: 'a;
}
