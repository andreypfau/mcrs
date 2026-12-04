use crate::versioned_chunk::VersionedChunk;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreInput<K, C> {
    Put { key: K, chunk: VersionedChunk<C> },
    PutProvisional { key: K, chunk: C },
    Settle { key: K, chunk: C },
    Release { key: K },
    Get { key: K },
    Flush,
}
