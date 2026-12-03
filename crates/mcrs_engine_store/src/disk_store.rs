use core::fmt::Display;
use core::hash::Hash;

use crate::batch_record::BatchRecord;
use crate::disk_read::DiskRead;
use crate::encode_end::EncodeEnd;
use crate::encoding::Encoding;
use crate::force_outcome::ForceOutcome;
use crate::record_decision::RecordDecision;
use crate::record_size::RecordSize;
use crate::versioned_chunk::VersionedChunk;

pub trait DiskStore: Send + 'static {
    type Key: Copy + Eq + Hash + Send + 'static;
    type Chunk: Clone + Send + 'static;
    type Encoded: Send + 'static;
    type Error: Display + Send + 'static;
    type Region: Copy + Eq + Hash + Send + 'static;

    fn region_of(key: Self::Key) -> Self::Region;

    fn read(&mut self, key: Self::Key) -> Result<DiskRead<Self::Chunk>, Self::Error>;

    fn record_decision(
        &self,
        key: Self::Key,
        chunk: &VersionedChunk<Self::Chunk>,
    ) -> RecordDecision {
        let _ = (key, chunk);
        RecordDecision::Write
    }

    fn encode(
        &mut self,
        key: Self::Key,
        chunk: &Self::Chunk,
        begin: impl FnOnce() -> EncodeEnd<Self::Encoded, Self::Error>,
    ) -> Encoding<Self::Encoded, Self::Error>;

    fn record_size(&self, encoded: &Self::Encoded) -> RecordSize {
        let _ = encoded;
        RecordSize::Bytes(0)
    }

    fn write_batch<'a>(
        &mut self,
        records: impl IntoIterator<Item = BatchRecord<'a, Self::Key, Self::Encoded>, IntoIter: Clone>,
    ) -> Result<(), Self::Error>;

    fn force_next(&mut self) -> ForceOutcome<Self::Error> {
        ForceOutcome::NothingLeft
    }
}
