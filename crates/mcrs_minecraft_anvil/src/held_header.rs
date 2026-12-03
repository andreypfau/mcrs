use std::path::PathBuf;

use mcrs_minecraft_core::RegionPos;

use crate::AnvilError;
use crate::directory_entry::DirectoryEntry;
use crate::placed_record::PlacedRecord;
use crate::region::RegionFile;

#[derive(Debug)]
pub struct HeldHeader {
    path: PathBuf,
    pos: RegionPos,
    bytes: Vec<u8>,
    failed: Vec<PlacedRecord>,
    directory_entry: DirectoryEntry,
}

impl From<RegionFile> for HeldHeader {
    fn from(region: RegionFile) -> Self {
        Self {
            path: region.path,
            pos: region.pos,
            bytes: region.bytes,
            failed: region.failed,
            directory_entry: region.directory_entry,
        }
    }
}

impl HeldHeader {
    pub fn reopen(&self) -> Result<RegionFile, AnvilError> {
        let mut region = if self.path.is_file() {
            let mut region = RegionFile::open(&self.path)?;
            region.directory_entry = self.directory_entry;
            region
        } else {
            RegionFile::create(self.pos, &self.path)
        };
        region.bytes.clone_from(&self.bytes);
        region.failed.clone_from(&self.failed);
        Ok(region)
    }
}
