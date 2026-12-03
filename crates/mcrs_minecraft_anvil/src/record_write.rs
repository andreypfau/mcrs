use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::{GzEncoder, ZlibEncoder};
use lz4_java_wrc::Lz4BlockOutput;
use mcrs_minecraft_core::RegionPos;
use mcrs_voxel::ColumnPos;

use crate::atomic::temp_path;
use crate::force_directory::force_directory;
use crate::region::{
    CHUNK_HEADER_BYTES, EXTERNAL_STREAM_FLAG, HEADER_SECTORS, Handle, Record, RegionFile,
    SECTOR_BYTES, put_be, slot_index,
};
use crate::synchronous_writes::SynchronousWrites;
use crate::unforced::Unforced;
use crate::{AnvilError, ErrorKind};

const GZIP: u8 = 1;
const ZLIB: u8 = 2;
const NO_COMPRESSION: u8 = 3;
const LZ4: u8 = 4;
const ZLIB_LEVEL: u32 = 6;
const MAX_RECORD_SECTORS: usize = 255;
const MAX_FIRST_SECTOR: u32 = (1 << 24) - 1;
const SLOTS: usize = 1024;
const PADDING: [u8; SECTOR_BYTES] = [0; SECTOR_BYTES];

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedRecord {
    slot: usize,
    pos: ColumnPos,
    record: Record,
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
        nbt: &[u8],
        sync: SynchronousWrites,
    ) -> Result<Unforced, AnvilError> {
        let placed = self.write_data(pos, nbt, sync)?;
        self.commit(placed, sync)
    }

    pub(crate) fn write_data(
        &mut self,
        pos: ColumnPos,
        nbt: &[u8],
        sync: SynchronousWrites,
    ) -> Result<PlacedRecord, AnvilError> {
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
        let old_method = self.external_method(pos);
        let mut payload = std::mem::take(&mut self.payload);
        let written = self.place(pos, nbt, old_method, &mut payload, sync);
        self.payload = payload;
        written
    }

    fn place(
        &mut self,
        pos: ColumnPos,
        nbt: &[u8],
        old_method: Option<u8>,
        payload: &mut Vec<u8>,
        sync: SynchronousWrites,
    ) -> Result<PlacedRecord, AnvilError> {
        compress(ZLIB, nbt, payload).map_err(|source| self.error(ErrorKind::Io(source)))?;
        let mut method = ZLIB;
        let sectors = (CHUNK_HEADER_BYTES + payload.len()).div_ceil(SECTOR_BYTES);
        let stored = if sectors > MAX_RECORD_SECTORS {
            Stored::External
        } else {
            Stored::InRegion
        };
        if stored == Stored::External
            && let Some(old) = old_method
            && old != ZLIB
        {
            method = old;
            compress(method, nbt, payload).map_err(|source| self.error(ErrorKind::Io(source)))?;
        }
        let (count, length, body): (usize, usize, &[u8]) = match stored {
            Stored::External => (1, 1, &[]),
            Stored::InRegion => (sectors, payload.len() + 1, payload),
        };
        let (Ok(count), Ok(length)) = (u32::try_from(count), i32::try_from(length)) else {
            return Err(self.error(ErrorKind::Io(region_full())));
        };
        let sector = self
            .first_fit(count)
            .ok_or_else(|| self.error(ErrorKind::Io(region_full())))?;
        if stored == Stored::External {
            self.write_external(pos, payload, sync)?;
        }
        self.writable()
            .map_err(|source| self.error(ErrorKind::Io(source)))?;
        let mut head = [0; CHUNK_HEADER_BYTES];
        if let Some(bytes) = head.first_chunk_mut::<4>() {
            *bytes = length.to_be_bytes();
        }
        if let Some(version) = head.get_mut(4) {
            *version = match stored {
                Stored::External => method | EXTERNAL_STREAM_FLAG,
                Stored::InRegion => method,
            };
        }
        let start = u64::from(sector) * SECTOR_BYTES as u64;
        let end = start + u64::from(count) * SECTOR_BYTES as u64;
        let written = self.handle.file().map_or_else(
            || Err(no_handle()),
            |file| write_record_bytes(file, start, end, &head, body, sync),
        );
        if written.is_ok() {
            self.len = self.len.max(end);
        }
        written.map_err(|source| self.error(ErrorKind::Io(source)))?;
        Ok(PlacedRecord {
            slot: slot_index(pos),
            pos,
            record: Record { sector, count },
            stored,
        })
    }

    pub(crate) fn commit(
        &mut self,
        placed: PlacedRecord,
        sync: SynchronousWrites,
    ) -> Result<Unforced, AnvilError> {
        let entry = (placed.record.sector << 8) | placed.record.count;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs() as u32);
        let created = matches!(self.handle, Handle::Created(_));
        let header = self.handle.file().map_or_else(
            || Err(no_handle()),
            |file| {
                write_at(file, placed.slot * 4, &entry.to_be_bytes())?;
                write_at(file, SECTOR_BYTES + placed.slot * 4, &now.to_be_bytes())
            },
        );
        put_be(&mut self.bytes, placed.slot * 4, entry);
        put_be(&mut self.bytes, SECTOR_BYTES + placed.slot * 4, now);
        header.map_err(|source| self.error(ErrorKind::Io(source)))?;
        if sync == SynchronousWrites::On {
            let forced = self
                .handle
                .file()
                .map_or_else(|| Err(no_handle()), File::sync_all)
                .and_then(|()| {
                    if created {
                        force_directory(self.directory())
                    } else {
                        Ok(())
                    }
                });
            forced.map_err(|source| self.error(ErrorKind::Io(source)))?;
        }
        self.handle = match std::mem::replace(&mut self.handle, Handle::New) {
            Handle::Created(file) => Handle::ReadWrite(file),
            handle => handle,
        };
        let removed = match placed.stored {
            Stored::External => false,
            Stored::InRegion => match fs::remove_file(self.external_path(placed.pos)) {
                Ok(()) => true,
                Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                Err(error) => return Err(self.error(ErrorKind::Io(error))),
            },
        };
        let deferred = sync == SynchronousWrites::Off;
        let external = placed.stored == Stored::External;
        Ok(Unforced {
            region_file: deferred,
            external_file: deferred && external,
            directory: removed || (deferred && (external || created)),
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

    fn external_method(&self, pos: ColumnPos) -> Option<u8> {
        let record = self.record(pos).ok().flatten()?;
        let version = record.read_version(self.handle.file()?)?;
        (version & EXTERNAL_STREAM_FLAG != 0).then_some(version & !EXTERNAL_STREAM_FLAG)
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
        let handle = std::mem::replace(&mut self.handle, Handle::New);
        self.handle = match handle {
            Handle::New => {
                let mut file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&self.path)?;
                file.write_all(&self.bytes)?;
                Handle::Created(file)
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

    fn first_fit(&mut self, count: u32) -> Option<u32> {
        let file_sectors = self.len.div_ceil(SECTOR_BYTES as u64);
        self.used.clear();
        for slot in 0..SLOTS {
            let entry = self.header_entry(slot) as u32;
            let record = Record {
                sector: entry >> 8,
                count: entry & 0xff,
            };
            if entry == 0
                || record.sector < HEADER_SECTORS
                || record.count == 0
                || u64::from(record.sector) >= file_sectors
            {
                continue;
            }
            self.used.push(record);
        }
        self.used.sort_unstable_by_key(|record| record.sector);
        let mut candidate = HEADER_SECTORS;
        for record in &self.used {
            if record.sector >= candidate.saturating_add(count) {
                break;
            }
            candidate = candidate.max(record.sector.saturating_add(record.count));
        }
        (candidate <= MAX_FIRST_SECTOR).then_some(candidate)
    }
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
    start: u64,
    end: u64,
    head: &[u8],
    body: &[u8],
    sync: SynchronousWrites,
) -> io::Result<()> {
    let used = (head.len() + body.len()) as u64;
    let padding = usize::try_from(end.saturating_sub(start).saturating_sub(used)).unwrap_or(0);
    file.seek(SeekFrom::Start(start))?;
    file.write_all(head)?;
    file.write_all(body)?;
    file.write_all(PADDING.get(..padding).unwrap_or(&[]))?;
    if sync == SynchronousWrites::On {
        file.sync_all()?;
    }
    Ok(())
}

fn compress(method: u8, nbt: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    out.clear();
    match method {
        GZIP => {
            let mut encoder = GzEncoder::new(out, Compression::new(ZLIB_LEVEL));
            encoder.write_all(nbt)?;
            encoder.finish().map(drop)
        }
        ZLIB => {
            let mut encoder = ZlibEncoder::new(out, Compression::new(ZLIB_LEVEL));
            encoder.write_all(nbt)?;
            encoder.finish().map(drop)
        }
        NO_COMPRESSION => {
            out.extend_from_slice(nbt);
            Ok(())
        }
        LZ4 => {
            let mut encoder = Lz4BlockOutput::new(out);
            encoder.write_all(nbt)?;
            encoder.flush()
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the old external record has a compression with no writer",
        )),
    }
}
