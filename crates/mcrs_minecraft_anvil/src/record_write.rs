use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::mem;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mcrs_minecraft_core::RegionPos;
use mcrs_voxel::ColumnPos;

use crate::atomic::temp_path;
use crate::directory_entry::DirectoryEntry;
use crate::force_directory::force_directory;
use crate::record_payload::RecordPayload;
use crate::region::{
    CHUNK_HEADER_BYTES, EXTERNAL_STREAM_FLAG, HEADER_SECTORS, Handle, Record, RegionFile,
    SECTOR_BYTES, put_be, slot_index,
};
use crate::region_record::RegionRecord;
use crate::synchronous_writes::SynchronousWrites;
use crate::unforced::Unforced;
use crate::written_batch::WrittenBatch;
use crate::{AnvilError, ErrorKind};

const MAX_FIRST_SECTOR: u32 = (1 << 24) - 1;
const SLOTS: usize = 1024;
const PADDING: [u8; SECTOR_BYTES] = [0; SECTOR_BYTES];

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedRecord {
    pub(crate) slot: usize,
    pos: ColumnPos,
    pub(crate) record: Record,
    stored: Stored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stored {
    InRegion,
    External,
}

impl RegionFile {
    pub fn write_record(
        &mut self,
        pos: ColumnPos,
        payload: &RecordPayload,
        sync: SynchronousWrites,
    ) -> Result<WrittenBatch, AnvilError> {
        self.write_batch([RegionRecord { pos, payload }], sync)
    }

    pub fn write_batch<'a>(
        &mut self,
        records: impl IntoIterator<Item = RegionRecord<'a>, IntoIter: Clone>,
        sync: SynchronousWrites,
    ) -> Result<WrittenBatch, AnvilError> {
        self.write_batch_data(records, sync)?;
        self.commit_batch(sync)
    }

    #[must_use]
    pub fn has_failed_records(&self) -> bool {
        !self.failed.is_empty()
    }

    pub(crate) fn write_batch_data<'a>(
        &mut self,
        records: impl IntoIterator<Item = RegionRecord<'a>, IntoIter: Clone>,
        sync: SynchronousWrites,
    ) -> Result<(), AnvilError> {
        let records = records.into_iter();
        if let Err(error) = self.place_batch(records.clone()) {
            self.placed.clear();
            return Err(error);
        }
        let written = self.write_placed(records, sync);
        if written.is_err() {
            self.keep_failed();
        }
        written
    }

    pub(crate) fn commit_batch(
        &mut self,
        sync: SynchronousWrites,
    ) -> Result<WrittenBatch, AnvilError> {
        let committed = self.commit_placed(sync);
        if committed.is_err() {
            self.keep_failed();
        }
        committed
    }

    fn keep_failed(&mut self) {
        self.failed.append(&mut self.placed);
    }

    fn place_batch<'a>(
        &mut self,
        records: impl Iterator<Item = RegionRecord<'a>>,
    ) -> Result<(), AnvilError> {
        self.placed.clear();
        self.collect_used();
        for RegionRecord { pos, payload } in records {
            let region = RegionPos::from(pos);
            if region != self.pos {
                return Err(self.error(ErrorKind::WrongRegion {
                    x: pos.x,
                    z: pos.z,
                    chunk_region_x: region.x,
                    chunk_region_z: region.z,
                    region_x: self.pos.x,
                    region_z: self.pos.z,
                }));
            }
            let (stored, count) = if payload.is_external() {
                (Stored::External, 1)
            } else {
                (Stored::InRegion, payload.sectors())
            };
            let record = u32::try_from(count)
                .ok()
                .and_then(|count| {
                    let sector = first_fit(&self.used, count)?;
                    Some(Record { sector, count })
                })
                .ok_or_else(|| self.error(ErrorKind::Io(region_full())))?;
            let at = self
                .used
                .partition_point(|used| used.sector < record.sector);
            self.used.insert(at, record);
            self.placed.push(PlacedRecord {
                slot: slot_index(pos),
                pos,
                record,
                stored,
            });
        }
        Ok(())
    }

    fn write_placed<'a>(
        &mut self,
        records: impl Iterator<Item = RegionRecord<'a>> + Clone,
        sync: SynchronousWrites,
    ) -> Result<(), AnvilError> {
        for (record, placed) in records.clone().zip(&self.placed) {
            if placed.stored == Stored::External {
                self.write_external(record.pos, &record.payload.bytes, sync)?;
            }
        }
        self.writable()
            .map_err(|source| self.error(ErrorKind::Io(source)))?;
        let mut end = self.len;
        let written = self.handle.file().map_or_else(
            || Err(no_handle()),
            |file| {
                for (record, placed) in records.zip(&self.placed) {
                    let record_end = write_record_bytes(file, record.payload, placed)?;
                    end = end.max(record_end);
                }
                if sync == SynchronousWrites::On {
                    file.sync_all()?;
                }
                Ok(())
            },
        );
        self.len = end;
        written.map_err(|source| self.error(ErrorKind::Io(source)))
    }

    fn commit_placed(&mut self, sync: SynchronousWrites) -> Result<WrittenBatch, AnvilError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| {
                u32::try_from(duration.as_secs()).unwrap_or(u32::MAX)
            });
        let created = self.directory_entry == DirectoryEntry::Unforced;
        self.next_header.clone_from(&self.bytes);
        for &slot in &self.damaged {
            put_be(&mut self.next_header, slot * 4, 0);
        }
        for placed in &self.placed {
            let entry = (placed.record.sector << 8) | placed.record.count;
            put_be(&mut self.next_header, placed.slot * 4, entry);
            put_be(&mut self.next_header, SECTOR_BYTES + placed.slot * 4, now);
        }
        let header = self.handle.file().map_or_else(
            || Err(no_handle()),
            |file| {
                write_at(file, 0, &self.next_header)?;
                if sync == SynchronousWrites::On {
                    file.sync_all()?;
                    if created {
                        force_directory(self.directory())?;
                    }
                }
                Ok(())
            },
        );
        header.map_err(|source| self.error(ErrorKind::Io(source)))?;
        mem::swap(&mut self.bytes, &mut self.next_header);
        self.damaged.clear();
        let placed = mem::take(&mut self.placed);
        self.failed
            .retain(|failed| placed.iter().all(|placed| placed.slot != failed.slot));
        self.directory_entry = DirectoryEntry::Forced;
        let mut removed = false;
        let mut external = false;
        let mut failed_deletes = Vec::new();
        for placed in &placed {
            match placed.stored {
                Stored::External => external = true,
                Stored::InRegion => {
                    let path = self.external_path(placed.pos);
                    match fs::remove_file(&path) {
                        Ok(()) => removed = true,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(source) => failed_deletes.push(AnvilError {
                            path,
                            kind: ErrorKind::Io(source),
                        }),
                    }
                }
            }
        }
        self.placed = placed;
        self.placed.clear();
        let deferred = sync == SynchronousWrites::Off;
        Ok(WrittenBatch {
            unforced: Unforced {
                region_file: deferred,
                external_file: deferred && external,
                directory: removed || (deferred && (external || created)),
            },
            failed_deletes,
        })
    }

    pub fn external_path(&self, pos: ColumnPos) -> PathBuf {
        self.directory().join(format!("c.{}.{}.mcc", pos.x, pos.z))
    }

    pub fn directory(&self) -> &Path {
        self.path
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    fn error(&self, kind: ErrorKind) -> AnvilError {
        AnvilError {
            path: self.path.clone(),
            kind,
        }
    }

    fn write_external(
        &self,
        pos: ColumnPos,
        payload: &[u8],
        sync: SynchronousWrites,
    ) -> Result<(), AnvilError> {
        let target = self.external_path(pos);
        let at = |source: io::Error| AnvilError {
            path: target.clone(),
            kind: ErrorKind::Io(source),
        };
        let temp = temp_path(&target).map_err(at)?;
        let written = File::create(&temp)
            .and_then(|mut file| {
                file.write_all(payload)?;
                if sync == SynchronousWrites::On {
                    file.sync_all()?;
                }
                Ok(())
            })
            .and_then(|()| fs::rename(&temp, &target));
        if let Err(error) = written {
            let _ = fs::remove_file(&temp);
            return Err(at(error));
        }
        if sync == SynchronousWrites::On {
            force_directory(self.directory()).map_err(at)?;
        }
        Ok(())
    }

    fn writable(&mut self) -> io::Result<()> {
        let handle = mem::replace(&mut self.handle, Handle::New);
        self.handle = match handle {
            Handle::New => {
                let mut file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(&self.path)?;
                file.write_all(&self.bytes)?;
                Handle::ReadWrite(file)
            }
            Handle::Read(file) => {
                match OpenOptions::new().read(true).write(true).open(&self.path) {
                    Ok(writable) => Handle::ReadWrite(writable),
                    Err(error) => {
                        self.handle = Handle::Read(file);
                        return Err(error);
                    }
                }
            }
            writable => writable,
        };
        Ok(())
    }

    fn collect_used(&mut self) {
        let file_sectors = self.len.div_ceil(SECTOR_BYTES as u64);
        self.used.clear();
        self.damaged.clear();
        for slot in 0..SLOTS {
            let entry = self.header_entry(slot) as u32;
            let record = Record {
                sector: entry >> 8,
                count: entry & 0xff,
            };
            if entry == 0 {
                continue;
            }
            if record.sector < HEADER_SECTORS
                || record.count == 0
                || u64::from(record.sector) >= file_sectors
            {
                self.damaged.push(slot);
                continue;
            }
            self.used.push(record);
        }
        self.used
            .extend(self.failed.iter().map(|failed| failed.record));
        self.used.sort_unstable_by_key(|record| record.sector);
    }
}

fn first_fit(used: &[Record], count: u32) -> Option<u32> {
    let mut candidate = HEADER_SECTORS;
    for record in used {
        if record.sector >= candidate.saturating_add(count) {
            break;
        }
        candidate = candidate.max(record.sector.saturating_add(record.count));
    }
    (candidate <= MAX_FIRST_SECTOR).then_some(candidate)
}

fn region_full() -> io::Error {
    io::Error::new(
        io::ErrorKind::StorageFull,
        "the record does not fit the sector range of a region file",
    )
}

fn no_handle() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "the region file is not open")
}

fn write_at(mut file: &File, offset: usize, bytes: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset as u64))?;
    file.write_all(bytes)
}

fn write_record_bytes(
    mut file: &File,
    payload: &RecordPayload,
    placed: &PlacedRecord,
) -> io::Result<u64> {
    let compression = payload.compression.id();
    let (version, body): (u8, &[u8]) = match placed.stored {
        Stored::External => (compression | EXTERNAL_STREAM_FLAG, &[]),
        Stored::InRegion => (compression, &payload.bytes),
    };
    let length = i32::try_from(body.len() + 1).map_err(|_| region_full())?;
    let mut head = [0; CHUNK_HEADER_BYTES];
    if let Some(bytes) = head.first_chunk_mut::<4>() {
        *bytes = length.to_be_bytes();
    }
    if let Some(byte) = head.get_mut(4) {
        *byte = version;
    }
    let start = u64::from(placed.record.sector) * SECTOR_BYTES as u64;
    let end = start + u64::from(placed.record.count) * SECTOR_BYTES as u64;
    let used = (head.len() + body.len()) as u64;
    let padding = usize::try_from(end.saturating_sub(start).saturating_sub(used)).unwrap_or(0);
    file.seek(SeekFrom::Start(start))?;
    file.write_all(&head)?;
    file.write_all(body)?;
    file.write_all(PADDING.get(..padding).unwrap_or(&[]))?;
    Ok(end)
}
