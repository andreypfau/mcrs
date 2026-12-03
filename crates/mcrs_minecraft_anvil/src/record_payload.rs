use std::io::{self, Write};

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::record_compression::RecordCompression;

const ZLIB_LEVEL: u32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordPayload {
    pub(crate) compression: RecordCompression,
    pub(crate) bytes: Vec<u8>,
}

impl RecordPayload {
    pub fn deflate(nbt: &[u8]) -> io::Result<Self> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(ZLIB_LEVEL));
        encoder.write_all(nbt)?;
        Ok(Self {
            compression: RecordCompression::Zlib,
            bytes: encoder.finish()?,
        })
    }

    #[must_use]
    pub fn compression(&self) -> RecordCompression {
        self.compression
    }
}
