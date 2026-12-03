use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::read::{GzDecoder, ZlibDecoder};
use lz4_java_wrc::Lz4BlockInput;

use crate::chunk;
use crate::chunk_read::ChunkRead;
use crate::directory_entry::DirectoryEntry;
use crate::method_recovery::MethodRecovery;
use crate::palette::PaletteLookup;
use crate::record_method::RecordMethod;
use crate::record_write::PlacedRecord;
use crate::{AnvilError, ErrorKind};
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_core::RegionPos;
use mcrs_voxel::ColumnPos;

pub const SECTOR_BYTES: usize = 4096;
pub const REGION_SIDE: i32 = 32;

pub(crate) const HEADER_SECTORS: u32 = 2;
pub(crate) const HEADER_BYTES: usize = HEADER_SECTORS as usize * SECTOR_BYTES;
pub(crate) const CHUNK_HEADER_BYTES: usize = 5;
pub(crate) const EXTERNAL_STREAM_FLAG: u8 = 128;
pub(crate) const MAX_RECORD_SECTORS: usize = 255;

impl std::fmt::Debug for RegionFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegionFile")
            .field("path", &self.path)
            .field("pos", &self.pos)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

pub struct RegionFile {
    pub(crate) path: PathBuf,
    pub(crate) pos: RegionPos,
    pub(crate) bytes: Vec<u8>,
    pub(crate) len: u64,
    pub(crate) handle: Handle,
    pub(crate) used: Vec<Record>,
    pub(crate) damaged: Vec<usize>,
    pub(crate) placed: Vec<PlacedRecord>,
    pub(crate) failed: Vec<PlacedRecord>,
    pub(crate) next_header: Vec<u8>,
    pub(crate) directory_entry: DirectoryEntry,
}

pub(crate) enum Handle {
    New,
    Read(File),
    ReadWrite(File),
}

impl Handle {
    pub(crate) fn file(&self) -> Option<&File> {
        match self {
            Self::New => None,
            Self::Read(file) | Self::ReadWrite(file) => Some(file),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) sector: u32,
    pub(crate) count: u32,
}

impl RegionFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AnvilError> {
        let path = path.as_ref();
        let at = |kind: ErrorKind| AnvilError {
            path: path.to_path_buf(),
            kind,
        };
        let pos = parse_region_name(path).ok_or_else(|| at(ErrorKind::FileName))?;
        let mut file = File::open(path).map_err(|source| at(ErrorKind::Io(source)))?;
        let len = file
            .metadata()
            .map_err(|source| at(ErrorKind::Io(source)))?
            .len();
        let mut bytes = Vec::with_capacity(HEADER_BYTES);
        Read::by_ref(&mut file)
            .take(HEADER_BYTES as u64)
            .read_to_end(&mut bytes)
            .map_err(|source| at(ErrorKind::Io(source)))?;
        bytes.resize(HEADER_BYTES, 0);
        Ok(Self {
            path: path.to_path_buf(),
            pos,
            bytes,
            len,
            handle: Handle::Read(file),
            used: Vec::new(),
            damaged: Vec::new(),
            placed: Vec::new(),
            failed: Vec::new(),
            next_header: Vec::new(),
            directory_entry: DirectoryEntry::Forced,
        })
    }

    pub fn create(pos: RegionPos, path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            pos,
            bytes: vec![0; HEADER_BYTES],
            len: HEADER_BYTES as u64,
            handle: Handle::New,
            used: Vec::new(),
            damaged: Vec::new(),
            placed: Vec::new(),
            failed: Vec::new(),
            next_header: Vec::new(),
            directory_entry: DirectoryEntry::Unforced,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn pos(&self) -> RegionPos {
        self.pos
    }

    #[cfg(test)]
    pub fn bytes_held(&self) -> usize {
        self.bytes.len()
    }

    pub fn has_damaged_slot(&self) -> bool {
        self.present().any(|pos| self.record(pos).is_err())
    }

    pub fn external_columns(&self) -> Vec<ColumnPos> {
        let Some(file) = self.handle.file() else {
            return Vec::new();
        };
        self.present()
            .filter(|&pos| {
                self.record(pos)
                    .ok()
                    .flatten()
                    .and_then(|record| record.read_version(file))
                    .is_some_and(|version| version & EXTERNAL_STREAM_FLAG != 0)
            })
            .collect()
    }

    pub fn present(&self) -> impl Iterator<Item = ColumnPos> + '_ {
        (0..REGION_SIDE * REGION_SIDE)
            .filter(move |&slot| self.header_entry(slot as usize) != 0)
            .map(move |slot| self.pos.column_at(slot % REGION_SIDE, slot / REGION_SIDE))
    }

    pub fn read_chunk(
        &self,
        pos: ColumnPos,
        blocks: &impl PaletteLookup<VoxelId>,
        biomes: &impl PaletteLookup<u8>,
    ) -> Result<Option<ChunkRead>, AnvilError> {
        self.decode_chunk(pos, blocks, biomes)
            .and_then(|read| match read {
                Some(read) if read.chunk.pos != pos => Err(ErrorKind::WrongPosition {
                    slot_x: pos.x,
                    slot_z: pos.z,
                    x: read.chunk.pos.x,
                    z: read.chunk.pos.z,
                }),
                read => Ok(read),
            })
            .map_err(|kind| AnvilError {
                path: self.path.clone(),
                kind,
            })
    }

    fn decode_chunk(
        &self,
        pos: ColumnPos,
        blocks: &impl PaletteLookup<VoxelId>,
        biomes: &impl PaletteLookup<u8>,
    ) -> Result<Option<ChunkRead>, ErrorKind> {
        let ColumnPos { x, z } = pos;
        let Some(stored) = self.stored_payload(pos)? else {
            return Ok(None);
        };
        let payload = stored.payload();
        let decode = |method: RecordMethod| {
            decompress(method, payload, x, z)
                .and_then(|nbt| chunk::parse_column(&nbt, blocks, biomes))
        };
        let stub = record_method(stored.method, x, z)?;
        let error = match decode(stub) {
            Ok(chunk) => return Ok(chunk.map(|chunk| ChunkRead::new(chunk, None))),
            Err(error) => error,
        };
        if stored.location == RecordLocation::Inline {
            return Err(error);
        }
        let Some(selected) = select_method(payload).filter(|&method| method != stub) else {
            return Err(error);
        };
        let recovery = MethodRecovery { stub, selected };
        decode(selected)
            .map(|chunk| chunk.map(|chunk| ChunkRead::new(chunk, Some(recovery))))
            .map_err(|_| error)
    }

    pub(crate) fn header_entry(&self, slot: usize) -> i32 {
        be_i32(&self.bytes, slot * 4).unwrap_or(0)
    }

    pub(crate) fn record(&self, pos: ColumnPos) -> Result<Option<Record>, ErrorKind> {
        let ColumnPos { x, z } = pos;
        let chunk_region = RegionPos::from(pos);
        if chunk_region != self.pos {
            return Err(ErrorKind::WrongRegion {
                x,
                z,
                chunk_region_x: chunk_region.x,
                chunk_region_z: chunk_region.z,
                region_x: self.pos.x,
                region_z: self.pos.z,
            });
        }

        let entry = self.header_entry(slot_index(pos));
        if entry == 0 {
            return Ok(None);
        }
        let sector = (entry as u32) >> 8;
        let count = (entry as u32) & 0xff;
        if sector < HEADER_SECTORS {
            return Err(ErrorKind::SectorInHeader { x, z, sector });
        }
        if count == 0 {
            return Err(ErrorKind::NoSectors { x, z, sector });
        }
        let end = sector + count;
        let sectors = usize::try_from(self.len.div_ceil(SECTOR_BYTES as u64)).unwrap_or(usize::MAX);
        if end as usize > sectors {
            return Err(ErrorKind::SectorOutOfBounds {
                x,
                z,
                sector,
                end,
                sectors,
            });
        }
        Ok(Some(Record { sector, count }))
    }

    fn read_record(&self, record: Record) -> Result<Vec<u8>, ErrorKind> {
        let file = self.handle.file().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the region file is not written yet",
            )
        })?;
        Ok(read_sectors(file, record)?)
    }

    pub fn read_nbt(&self, pos: ColumnPos) -> Result<Option<Vec<u8>>, ErrorKind> {
        let ColumnPos { x, z } = pos;
        let Some(stored) = self.stored_payload(pos)? else {
            return Ok(None);
        };
        decompress(record_method(stored.method, x, z)?, stored.payload(), x, z).map(Some)
    }

    fn stored_payload(&self, pos: ColumnPos) -> Result<Option<StoredPayload>, ErrorKind> {
        let ColumnPos { x, z } = pos;
        let Some(record) = self.record(pos)? else {
            return Ok(None);
        };
        let span = self.read_record(record)?;
        let available = span.len().saturating_sub(CHUNK_HEADER_BYTES);
        let (Some(length), Some(&version)) = (be_i32(&span, 0), span.get(4)) else {
            return Err(ErrorKind::PayloadLength {
                x,
                z,
                length: 0,
                available,
            });
        };
        let end = usize::try_from(length)
            .ok()
            .and_then(|length| length.checked_sub(1))
            .and_then(|stored| stored.checked_add(CHUNK_HEADER_BYTES))
            .filter(|&end| end <= span.len());
        let Some(end) = end else {
            return Err(ErrorKind::PayloadLength {
                x,
                z,
                length,
                available,
            });
        };

        if version & EXTERNAL_STREAM_FLAG != 0 {
            let name = format!("c.{x}.{z}.mcc");
            let external = self.path.with_file_name(&name);
            let bytes =
                std::fs::read(&external).map_err(|_| ErrorKind::MissingExternal { x, z, name })?;
            return Ok(Some(StoredPayload {
                method: version & !EXTERNAL_STREAM_FLAG,
                location: RecordLocation::External,
                start: 0,
                end: bytes.len(),
                bytes,
            }));
        }

        Ok(Some(StoredPayload {
            method: version,
            location: RecordLocation::Inline,
            start: CHUNK_HEADER_BYTES,
            end,
            bytes: span,
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecordLocation {
    Inline,
    External,
}

struct StoredPayload {
    method: u8,
    location: RecordLocation,
    bytes: Vec<u8>,
    start: usize,
    end: usize,
}

impl StoredPayload {
    fn payload(&self) -> &[u8] {
        self.bytes.get(self.start..self.end).unwrap_or_default()
    }
}

fn select_method(payload: &[u8]) -> Option<RecordMethod> {
    if payload.starts_with(b"LZ4Block") {
        return Some(RecordMethod::Lz4);
    }
    let &[first, second, ..] = payload else {
        return None;
    };
    if u16::from_be_bytes([first, second]) % 31 == 0 && first & 0x0f == 8 {
        return Some(RecordMethod::Zlib);
    }
    if [first, second] == [0x1f, 0x8b] {
        return Some(RecordMethod::Gzip);
    }
    None
}

fn record_method(id: u8, x: i32, z: i32) -> Result<RecordMethod, ErrorKind> {
    match (RecordMethod::from_id(id), id) {
        (Some(method), _) => Ok(method),
        (None, 127) => Err(ErrorKind::CustomCompression { x, z }),
        (None, id) => Err(ErrorKind::UnknownCompression { x, z, id }),
    }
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

fn read_sectors(mut file: &File, record: Record) -> std::io::Result<Vec<u8>> {
    let len = u64::from(record.count) * SECTOR_BYTES as u64;
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.seek(SeekFrom::Start(
        u64::from(record.sector) * SECTOR_BYTES as u64,
    ))?;
    file.take(len).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn be_i32(bytes: &[u8], at: usize) -> Option<i32> {
    bytes
        .get(at..)?
        .first_chunk()
        .copied()
        .map(i32::from_be_bytes)
}

pub(crate) fn put_be(bytes: &mut [u8], at: usize, value: u32) {
    if let Some(slot) = bytes.get_mut(at..).and_then(<[u8]>::first_chunk_mut) {
        *slot = value.to_be_bytes();
    }
}

pub(crate) fn slot_index(pos: ColumnPos) -> usize {
    (RegionPos::local_z(pos) * REGION_SIDE + RegionPos::local_x(pos)) as usize
}

fn parse_region_name(path: &Path) -> Option<RegionPos> {
    let name = path.file_name()?.to_str()?;
    let ["r", x, z, "mca"] = name.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    Some(RegionPos::new(x.parse().ok()?, z.parse().ok()?))
}

pub(crate) fn decompress(
    method: RecordMethod,
    payload: &[u8],
    x: i32,
    z: i32,
) -> Result<Vec<u8>, ErrorKind> {
    let mut out = Vec::new();
    let read =
        |mut reader: Box<dyn Read + '_>, out: &mut Vec<u8>| reader.read_to_end(out).map(drop);
    let result = match method {
        RecordMethod::Gzip => read(Box::new(GzDecoder::new(payload)), &mut out),
        RecordMethod::Zlib => read(Box::new(ZlibDecoder::new(payload)), &mut out),
        RecordMethod::Uncompressed => read(Box::new(payload), &mut out),
        RecordMethod::Lz4 => read(Box::new(Lz4BlockInput::new(payload)), &mut out),
    };
    result.map_err(|source| ErrorKind::Decompress { x, z, source })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RecordPayload, RegionRecord, SynchronousWrites};

    fn deflated(nbt: &[u8]) -> RecordPayload {
        RecordPayload::compress(nbt, crate::RecordCompression::Zlib).unwrap()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcrs-anvil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut state = 0x9e37_79b9_7f4a_7c15u64 ^ seed;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 32) as u8
            })
            .collect()
    }

    fn entry(region: &RegionFile, pos: ColumnPos) -> Record {
        let entry = region.header_entry(slot_index(pos)) as u32;
        Record {
            sector: entry >> 8,
            count: entry & 0xff,
        }
    }

    #[test]
    fn a_damaged_entry_does_not_stop_a_record_write_of_another_slot() {
        let dir = temp_dir("damaged-entry");
        let path = dir.join("r.0.0.mca");
        let (kept, broken, replaced) = (
            ColumnPos::new(0, 0),
            ColumnPos::new(1, 0),
            ColumnPos::new(2, 0),
        );
        let mut bytes = vec![0u8; HEADER_BYTES];
        let mut record = Vec::new();
        record.extend_from_slice(&2i32.to_be_bytes());
        record.extend_from_slice(&[3, 7]);
        record.resize(SECTOR_BYTES, 0);
        bytes.extend_from_slice(&record);
        put_be(&mut bytes, slot_index(kept) * 4, (HEADER_SECTORS << 8) | 1);
        put_be(&mut bytes, slot_index(broken) * 4, (900 << 8) | 1);
        std::fs::write(&path, bytes).unwrap();

        RegionFile::open(&path)
            .unwrap()
            .write_record(replaced, &deflated(&[1]), SynchronousWrites::Off)
            .unwrap();

        let region = RegionFile::open(&path).unwrap();
        assert_eq!(region.read_nbt(kept).unwrap(), Some(vec![7]));
        assert_eq!(region.read_nbt(replaced).unwrap(), Some(vec![1]));
        assert_eq!(entry(&region, replaced).sector, HEADER_SECTORS + 1);
        assert_eq!(region.header_entry(slot_index(broken)), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_handle_reads_the_new_layout_after_an_in_place_write() {
        let dir = temp_dir("inplace");
        let path = dir.join("r.0.0.mca");
        let (first, second) = (ColumnPos::new(0, 0), ColumnPos::new(1, 0));
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        region
            .write_record(first, &deflated(&[1]), SynchronousWrites::Off)
            .unwrap();
        region
            .write_record(second, &deflated(&[2]), SynchronousWrites::Off)
            .unwrap();

        region
            .write_record(first, &deflated(&noise(20_000, 0)), SynchronousWrites::Off)
            .unwrap();

        assert_eq!(region.read_nbt(second).unwrap(), Some(vec![2]));
        assert_eq!(region.read_nbt(first).unwrap(), Some(noise(20_000, 0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_takes_the_first_free_run_and_reuses_sectors_freed_by_a_header() {
        let dir = temp_dir("first-fit");
        let path = dir.join("r.0.0.mca");
        let [a, b, c, d] = [0, 1, 2, 3].map(|x| ColumnPos::new(x, 0));
        let small = 10;
        let two_sectors = 5_000;
        let steps = [
            (
                a,
                small,
                Record {
                    sector: 2,
                    count: 1,
                },
            ),
            (
                b,
                small,
                Record {
                    sector: 3,
                    count: 1,
                },
            ),
            (
                a,
                two_sectors,
                Record {
                    sector: 4,
                    count: 2,
                },
            ),
            (
                c,
                small,
                Record {
                    sector: 2,
                    count: 1,
                },
            ),
            (
                b,
                two_sectors,
                Record {
                    sector: 6,
                    count: 2,
                },
            ),
            (
                d,
                small,
                Record {
                    sector: 3,
                    count: 1,
                },
            ),
        ];
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        for (step, (pos, len, expected)) in steps.into_iter().enumerate() {
            region
                .write_record(
                    pos,
                    &deflated(&noise(len, step as u64)),
                    SynchronousWrites::Off,
                )
                .unwrap();
            assert_eq!(entry(&region, pos), expected, "step {step}");
        }

        let reopened = RegionFile::open(&path).unwrap();
        let placed: Vec<Record> = [a, b, c, d].map(|pos| entry(&reopened, pos)).to_vec();
        assert_eq!(
            placed,
            [
                Record {
                    sector: 4,
                    count: 2
                },
                Record {
                    sector: 6,
                    count: 2
                },
                Record {
                    sector: 2,
                    count: 1
                },
                Record {
                    sector: 3,
                    count: 1
                },
            ]
        );
        assert_eq!(reopened.read_nbt(a).unwrap(), Some(noise(two_sectors, 2)));
        assert_eq!(reopened.read_nbt(d).unwrap(), Some(noise(small, 5)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_of_a_batch_never_takes_the_sectors_that_another_record_of_it_frees() {
        let dir = temp_dir("batch-sectors");
        let path = dir.join("r.0.0.mca");
        let [a, b, c, d] = [0, 1, 2, 3].map(|x| ColumnPos::new(x, 0));
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        for pos in [a, b] {
            region
                .write_record(pos, &deflated(b"first"), SynchronousWrites::Off)
                .unwrap();
        }
        let (newer, added) = (deflated(b"newer"), deflated(b"added"));
        region
            .write_batch(
                [
                    RegionRecord {
                        pos: a,
                        payload: &newer,
                    },
                    RegionRecord {
                        pos: c,
                        payload: &added,
                    },
                ],
                SynchronousWrites::On,
            )
            .unwrap();
        assert_eq!(
            [a, c].map(|pos| entry(&region, pos).sector),
            [HEADER_SECTORS + 2, HEADER_SECTORS + 3]
        );
        region
            .write_record(d, &deflated(b"later"), SynchronousWrites::Off)
            .unwrap();
        assert_eq!(entry(&region, d).sector, HEADER_SECTORS);

        let reopened = RegionFile::open(&path).unwrap();
        assert_eq!(reopened.read_nbt(a).unwrap(), Some(b"newer".to_vec()));
        assert_eq!(reopened.read_nbt(b).unwrap(), Some(b"first".to_vec()));
        assert_eq!(reopened.read_nbt(c).unwrap(), Some(b"added".to_vec()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_slot_reads_its_old_record_until_the_header_of_its_write() {
        let dir = temp_dir("interrupted");
        let path = dir.join("r.0.0.mca");
        let pos = ColumnPos::new(4, 7);
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        region
            .write_record(pos, &deflated(b"old"), SynchronousWrites::On)
            .unwrap();

        let payload = deflated(&noise(9_000, 1));
        region
            .write_batch_data(
                [RegionRecord {
                    pos,
                    payload: &payload,
                }],
                SynchronousWrites::On,
            )
            .unwrap();
        assert_eq!(region.read_nbt(pos).unwrap(), Some(b"old".to_vec()));
        let crashed = RegionFile::open(&path).unwrap();
        assert_eq!(crashed.read_nbt(pos).unwrap(), Some(b"old".to_vec()));

        region.commit_batch(SynchronousWrites::On).unwrap();
        let reopened = RegionFile::open(&path).unwrap();
        assert_eq!(reopened.read_nbt(pos).unwrap(), Some(noise(9_000, 1)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_header_write_keeps_the_old_and_the_new_sectors_until_the_slot_is_written_again() {
        let dir = temp_dir("failed-header");
        let path = dir.join("r.0.0.mca");
        let (kept, other, last) = (
            ColumnPos::new(0, 0),
            ColumnPos::new(1, 0),
            ColumnPos::new(2, 0),
        );
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        region
            .write_record(kept, &deflated(b"old"), SynchronousWrites::Off)
            .unwrap();
        let new = deflated(b"new");
        region
            .write_batch_data(
                [RegionRecord {
                    pos: kept,
                    payload: &new,
                }],
                SynchronousWrites::Off,
            )
            .unwrap();
        region.handle = Handle::Read(File::open(&path).unwrap());
        assert!(region.commit_batch(SynchronousWrites::Off).is_err());
        assert!(region.has_failed_records());

        region.handle = Handle::ReadWrite(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap(),
        );
        region
            .write_record(other, &deflated(b"other"), SynchronousWrites::Off)
            .unwrap();

        let reopened = RegionFile::open(&path).unwrap();
        assert_eq!(reopened.read_nbt(kept).unwrap(), Some(b"old".to_vec()));
        assert_eq!(reopened.read_nbt(other).unwrap(), Some(b"other".to_vec()));
        assert_eq!(entry(&reopened, kept).sector, HEADER_SECTORS);
        assert_eq!(entry(&reopened, other).sector, HEADER_SECTORS + 2);

        region
            .write_record(kept, &deflated(b"newer"), SynchronousWrites::Off)
            .unwrap();
        assert_eq!(entry(&region, kept).sector, HEADER_SECTORS + 3);
        assert!(!region.has_failed_records());
        region
            .write_record(last, &deflated(b"last"), SynchronousWrites::Off)
            .unwrap();
        assert_eq!(entry(&region, last).sector, HEADER_SECTORS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_shorter_than_the_header_opens_with_no_records_and_takes_a_write() {
        let dir = temp_dir("short-header");
        let path = dir.join("r.0.0.mca");
        let pos = ColumnPos::new(3, 4);
        for len in [0, 100, SECTOR_BYTES, HEADER_BYTES - 1] {
            std::fs::write(&path, vec![0u8; len]).unwrap();
            let mut region = RegionFile::open(&path).unwrap();
            assert_eq!(region.present().count(), 0, "{len} bytes");
            assert_eq!(region.read_nbt(pos).unwrap(), None, "{len} bytes");

            region
                .write_record(pos, &deflated(b"column"), SynchronousWrites::Off)
                .unwrap();

            let reopened = RegionFile::open(&path).unwrap();
            assert_eq!(
                reopened.read_nbt(pos).unwrap(),
                Some(b"column".to_vec()),
                "{len} bytes"
            );
            assert_eq!(entry(&reopened, pos).sector, HEADER_SECTORS, "{len} bytes");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_short_last_sector_reads_up_to_the_record_length() {
        let dir = temp_dir("short-sector");
        let path = dir.join("r.0.0.mca");
        let pos = ColumnPos::new(0, 0);
        let payload = noise(100, 3);
        let mut bytes = vec![0u8; HEADER_BYTES];
        put_be(&mut bytes, 0, (HEADER_SECTORS << 8) | 1);
        bytes.extend_from_slice(&(payload.len() as i32 + 1).to_be_bytes());
        bytes.push(3);
        bytes.extend_from_slice(&payload);
        let record_end = bytes.len();
        for (len, read) in [(record_end, Some(payload.clone())), (record_end - 1, None)] {
            std::fs::write(&path, &bytes[..len]).unwrap();
            let result = RegionFile::open(&path).unwrap().read_nbt(pos);
            match read {
                Some(payload) => assert_eq!(result.unwrap(), Some(payload), "{len} bytes"),
                None => assert!(
                    matches!(result, Err(ErrorKind::PayloadLength { .. })),
                    "{len} bytes: {result:?}"
                ),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_past_255_sectors_moves_to_its_external_file_and_back() {
        let dir = temp_dir("external");
        let path = dir.join("r.-1.0.mca");
        let pos = ColumnPos::new(-3, 5);
        let mcc = dir.join("c.-3.5.mcc");
        let mut region = RegionFile::create(RegionPos::new(-1, 0), &path);

        let fits = noise(255 * SECTOR_BYTES - 1_000, 0);
        let unforced = region
            .write_record(pos, &deflated(&fits), SynchronousWrites::Off)
            .unwrap()
            .unforced;
        assert_eq!(entry(&region, pos).count, 255);
        assert!(!mcc.exists());
        assert!(unforced.region_file && !unforced.external_file);

        let past = noise(255 * SECTOR_BYTES, 1);
        let unforced = region
            .write_record(pos, &deflated(&past), SynchronousWrites::Off)
            .unwrap()
            .unforced;
        assert_eq!(entry(&region, pos).count, 1);
        assert!(mcc.is_file());
        assert!(unforced.external_file && unforced.directory);
        assert_eq!(region.read_nbt(pos).unwrap(), Some(past));

        let unforced = region
            .write_record(pos, &deflated(b"small"), SynchronousWrites::On)
            .unwrap()
            .unforced;
        assert!(!mcc.exists());
        assert_eq!(
            unforced,
            crate::Unforced {
                region_file: false,
                external_file: false,
                directory: true,
            }
        );
        assert_eq!(region.read_nbt(pos).unwrap(), Some(b"small".to_vec()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_delete_of_an_external_file_does_not_fail_its_batch_and_a_later_write_retries_it() {
        let dir = temp_dir("failed-delete");
        let path = dir.join("r.0.0.mca");
        let pos = ColumnPos::new(1, 2);
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        let mcc = region.external_path(pos);
        std::fs::create_dir_all(mcc.join("blocker")).unwrap();

        let written = region
            .write_record(pos, &deflated(b"first"), SynchronousWrites::Off)
            .unwrap();
        assert_eq!(written.failed_deletes.len(), 1);
        assert_eq!(written.failed_deletes[0].path, mcc);
        assert_eq!(region.read_nbt(pos).unwrap(), Some(b"first".to_vec()));

        std::fs::remove_dir_all(&mcc).unwrap();
        std::fs::write(&mcc, b"stale").unwrap();
        let written = region
            .write_record(pos, &deflated(b"second"), SynchronousWrites::Off)
            .unwrap();
        assert!(written.failed_deletes.is_empty());
        assert!(written.unforced.directory);
        assert!(!mcc.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_region_file_that_a_failed_batch_made_keeps_its_directory_unforced_after_a_reopen() {
        let dir = temp_dir("made-by-failed-batch");
        let path = dir.join("r.0.0.mca");
        let pos = ColumnPos::new(0, 0);
        let mut region = RegionFile::create(RegionPos::new(0, 0), &path);
        let first = deflated(b"first");
        region
            .write_batch_data(
                [RegionRecord {
                    pos,
                    payload: &first,
                }],
                SynchronousWrites::Off,
            )
            .unwrap();
        region.handle = Handle::Read(File::open(&path).unwrap());
        assert!(region.commit_batch(SynchronousWrites::Off).is_err());

        let mut reopened = region.into_held().reopen().unwrap();
        let written = reopened
            .write_record(pos, &deflated(b"second"), SynchronousWrites::Off)
            .unwrap();
        assert!(written.unforced.directory);
        let written = reopened
            .write_record(pos, &deflated(b"third"), SynchronousWrites::Off)
            .unwrap();
        assert!(!written.unforced.directory);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
