use core::convert::Infallible;
use core::fmt::Display;
use core::hash::Hash;
use core::marker::PhantomData;

use rustc_hash::FxHashMap;

use crate::batch_record::BatchRecord;
use crate::disk_read::DiskRead;
use crate::disk_store::DiskStore;
use crate::encode_end::EncodeEnd;
use crate::encoding::Encoding;
use crate::versioned_chunk::{VersionedChunk, keep_latest};

#[derive(Debug)]
pub struct MemoryDisk<K, C, E = Infallible> {
    chunks: FxHashMap<K, VersionedChunk<C>>,
    error: PhantomData<fn() -> E>,
}

impl<K, C, E> MemoryDisk<K, C, E> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            chunks: FxHashMap::default(),
            error: PhantomData,
        }
    }
}

impl<K, C, E> Default for MemoryDisk<K, C, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, C, E> DiskStore for MemoryDisk<K, C, E>
where
    K: Copy + Eq + Hash + Send + 'static,
    C: Clone + Send + 'static,
    E: Display + Send + 'static,
{
    type Key = K;
    type Chunk = C;
    type Encoded = C;
    type Error = E;
    type Region = ();

    fn region_of(_: K) {}

    fn read(&mut self, key: K) -> Result<DiskRead<C>, E> {
        Ok(self
            .chunks
            .get(&key)
            .cloned()
            .map_or(DiskRead::Missing, DiskRead::Found))
    }

    fn encode(&mut self, _: K, chunk: &C, _: impl FnOnce() -> EncodeEnd<C, E>) -> Encoding<C, E> {
        Encoding::Done(Ok(chunk.clone()))
    }

    fn write_batch<'a>(
        &mut self,
        records: impl IntoIterator<Item = BatchRecord<'a, K, C>, IntoIter: Clone>,
    ) -> Result<(), E> {
        for record in records {
            keep_latest(
                &mut self.chunks,
                record.key,
                VersionedChunk {
                    version: record.version,
                    chunk: record.encoded.clone(),
                },
            );
        }
        Ok(())
    }
}
