use std::io::{self, Write};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use lz4_java_wrc::{Context, Lz4BlockOutput};

use crate::record_compression::RecordCompression;
use crate::region_layout::{CHUNK_HEADER_BYTES, MAX_RECORD_SECTORS, SECTOR_BYTES};

const ZLIB_LEVEL: u32 = 6;
const LZ4_BLOCK_BYTES: usize = 1 << 16;
const LZ4_END_BLOCK: [u8; 21] = [
    b'L', b'Z', b'4', b'B', b'l', b'o', b'c', b'k', 0x16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordPayload {
    pub(crate) compression: RecordCompression,
    pub(crate) bytes: Vec<u8>,
}

impl RecordPayload {
    pub fn compress(nbt: &[u8], compression: RecordCompression) -> io::Result<Self> {
        match compression {
            RecordCompression::Zlib => Self::deflate(nbt),
            RecordCompression::Lz4 => Ok(Self {
                compression,
                bytes: lz4(nbt)?,
            }),
            RecordCompression::Uncompressed => Ok(Self {
                compression,
                bytes: nbt.to_vec(),
            }),
        }
    }

    fn deflate(nbt: &[u8]) -> io::Result<Self> {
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

    #[must_use]
    pub fn record_bytes(&self) -> u64 {
        (CHUNK_HEADER_BYTES + self.bytes.len()) as u64
    }

    #[must_use]
    pub fn is_external(&self) -> bool {
        self.sectors() > MAX_RECORD_SECTORS
    }

    pub(crate) fn sectors(&self) -> usize {
        (CHUNK_HEADER_BYTES + self.bytes.len()).div_ceil(SECTOR_BYTES)
    }
}

fn lz4(nbt: &[u8]) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut output = Lz4BlockOutput::with_context(&mut bytes, Context::default(), LZ4_BLOCK_BYTES)?;
    output.write_all(nbt)?;
    output.flush()?;
    drop(output);
    bytes.extend_from_slice(&LZ4_END_BLOCK);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use lz4_java_wrc::Lz4BlockInput;

    use super::*;

    #[test]
    fn an_lz4_payload_holds_blocks_of_at_most_64_kib_and_ends_with_an_empty_raw_block() {
        let nbt: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
        let payload = RecordPayload::compress(&nbt, RecordCompression::Lz4).unwrap();
        assert_eq!(payload.compression().id(), 4);
        let bytes = &payload.bytes;
        let mut at = 0;
        let mut originals = Vec::new();
        while at < bytes.len() {
            let header = &bytes[at..at + 21];
            assert_eq!(&header[..8], b"LZ4Block");
            assert!(matches!(header[8], 0x26 | 0x16), "token {:#x}", header[8]);
            let data = u32::from_le_bytes(header[9..13].try_into().unwrap()) as usize;
            let original = u32::from_le_bytes(header[13..17].try_into().unwrap());
            originals.push(original);
            at += 21 + data;
        }
        assert_eq!(originals, [65_536, 65_536, 18_928, 0]);
        let end = &bytes[bytes.len() - 21..];
        assert_eq!(&end[..9], b"LZ4Block\x16");
        assert_eq!(end[9..], [0; 12]);
        let mut decoded = Vec::new();
        Lz4BlockInput::new(bytes.as_slice())
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, nbt);
    }
}
