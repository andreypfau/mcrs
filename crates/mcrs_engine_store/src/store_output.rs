use crate::versioned_chunk::VersionedChunk;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreOutput<K, C> {
    Found { key: K, chunk: VersionedChunk<C> },
    Provisional { key: K, chunk: C },
    Missing { key: K },
    Unreadable { key: K },
    Failed { key: K },
}
