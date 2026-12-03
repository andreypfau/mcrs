use crate::chunk_version::ChunkVersion;

#[derive(Debug)]
pub struct BatchRecord<'a, K, E> {
    pub key: K,
    pub version: ChunkVersion,
    pub encoded: &'a E,
}

impl<K: Copy, E> Clone for BatchRecord<'_, K, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: Copy, E> Copy for BatchRecord<'_, K, E> {}
