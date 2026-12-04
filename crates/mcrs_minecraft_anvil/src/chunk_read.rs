use crate::chunk::Chunk;
use crate::method_recovery::MethodRecovery;

#[derive(Debug)]
#[non_exhaustive]
pub struct ChunkRead {
    pub chunk: Chunk,
    pub recovery: Option<MethodRecovery>,
}

impl ChunkRead {
    pub(crate) fn new(chunk: Chunk, recovery: Option<MethodRecovery>) -> Self {
        Self { chunk, recovery }
    }
}
