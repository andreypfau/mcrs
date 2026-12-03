use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use crate::region_layout::SECTOR_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) sector: u32,
    pub(crate) count: u32,
}

impl Record {
    pub(crate) fn read_version(self, mut file: &File) -> Option<u8> {
        let offset = u64::from(self.sector) * SECTOR_BYTES as u64 + 4;
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut version = [0];
        file.read_exact(&mut version).ok()?;
        Some(version[0])
    }
}
