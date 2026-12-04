pub const SECTOR_BYTES: usize = 4096;

pub(crate) const HEADER_SECTORS: u32 = 2;
pub(crate) const HEADER_BYTES: usize = HEADER_SECTORS as usize * SECTOR_BYTES;
pub(crate) const CHUNK_HEADER_BYTES: usize = 5;
pub(crate) const EXTERNAL_STREAM_FLAG: u8 = 128;
pub(crate) const MAX_RECORD_SECTORS: usize = 255;
