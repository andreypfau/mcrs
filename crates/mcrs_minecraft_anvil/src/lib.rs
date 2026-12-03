mod atomic;
mod chunk;
mod chunk_read;
mod directory_entry;
#[cfg(any(test, feature = "bench-helpers"))]
pub mod fixture;
mod force_directory;
mod held_header;
mod method_recovery;
mod palette;
pub mod piece;
mod placed_record;
#[rustfmt::skip]
pub mod registry_keys;
mod record;
mod record_compression;
mod record_method;
mod record_payload;
mod record_write;
mod region;
mod region_layout;
mod region_record;
mod retrogen;
mod sector_record;
#[rustfmt::skip]
pub mod structure_piece_keys;
mod structures;
mod synchronous_writes;
mod ticks;
mod unforced;
mod write;
mod written_batch;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod vanilla_files;

pub use atomic::write_atomic;
pub use chunk::{Chunk, ChunkDecodeReport, LIGHT_BYTES, Light, Section, parse as parse_chunk};
pub use chunk_read::ChunkRead;
pub use force_directory::force_directory;
pub use held_header::HeldHeader;
pub use mcrs_minecraft_chunk::chunk_status_keys::ChunkStatus;
pub use method_recovery::MethodRecovery;
pub use palette::{PaletteLookup, Properties};
pub use piece::SavedPiece;
pub use record::{BlendingData, Heightmaps, UpgradeData};
pub use record_compression::RecordCompression;
pub use record_method::RecordMethod;
pub use record_payload::RecordPayload;
pub use region::{REGION_SIDE, RegionFile};
pub use region_layout::SECTOR_BYTES;
pub use region_record::RegionRecord;
pub use retrogen::RetroGen;
pub use structures::{ChunkStructures, DroppedStructure, StructureStart};
pub use synchronous_writes::SynchronousWrites;
pub use ticks::{SavedBlockTick, SavedFluidTick, SavedTick};
pub use unforced::Unforced;
pub use write::{PaletteId, PaletteNames, write_chunk};
pub use written_batch::WrittenBatch;

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
#[error("{path}: {kind}")]
pub struct AnvilError {
    pub path: PathBuf,
    pub kind: ErrorKind,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorKind {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("file name is not `r.<x>.<z>.mca`")]
    FileName,
    #[error(
        "chunk {x},{z} belongs to region {chunk_region_x},{chunk_region_z}, not {region_x},{region_z}"
    )]
    WrongRegion {
        x: i32,
        z: i32,
        chunk_region_x: i32,
        chunk_region_z: i32,
        region_x: i32,
        region_z: i32,
    },
    #[error("chunk {x},{z}: sector {sector} overlaps the header")]
    SectorInHeader { x: i32, z: i32, sector: u32 },
    #[error("chunk {x},{z}: the header entry at sector {sector} has a sector count of 0")]
    NoSectors { x: i32, z: i32, sector: u32 },
    #[error("chunk {x},{z}: sectors {sector}..{end} run past the {sectors}-sector file")]
    SectorOutOfBounds {
        x: i32,
        z: i32,
        sector: u32,
        end: u32,
        sectors: usize,
    },
    #[error(
        "chunk {x},{z}: payload length {length}, but only {available} bytes are in its sectors"
    )]
    PayloadLength {
        x: i32,
        z: i32,
        length: i32,
        available: usize,
    },
    #[error("chunk {x},{z}: compression id {id} is not a RegionFileVersion")]
    UnknownCompression { x: i32, z: i32, id: u8 },
    #[error("chunk {x},{z}: compression id 127 is the custom scheme, which has no reader")]
    CustomCompression { x: i32, z: i32 },
    #[error("chunk {x},{z}: {source}")]
    Decompress {
        x: i32,
        z: i32,
        source: std::io::Error,
    },
    #[error("chunk {x},{z}: external chunk file `{name}` is missing")]
    MissingExternal { x: i32, z: i32, name: String },
    #[error("{0}")]
    Nbt(#[from] mcrs_minecraft_nbt::Error),
    #[error("DataVersion {found}, expected {expected}")]
    DataVersion { found: i32, expected: i32 },
    #[error("no DataVersion, expected {expected}")]
    MissingDataVersion { expected: i32 },
    #[error("the chunk has no status")]
    MissingStatus,
    #[error("the record in slot {slot_x},{slot_z} says it is chunk {x},{z}")]
    WrongPosition {
        slot_x: i32,
        slot_z: i32,
        x: i32,
        z: i32,
    },
    #[error("a block entity has no valid `{key}`")]
    BlockEntityKey { key: &'static str },
    #[error("`{name}` is not a block state this registry knows")]
    UnknownPaletteEntry { name: String },
    #[error("section {y}: `{field}` palette is empty")]
    EmptyPalette { y: i8, field: &'static str },
    #[error(
        "section {y}: `{field}` palette has {len} entries, more than the {max} an index can address"
    )]
    PaletteTooLarge {
        y: i8,
        field: &'static str,
        len: usize,
        max: usize,
    },
    #[error("section {y}: `{field}` needs {bits} bits per entry but has no `data`")]
    MissingData {
        y: i8,
        field: &'static str,
        bits: u32,
    },
    #[error("section {y}: `{field}` has a single-entry palette but also carries `data`")]
    UnexpectedData { y: i8, field: &'static str },
    #[error(
        "section {y}: `{field}` `data` is {found} longs, expected {expected} at {bits} bits per entry"
    )]
    DataLength {
        y: i8,
        field: &'static str,
        found: usize,
        expected: usize,
        bits: u32,
    },
    #[error("section {y}: `{field}` entry {index} is out of range for a palette of {len}")]
    PaletteIndex {
        y: i8,
        field: &'static str,
        index: u16,
        len: usize,
    },
    #[error("section {y}: `{field}` is {found} bytes, expected 2048")]
    LightLength {
        y: i8,
        field: &'static str,
        found: usize,
    },
    #[error("block {x},{y},{z} is not in chunk {chunk_x},{chunk_z}")]
    BlockOutsideChunk {
        x: i32,
        y: i32,
        z: i32,
        chunk_x: i32,
        chunk_z: i32,
    },
    #[error("chunk {x},{z} holds no block states for section {section_y}")]
    NoBlockStates { x: i32, z: i32, section_y: i32 },
    #[error("section {y}: `{field}` holds id {id}, which the palette names never handed out")]
    UnnamedPaletteId { y: i8, field: &'static str, id: u16 },
}
