use mcrs_minecraft_resource::ResourceLocationBuf;
use std::io::Write;
use std::path::{Path, PathBuf};

use mcrs_minecraft_nbt::compound::NbtCompound;
use mcrs_minecraft_nbt::tag::NbtTag;

use mcrs_voxel::ColumnPos;

use crate::chunk::LIGHT_BYTES;
use crate::region_layout::SECTOR_BYTES;
use mcrs_minecraft_chunk::PalettedContainer::Homogeneous;
use mcrs_minecraft_chunk::section::{Biomes, Blocks, NoiseBiomes};
use mcrs_minecraft_chunk::{SectionKind, VoxelId};
use std::cell::Cell;

use crate::{
    AnvilError, ChunkStatus, ErrorKind, MethodRecovery, PaletteLookup, Properties, RecordMethod,
    RegionFile,
};
use mcrs_minecraft_core::VERSION;

const GZIP: u8 = 1;
const ZLIB: u8 = 2;
const NONE: u8 = 3;
const LZ4: u8 = 4;
const EXTERNAL: u8 = 128;

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mcrs_anvil_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn region(&self, x: i32, z: i32, slots: &[(i32, i32, u8, Vec<u8>)]) -> PathBuf {
        let path = self.dir.join(format!("r.{x}.{z}.mca"));
        std::fs::write(&path, build_region(slots)).unwrap();
        path
    }

    fn external(&self, x: i32, z: i32, bytes: &[u8]) {
        std::fs::write(self.dir.join(format!("c.{x}.{z}.mcc")), bytes).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn build_region(slots: &[(i32, i32, u8, Vec<u8>)]) -> Vec<u8> {
    let mut header = vec![0u8; 2 * SECTOR_BYTES];
    let mut body = Vec::new();
    for (x, z, version, payload) in slots {
        let sector = 2 + body.len() / SECTOR_BYTES;
        let mut record = Vec::with_capacity(5 + payload.len());
        record.extend_from_slice(&(payload.len() as i32 + 1).to_be_bytes());
        record.push(*version);
        record.extend_from_slice(payload);
        let sector_count = record.len().div_ceil(SECTOR_BYTES);
        record.resize(sector_count * SECTOR_BYTES, 0);
        body.extend_from_slice(&record);

        let slot = ((z & 31) * 32 + (x & 31)) as usize;
        let entry = ((sector as i32) << 8 | sector_count as i32).to_be_bytes();
        header[slot * 4..slot * 4 + 4].copy_from_slice(&entry);
        header[SECTOR_BYTES + slot * 4..SECTOR_BYTES + slot * 4 + 4]
            .copy_from_slice(&1_700_000_000i32.to_be_bytes());
    }
    header.extend_from_slice(&body);
    header
}

fn deflated(nbt: &[u8]) -> crate::RecordPayload {
    crate::RecordPayload::compress(nbt, crate::RecordCompression::Zlib).unwrap()
}

fn compress(version: u8, nbt: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    match version {
        GZIP => {
            let mut w = flate2::write::GzEncoder::new(&mut out, flate2::Compression::default());
            w.write_all(nbt).unwrap();
            w.finish().unwrap();
        }
        ZLIB => {
            let mut w = flate2::write::ZlibEncoder::new(&mut out, flate2::Compression::default());
            w.write_all(nbt).unwrap();
            w.finish().unwrap();
        }
        NONE => out.extend_from_slice(nbt),
        LZ4 => {
            let mut w = lz4_java_wrc::Lz4BlockOutput::new(&mut out);
            w.write_all(nbt).unwrap();
            w.flush().unwrap();
            drop(w);
        }
        other => panic!("no encoder for compression {other}"),
    }
    out
}

fn nbt_bytes(compound: &NbtCompound) -> Vec<u8> {
    mcrs_minecraft_nbt::Nbt::new(String::new(), compound.clone())
        .write()
        .unwrap()
        .to_vec()
}

fn block(name: &str) -> NbtCompound {
    let mut entry = NbtCompound::new();
    entry.put_string("id", name.to_string());
    entry
}

fn block_with(name: &str, key: &str, value: &str) -> NbtCompound {
    let mut props = NbtCompound::new();
    props.put_string(key, value.to_string());
    let mut entry = block(name);
    entry.put_component("properties", props);
    entry
}

fn container(palette: Vec<NbtTag>, data: Option<Vec<i64>>) -> NbtCompound {
    let mut c = NbtCompound::new();
    c.put_list("palette", palette);
    if let Some(data) = data {
        c.put("data", NbtTag::LongArray(data));
    }
    c
}

fn pack(entries: &[u16], bits: u32) -> Vec<i64> {
    let per_long = 64 / bits as usize;
    let mut longs = vec![0i64; entries.len().div_ceil(per_long)];
    for (index, &entry) in entries.iter().enumerate() {
        let shift = (index % per_long) as u32 * bits;
        longs[index / per_long] |= ((entry as u64) << shift) as i64;
    }
    longs
}

fn section(y: i8, block_states: NbtCompound) -> NbtCompound {
    let mut s = NbtCompound::new();
    s.put_byte("Y", y);
    s.put_component("block_states", block_states);
    s
}

fn chunk_nbt(x: i32, z: i32, sections: Vec<NbtTag>) -> NbtCompound {
    chunk_nbt_versioned(x, z, sections, VERSION.world_version)
}

fn chunk_nbt_versioned(x: i32, z: i32, sections: Vec<NbtTag>, data_version: i32) -> NbtCompound {
    let mut root = chunk_nbt_without_status(x, z, sections, data_version);
    root.put_string("status", "minecraft:full".to_string());
    root
}

fn chunk_nbt_without_status(
    x: i32,
    z: i32,
    sections: Vec<NbtTag>,
    data_version: i32,
) -> NbtCompound {
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", data_version);
    root.put_int("xPos", x);
    root.put_int("zPos", z);
    root.put_int("yPos", -4);
    root.put_bool("isLightOn", true);
    root.put_long("InhabitedTime", 42);
    root.put_long("LastUpdate", 1757);
    root.put_list("sections", sections);
    root
}

fn retrogen_record(target_status: &str, rerun: &[&str]) -> NbtCompound {
    let mut record = NbtCompound::new();
    record.put_string("target_status", target_status.to_string());
    record.put_list(
        "statuses_to_rerun",
        rerun
            .iter()
            .map(|status| NbtTag::String(status.to_string()))
            .collect(),
    );
    record
}

fn chunk_with_retrogen(status: &str, record: NbtCompound) -> NbtCompound {
    let mut root = chunk_nbt_without_status(0, 0, Vec::new(), VERSION.world_version);
    root.put_string("status", status.to_string());
    root.put_component("retrogen", record);
    root
}

fn quart_biomes(entries: &[u16]) -> NbtCompound {
    container(
        vec![
            NbtTag::String("minecraft:plains".to_string()),
            NbtTag::String("minecraft:desert".to_string()),
        ],
        Some(pack(entries, 1)),
    )
}

fn section_with_noise_biomes(y: i8, noise_biomes: NbtCompound) -> NbtCompound {
    let mut s = section(
        y,
        container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
    );
    s.put_component("noise_biomes", noise_biomes);
    s
}

fn chunk_at(status: &str, sections: Vec<NbtTag>) -> NbtCompound {
    let mut root = chunk_nbt_without_status(0, 0, sections, VERSION.world_version);
    root.put_string("status", status.to_string());
    root
}

fn single_slot(version: u8, root: &NbtCompound) -> Vec<(i32, i32, u8, Vec<u8>)> {
    vec![(0, 0, version, compress(version, &nbt_bytes(root)))]
}

#[derive(Default)]
struct TestRegistry {
    asked: Cell<usize>,
}

const AIR: VoxelId = VoxelId(0);
const STONE: VoxelId = VoxelId(100);
const OAK_LOG: VoxelId = VoxelId(200);
const OAK_LOG_Y: VoxelId = VoxelId(201);
const BEDROCK: VoxelId = VoxelId(300);
const DEEPSLATE: VoxelId = VoxelId(301);
const PLAINS: u8 = 1;
const DESERT: u8 = 2;

fn numbered(index: u16) -> VoxelId {
    VoxelId(1000 + index)
}

impl PaletteLookup<VoxelId> for TestRegistry {
    fn resolve(&self, name: &str, properties: Properties<'_>) -> Option<VoxelId> {
        self.asked.set(self.asked.get() + 1);
        match name {
            "minecraft:air" => Some(AIR),
            "minecraft:stone" => Some(STONE),
            "minecraft:oak_log" if properties.get("axis") == Some("y") => Some(OAK_LOG_Y),
            "minecraft:oak_log" => Some(OAK_LOG),
            "minecraft:bedrock" => Some(BEDROCK),
            "minecraft:deepslate" => Some(DEEPSLATE),
            _ => name
                .strip_prefix("minecraft:block_")?
                .parse()
                .ok()
                .map(numbered),
        }
    }
}

impl PaletteLookup<u8> for TestRegistry {
    fn resolve(&self, name: &str, _properties: Properties<'_>) -> Option<u8> {
        match name {
            "minecraft:plains" => Some(PLAINS),
            "minecraft:desert" => Some(DESERT),
            _ => None,
        }
    }
}

fn read_one(
    fixture: &Fixture,
    version: u8,
    root: &NbtCompound,
) -> Result<crate::Chunk, AnvilError> {
    read_with(fixture, version, root, &TestRegistry::default())
}

fn read_with(
    fixture: &Fixture,
    version: u8,
    root: &NbtCompound,
    registry: &TestRegistry,
) -> Result<crate::Chunk, AnvilError> {
    let path = fixture.region(0, 0, &single_slot(version, root));
    Ok(RegionFile::open(&path)?
        .read_chunk(ColumnPos::new(0, 0), registry, registry)?
        .unwrap()
        .chunk)
}

#[test]
fn every_compression_id_round_trips() {
    let fixture = Fixture::new("compression");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
        ))],
    );
    for version in [GZIP, ZLIB, NONE, LZ4] {
        let chunk = read_one(&fixture, version, &root).unwrap();
        assert_eq!(chunk.sections.len(), 1, "compression {version}");
        assert_eq!(
            chunk.sections[0].block_states,
            Some(Homogeneous(STONE)),
            "compression {version}"
        );
    }
}

#[test]
fn custom_compression_is_a_loud_error() {
    let fixture = Fixture::new("custom");
    let path = fixture.region(0, 0, &[(0, 0, 127, b"whatever".to_vec())]);
    let err = RegionFile::open(&path)
        .unwrap()
        .read_chunk(
            ColumnPos::new(0, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::CustomCompression { .. }),
        "{err}"
    );
    assert!(err.to_string().contains("127"), "{err}");
}

#[test]
fn external_chunks_come_from_the_mcc_file() {
    let fixture = Fixture::new("external");
    let root = chunk_nbt(
        33,
        2,
        vec![NbtTag::Compound(section(
            1,
            container(vec![NbtTag::Compound(block("minecraft:deepslate"))], None),
        ))],
    );
    fixture.external(33, 2, &compress(ZLIB, &nbt_bytes(&root)));
    let path = fixture.region(1, 0, &[(33, 2, ZLIB | EXTERNAL, Vec::new())]);

    let region = RegionFile::open(&path).unwrap();
    assert_eq!(
        region.present().collect::<Vec<_>>(),
        vec![ColumnPos::new(33, 2)]
    );
    let chunk = region
        .read_chunk(
            ColumnPos::new(33, 2),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap()
        .unwrap()
        .chunk;
    assert_eq!(chunk.pos.x, 33);
    assert_eq!(chunk.sections[0].block_states, Some(Homogeneous(DEEPSLATE)));
}

#[test]
fn a_missing_mcc_file_is_a_loud_error() {
    let fixture = Fixture::new("external_missing");
    let path = fixture.region(0, 0, &[(0, 0, ZLIB | EXTERNAL, Vec::new())]);
    let err = RegionFile::open(&path)
        .unwrap()
        .read_chunk(
            ColumnPos::new(0, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::MissingExternal { .. }),
        "{err}"
    );
    assert!(err.to_string().contains("c.0.0.mcc"), "{err}");
}

#[test]
fn an_external_record_whose_file_has_another_method_reads_with_the_method_of_its_bytes() {
    enum Expect {
        Recovered(u8),
        Unreadable,
    }
    use Expect::*;
    let fixture = Fixture::new("external_method");
    let nbt = nbt_bytes(&chunk_nbt(0, 0, Vec::new()));
    let cases = [
        (ZLIB | EXTERNAL, LZ4, Recovered(LZ4)),
        (NONE | EXTERNAL, LZ4, Recovered(LZ4)),
        (LZ4 | EXTERNAL, ZLIB, Recovered(ZLIB)),
        (NONE | EXTERNAL, GZIP, Recovered(GZIP)),
        (ZLIB | EXTERNAL, NONE, Unreadable),
        (ZLIB, LZ4, Unreadable),
        (127 | EXTERNAL, LZ4, Unreadable),
        (5 | EXTERNAL, LZ4, Unreadable),
    ];
    for (stub, method, expect) in cases {
        let payload = compress(method, &nbt);
        let record = if stub & EXTERNAL == 0 {
            payload
        } else {
            fixture.external(0, 0, &payload);
            Vec::new()
        };
        let path = fixture.region(0, 0, &[(0, 0, stub, record)]);
        let read = RegionFile::open(&path).unwrap().read_chunk(
            ColumnPos::new(0, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        );
        let case = format!("stub {stub}, file {method}");
        match (read, expect) {
            (Ok(Some(read)), Recovered(selected)) => assert_eq!(
                read.recovery,
                Some(MethodRecovery {
                    stub: RecordMethod::from_id(stub & !EXTERNAL).unwrap(),
                    selected: RecordMethod::from_id(selected).unwrap(),
                }),
                "{case}"
            ),
            (Err(_), Unreadable) => {}
            (read, _) => panic!("{case}: {read:?}"),
        }
    }
}

#[test]
fn an_empty_slot_reads_as_absent() {
    let fixture = Fixture::new("absent");
    let path = fixture.region(0, 0, &single_slot(ZLIB, &chunk_nbt(0, 0, Vec::new())));
    let region = RegionFile::open(&path).unwrap();
    assert_eq!(region.present().count(), 1);
    assert!(
        region
            .read_chunk(
                ColumnPos::new(1, 0),
                &TestRegistry::default(),
                &TestRegistry::default()
            )
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_chunk_outside_the_region_is_a_loud_error() {
    let fixture = Fixture::new("wrong_region");
    let path = fixture.region(0, 0, &single_slot(ZLIB, &chunk_nbt(0, 0, Vec::new())));
    let err = RegionFile::open(&path)
        .unwrap()
        .read_chunk(
            ColumnPos::new(32, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap_err();
    assert!(matches!(err.kind, ErrorKind::WrongRegion { .. }), "{err}");
}

#[test]
fn a_record_that_names_another_column_than_its_slot_is_unreadable() {
    let fixture = Fixture::new("record_position");
    let err = read_one(&fixture, ZLIB, &chunk_nbt(1, 0, Vec::new())).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::WrongPosition { .. }), "{err}");
    assert!(err.to_string().contains("slot 0,0"), "{err}");
    assert!(err.to_string().contains("chunk 1,0"), "{err}");
}

#[test]
fn a_record_without_position_keys_reads_as_column_zero() {
    let fixture = Fixture::new("record_no_position");
    let mut root = chunk_nbt(0, 0, Vec::new());
    root.child_tags
        .retain(|(key, _)| key != "xPos" && key != "zPos");
    assert_eq!(
        read_one(&fixture, ZLIB, &root).unwrap().pos,
        ColumnPos::new(0, 0)
    );
}

#[test]
fn every_cell_holds_its_resolved_id() {
    let fixture = Fixture::new("remap");
    let mut entries = vec![0u16; Blocks::ENTRY_COUNT];
    entries[Blocks::index(1, 0, 0)] = 1;
    entries[Blocks::index(0, 0, 1)] = 2;
    entries[Blocks::index(15, 15, 15)] = 2;
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(
                vec![
                    NbtTag::Compound(block("minecraft:air")),
                    NbtTag::Compound(block("minecraft:stone")),
                    NbtTag::Compound(block_with("minecraft:oak_log", "axis", "y")),
                ],
                Some(pack(&entries, 4)),
            ),
        ))],
    );
    let chunk = read_one(&fixture, ZLIB, &root).unwrap();
    let blocks = chunk.sections[0].block_states.as_ref().unwrap();

    let ids = [AIR, STONE, OAK_LOG_Y];
    let mut index = 0;
    blocks.for_each(|cell| {
        assert_eq!(cell, ids[entries[index] as usize], "cell {index}");
        index += 1;
    });
    assert_eq!(index, Blocks::ENTRY_COUNT);
}

#[test]
fn a_uniform_container_holds_its_value_in_every_cell() {
    let fixture = Fixture::new("remap_uniform");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
        ))],
    );
    let chunk = read_one(&fixture, ZLIB, &root).unwrap();
    let blocks = chunk.sections[0].block_states.as_ref().unwrap();
    let mut cells = 0;
    blocks.for_each(|cell| {
        assert_eq!(cell, STONE);
        cells += 1;
    });
    assert_eq!(cells, Blocks::ENTRY_COUNT);
}

#[test]
fn an_unknown_key_in_a_palette_entry_is_a_loud_error() {
    let fixture = Fixture::new("palette_unknown_key");
    let mut entry = block("minecraft:stone");
    entry.put_int("Weight", 3);
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(vec![NbtTag::Compound(entry)], None),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::Nbt(_)), "{err}");
    assert!(err.to_string().contains("Weight"), "{err}");
}

#[test]
fn an_unresolvable_palette_entry_is_a_loud_error() {
    let fixture = Fixture::new("resolve_unknown");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(vec![NbtTag::Compound(block("modded:widget"))], None),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(&err.kind, ErrorKind::UnknownPaletteEntry { name } if name == "modded:widget"),
        "{err}"
    );
}

#[test]
fn a_single_value_section_with_data_is_a_loud_error() {
    let fixture = Fixture::new("single_value_data");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(
                vec![NbtTag::Compound(block("minecraft:stone"))],
                Some(vec![0i64; 256]),
            ),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::UnexpectedData { .. }),
        "{err}"
    );
}

#[test]
fn a_global_palette_section_is_stored_at_its_own_width() {
    let fixture = Fixture::new("global_palette");
    let palette: Vec<NbtTag> = (0..300)
        .map(|i| NbtTag::Compound(block(&format!("minecraft:block_{i}"))))
        .collect();
    let mut entries = vec![0u16; Blocks::ENTRY_COUNT];
    entries[Blocks::index(0, 0, 0)] = 299;
    entries[Blocks::index(3, 4, 5)] = 256;
    entries[Blocks::index(15, 15, 15)] = 137;

    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(palette, Some(pack(&entries, 9))),
        ))],
    );
    let registry = TestRegistry::default();
    let chunk = read_with(&fixture, ZLIB, &root, &registry).unwrap();
    assert_eq!(registry.asked.get(), 300, "every palette entry is resolved");
    let blocks = chunk.sections[0].block_states.as_ref().unwrap();
    assert_eq!(blocks.get(0, 0, 0), Some(numbered(299)));
    assert_eq!(blocks.get(3, 4, 5), Some(numbered(256)));
    assert_eq!(blocks.get(15, 15, 15), Some(numbered(137)));
    assert_eq!(blocks.get(1, 0, 0), Some(numbered(0)));
}

#[test]
fn a_biome_container_of_the_old_entry_count_is_a_load_error() {
    let fixture = Fixture::new("biome_old_entry_count");
    let mut s = section(
        0,
        container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
    );
    s.put_component(
        "biomes",
        container(
            vec![
                NbtTag::String("minecraft:plains".to_string()),
                NbtTag::String("minecraft:desert".to_string()),
            ],
            Some(vec![0i64; 1]),
        ),
    );

    let err = read_one(&fixture, ZLIB, &chunk_nbt(0, 0, vec![NbtTag::Compound(s)])).unwrap_err();
    assert!(
        matches!(
            err.kind,
            ErrorKind::DataLength {
                found: 1,
                expected: 64,
                bits: 1,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_missing_data_array_is_an_error_not_an_empty_section() {
    let fixture = Fixture::new("missing_data");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(
                vec![
                    NbtTag::Compound(block("minecraft:air")),
                    NbtTag::Compound(block("minecraft:stone")),
                ],
                None,
            ),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::MissingData { bits: 4, .. }),
        "{err}"
    );
}

#[test]
fn a_256_entry_palette_is_stored_at_eight_bits() {
    let fixture = Fixture::new("eight_bits");
    let palette: Vec<NbtTag> = (0..256)
        .map(|i| NbtTag::Compound(block(&format!("minecraft:block_{i}"))))
        .collect();
    let mut entries = vec![0u16; Blocks::ENTRY_COUNT];
    entries[Blocks::index(0, 0, 0)] = 255;
    entries[Blocks::index(9, 0, 0)] = 200;
    entries[Blocks::index(15, 15, 15)] = 1;

    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(palette, Some(pack(&entries, 8))),
        ))],
    );
    let chunk = read_one(&fixture, ZLIB, &root).unwrap();
    let blocks = chunk.sections[0].block_states.as_ref().unwrap();
    assert_eq!(blocks.get(0, 0, 0), Some(numbered(255)));
    assert_eq!(blocks.get(9, 0, 0), Some(numbered(200)));
    assert_eq!(blocks.get(15, 15, 15), Some(numbered(1)));
    assert_eq!(blocks.get(1, 0, 0), Some(numbered(0)));
}

#[test]
fn a_palette_too_large_to_index_is_a_loud_error() {
    let fixture = Fixture::new("palette_too_large");
    let palette: Vec<NbtTag> = (0..=u16::MAX as u32 + 1)
        .map(|i| NbtTag::Compound(block(&format!("b{i}"))))
        .collect();
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(0, container(palette, None)))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::PaletteTooLarge { len: 65537, .. }),
        "{err}"
    );
}

#[test]
fn an_empty_palette_is_a_loud_error() {
    let fixture = Fixture::new("empty_palette");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(0, container(Vec::new(), None)))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::EmptyPalette { .. }), "{err}");
}

#[test]
fn a_data_array_of_the_wrong_length_is_an_error() {
    let fixture = Fixture::new("data_length");
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(
                vec![
                    NbtTag::Compound(block("minecraft:air")),
                    NbtTag::Compound(block("minecraft:stone")),
                ],
                Some(vec![0i64; 255]),
            ),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(
            err.kind,
            ErrorKind::DataLength {
                found: 255,
                expected: 256,
                bits: 4,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_palette_index_past_the_palette_is_an_error() {
    let fixture = Fixture::new("palette_index");
    let mut entries = vec![0u16; Blocks::ENTRY_COUNT];
    entries[Blocks::index(2, 0, 0)] = 5;
    let root = chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(section(
            0,
            container(
                vec![
                    NbtTag::Compound(block("minecraft:air")),
                    NbtTag::Compound(block("minecraft:stone")),
                ],
                Some(pack(&entries, 4)),
            ),
        ))],
    );
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(
            err.kind,
            ErrorKind::PaletteIndex {
                index: 5,
                len: 2,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn a_section_outside_any_height_range_keeps_its_light() {
    let fixture = Fixture::new("out_of_range");
    let mut light = vec![0u8; LIGHT_BYTES];
    light[0] = 0x0f;
    let mut s = section(
        120,
        container(vec![NbtTag::Compound(block("minecraft:air"))], None),
    );
    s.put("SkyLight", NbtTag::ByteArray(light.into_boxed_slice()));

    let chunk = read_one(&fixture, ZLIB, &chunk_nbt(0, 0, vec![NbtTag::Compound(s)])).unwrap();
    assert_eq!(chunk.sections[0].y, 120);
    let sky = chunk.sections[0].sky_light.as_ref().unwrap();
    assert_eq!(sky.get(0, 0, 0), 15);
    assert_eq!(sky.get(1, 0, 0), 0);
}

#[test]
fn light_arrays_must_be_2048_bytes() {
    let fixture = Fixture::new("light_length");
    let mut s = section(
        0,
        container(vec![NbtTag::Compound(block("minecraft:air"))], None),
    );
    s.put(
        "BlockLight",
        NbtTag::ByteArray(vec![0u8; 100].into_boxed_slice()),
    );
    let err = read_one(&fixture, ZLIB, &chunk_nbt(0, 0, vec![NbtTag::Compound(s)])).unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::LightLength { found: 100, .. }),
        "{err}"
    );
}

fn chunk_with_block_light(value: NbtTag) -> NbtCompound {
    let mut sky = vec![0u8; LIGHT_BYTES];
    sky[0] = 0x0f;
    let mut first = NbtCompound::new();
    first.put_byte("Y", 0);
    first.put("BlockLight", value);
    first.put("SkyLight", NbtTag::ByteArray(sky.into_boxed_slice()));
    first.put_component(
        "block_states",
        container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
    );
    let second = section(
        1,
        container(vec![NbtTag::Compound(block("minecraft:air"))], None),
    );
    chunk_nbt(
        0,
        0,
        vec![NbtTag::Compound(first), NbtTag::Compound(second)],
    )
}

fn assert_block_light_is_absent(fixture: &Fixture, stored: Vec<(&str, NbtTag)>) {
    for (shape, value) in stored {
        let chunk = read_one(fixture, ZLIB, &chunk_with_block_light(value))
            .unwrap_or_else(|err| panic!("{shape}: {err}"));
        assert_eq!(chunk.sections.len(), 2, "{shape}");
        let first = &chunk.sections[0];
        assert_eq!(first.block_light, None, "{shape}");
        let sky = first
            .sky_light
            .as_ref()
            .unwrap_or_else(|| panic!("{shape}"));
        assert_eq!(sky.get(0, 0, 0), 15, "{shape}");
        assert_eq!(first.block_states, Some(Homogeneous(STONE)), "{shape}");
        assert_eq!(chunk.sections[1].y, 1, "{shape}");
    }
}

#[test]
fn light_that_is_no_collection_reads_as_absent() {
    let fixture = Fixture::new("light_no_collection");
    assert_block_light_is_absent(
        &fixture,
        vec![
            ("a string", NbtTag::String("bright".to_string())),
            ("an int", NbtTag::Int(7)),
            ("a compound", NbtTag::Compound(NbtCompound::new())),
        ],
    );
}

fn air_and_stone() -> Vec<NbtTag> {
    vec![
        NbtTag::Compound(block("minecraft:air")),
        NbtTag::Compound(block("minecraft:stone")),
    ]
}

fn container_holding(palette: Vec<NbtTag>, data: NbtTag) -> NbtCompound {
    let mut c = container(palette, None);
    c.put("data", data);
    c
}

#[test]
fn block_data_in_another_array_or_a_list_reads_one_word_per_element() {
    let fixture = Fixture::new("block_data_by_element");
    let stored = [
        ("a long array", NbtTag::LongArray(vec![1; 256])),
        ("an int array", NbtTag::IntArray(vec![1; 256])),
        (
            "a byte array",
            NbtTag::ByteArray(vec![1u8; 256].into_boxed_slice()),
        ),
        ("a list of ints", NbtTag::List(vec![NbtTag::Int(1); 256])),
        (
            "a list of doubles",
            NbtTag::List(vec![NbtTag::Double(1.9); 256]),
        ),
    ];
    for (shape, value) in stored {
        let states = container_holding(air_and_stone(), value);
        let root = chunk_nbt(0, 0, vec![NbtTag::Compound(section(0, states))]);
        let chunk = read_one(&fixture, ZLIB, &root).unwrap_or_else(|err| panic!("{shape}: {err}"));
        let blocks = chunk.sections[0].block_states.as_ref().unwrap();
        for index in 0..Blocks::ENTRY_COUNT {
            let (x, y, z) = (index & 15, index >> 8, index >> 4 & 15);
            let expected = if x == 0 { STONE } else { AIR };
            assert_eq!(
                blocks.get(x, y, z),
                Some(expected),
                "{shape} at {x},{y},{z}"
            );
        }
    }
}

#[test]
fn biome_data_widens_each_element_as_a_signed_number() {
    let fixture = Fixture::new("biome_data_by_element");
    let stored = [
        ("a long array", NbtTag::LongArray(vec![-2; 64])),
        ("an int array", NbtTag::IntArray(vec![-2; 64])),
        ("a byte array", NbtTag::ByteArray(Box::new([0xfe; 64]))),
        (
            "a list of shorts",
            NbtTag::List(vec![NbtTag::Short(-2); 64]),
        ),
        (
            "a list of doubles",
            NbtTag::List(vec![NbtTag::Double(-2.7); 64]),
        ),
    ];
    for (shape, value) in stored {
        let mut s = section(
            0,
            container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
        );
        let palette = vec![
            NbtTag::String("minecraft:plains".to_string()),
            NbtTag::String("minecraft:desert".to_string()),
        ];
        s.put_component("biomes", container_holding(palette, value));
        let chunk = read_one(&fixture, ZLIB, &chunk_nbt(0, 0, vec![NbtTag::Compound(s)]))
            .unwrap_or_else(|err| panic!("{shape}: {err}"));
        let biomes = chunk.sections[0].biomes.as_ref().unwrap();
        for index in 0..Biomes::ENTRY_COUNT {
            let (x, y, z) = (index & 15, index >> 8, index >> 4 & 15);
            let expected = if index % 64 == 0 { PLAINS } else { DESERT };
            assert_eq!(
                biomes.get(x, y, z),
                Some(expected),
                "{shape} at {x},{y},{z}"
            );
        }
    }
}

#[test]
fn packed_data_that_is_no_list_of_numbers_reads_as_absent() {
    let fixture = Fixture::new("packed_data_malformed");
    let malformed = [
        NbtTag::String("not a long stream".to_string()),
        NbtTag::Int(7),
        NbtTag::Compound(NbtCompound::new()),
        NbtTag::List(vec![NbtTag::String("x".to_string())]),
        NbtTag::List(vec![NbtTag::Long(1), NbtTag::String("x".to_string())]),
    ];
    for value in malformed {
        let needed = container_holding(air_and_stone(), value.clone());
        let root = chunk_nbt(0, 0, vec![NbtTag::Compound(section(0, needed))]);
        let err = read_one(&fixture, ZLIB, &root).unwrap_err();
        assert!(
            matches!(err.kind, ErrorKind::MissingData { bits: 4, .. }),
            "{value:?}: {err}"
        );

        let stone = vec![NbtTag::Compound(block("minecraft:stone"))];
        let unneeded = container_holding(stone, value.clone());
        let root = chunk_nbt(0, 0, vec![NbtTag::Compound(section(1, unneeded))]);
        let chunk =
            read_one(&fixture, ZLIB, &root).unwrap_or_else(|err| panic!("{value:?}: {err}"));
        assert_eq!(chunk.sections[0].y, 1, "{value:?}");
        assert_eq!(
            chunk.sections[0].block_states,
            Some(Homogeneous(STONE)),
            "{value:?}"
        );
    }
}

#[test]
fn a_chunk_one_data_version_off_either_way_is_refused_and_the_current_one_loads() {
    let fixture = Fixture::new("data_version_adjacent");
    let current = VERSION.world_version;
    read_one(
        &fixture,
        ZLIB,
        &chunk_nbt_versioned(0, 0, Vec::new(), current),
    )
    .unwrap();
    for found in [current - 1, current + 1] {
        let err = read_one(
            &fixture,
            ZLIB,
            &chunk_nbt_versioned(0, 0, Vec::new(), found),
        )
        .unwrap_err();
        assert!(
            matches!(
                err.kind,
                ErrorKind::DataVersion { found: f, expected } if f == found && expected == current
            ),
            "{err}"
        );
        assert!(
            err.to_string()
                .ends_with(&format!("DataVersion {found}, expected {current}")),
            "{err}"
        );
    }
}

#[test]
fn an_unknown_key_in_a_section_fails_the_load_by_name() {
    let fixture = Fixture::new("unknown_key");
    let mut section = section(
        0,
        container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
    );
    section.put_int("starlight.skylight_state", 3);
    let root = chunk_nbt(0, 0, vec![NbtTag::Compound(section)]);
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        err.to_string().contains("starlight.skylight_state"),
        "{err}"
    );
}

#[test]
fn a_chunk_older_than_the_version_tag_says_so() {
    let fixture = Fixture::new("no_version");
    let mut root = NbtCompound::new();
    root.put_component("Level", NbtCompound::new());
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(
            err.kind,
            ErrorKind::MissingDataVersion { expected } if expected == VERSION.world_version
        ),
        "{err}"
    );
    assert!(
        err.to_string().ends_with(&format!(
            "no DataVersion, expected {}",
            VERSION.world_version
        )),
        "{err}"
    );
}

#[test]
fn an_older_layout_reports_its_version_not_its_first_odd_field() {
    let fixture = Fixture::new("old_layout");
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", 1343);
    root.put_component("Level", NbtCompound::new());
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(
        matches!(
            err.kind,
            ErrorKind::DataVersion {
                found: 1343,
                expected
            } if expected == VERSION.world_version
        ),
        "{err}"
    );
}

#[test]
fn a_chunk_with_an_unregistered_status_is_a_load_error() {
    let fixture = Fixture::new("unregistered_status");
    let mut root = chunk_nbt(0, 0, Vec::new());
    root.put_string("status", "minecraft:not_a_status".to_string());
    let err = read_one(&fixture, ZLIB, &root).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::Nbt(_)), "{err}");
}

#[test]
fn a_chunk_without_a_status_reads_as_missing() {
    let fixture = Fixture::new("no_status");
    let root = chunk_nbt_without_status(0, 0, Vec::new(), VERSION.world_version);
    let path = fixture.region(0, 0, &single_slot(ZLIB, &root));
    let registry = TestRegistry::default();
    let read = RegionFile::open(&path)
        .unwrap()
        .read_chunk(ColumnPos::new(0, 0), &registry, &registry)
        .unwrap();
    assert!(read.is_none());
}

fn tick_compound(id: &str, x: i32) -> NbtTag {
    let mut tick = NbtCompound::new();
    tick.put_string("i", id.to_string());
    tick.put_int("x", x);
    tick.put_int("y", 2);
    tick.put_int("z", 3);
    tick.put_int("t", 5);
    tick.put_int("p", -1);
    NbtTag::Compound(tick)
}

fn sorted(tag: &NbtTag) -> NbtTag {
    match tag {
        NbtTag::Compound(compound) => NbtTag::Compound(sorted_compound(compound)),
        NbtTag::List(items) => NbtTag::List(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

fn sorted_compound(compound: &NbtCompound) -> NbtCompound {
    let mut entries: Vec<(String, NbtTag)> = compound
        .child_tags
        .iter()
        .map(|(key, value)| (key.clone(), sorted(value)))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    NbtCompound {
        child_tags: entries,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one fixture lists every key of the record"
)]
fn chunk_with_every_key() -> NbtCompound {
    let mut data = vec![0i64; 256];
    data[0] = 1 << 4;
    let mut states = NbtCompound::new();
    states.put_list(
        "palette",
        vec![
            NbtTag::String("minecraft:stone".to_string()),
            NbtTag::Compound(block_with("minecraft:oak_log", "axis", "x")),
        ],
    );
    states.put("data", NbtTag::LongArray(data));
    let mut biomes = NbtCompound::new();
    biomes.put_list(
        "palette",
        vec![NbtTag::String("minecraft:plains".to_string())],
    );
    let mut section = NbtCompound::new();
    section.put_byte("Y", 0);
    section.put_component("block_states", states);
    section.put_component("biomes", biomes.clone());
    section.put_component("noise_biomes", biomes);
    section.put(
        "BlockLight",
        NbtTag::ByteArray(vec![1; LIGHT_BYTES].into_boxed_slice()),
    );
    section.put(
        "SkyLight",
        NbtTag::ByteArray(vec![2; LIGHT_BYTES].into_boxed_slice()),
    );

    let mut root = NbtCompound::new();
    root.put_int("DataVersion", VERSION.world_version);
    root.put_int("xPos", 0);
    root.put_int("zPos", 0);
    root.put_int("yPos", -4);
    root.put_string("status", "minecraft:noise_biomes".to_string());
    root.put_long("LastUpdate", 1757);
    root.put_long("InhabitedTime", 42);
    root.put_bool("isLightOn", true);
    root.put_list("sections", vec![NbtTag::Compound(section)]);
    let mut block_entity = block("minecraft:chest");
    block_entity.put_int("x", 1);
    block_entity.put_int("y", 2);
    block_entity.put_int("z", 3);
    block_entity.put_string("keeps", "this".to_string());
    root.put_list("block_entities", vec![NbtTag::Compound(block_entity)]);
    root.put_list("entities", Vec::new());
    let mut heightmaps = NbtCompound::new();
    for name in [
        "WORLD_SURFACE_WG",
        "WORLD_SURFACE",
        "OCEAN_FLOOR_WG",
        "OCEAN_FLOOR",
        "MOTION_BLOCKING",
        "MOTION_BLOCKING_NO_LEAVES",
    ] {
        heightmaps.put(name, NbtTag::LongArray(vec![7, 8, 9]));
    }
    root.put_component("Heightmaps", heightmaps);
    root.put_list("block_ticks", vec![tick_compound("minecraft:stone", 1)]);
    root.put_list("fluid_ticks", vec![tick_compound("minecraft:water", 2)]);
    root.put_list(
        "PostProcessing",
        vec![
            NbtTag::List(vec![NbtTag::Short(17)]),
            NbtTag::List(Vec::new()),
        ],
    );
    let mut piece = NbtCompound::new();
    piece.put_string("id", "minecraft:btp".to_string());
    piece.put("BB", NbtTag::IntArray(vec![0, 1, 2, 3, 4, 5]));
    piece.put_int("O", -1);
    piece.put_int("GD", 0);
    let mut start = NbtCompound::new();
    start.put_int("ChunkX", 0);
    start.put_int("ChunkZ", 0);
    start.put_int("references", 2);
    start.put_list("Children", vec![NbtTag::Compound(piece)]);
    let mut starts = NbtCompound::new();
    starts.put_component("minecraft:buried_treasure", start);
    let mut references = NbtCompound::new();
    references.put("minecraft:mineshaft", NbtTag::LongArray(vec![1]));
    let mut structures = NbtCompound::new();
    structures.put_component("starts", starts);
    structures.put_component("References", references);
    root.put_component("structures", structures);
    let mut upgrade = NbtCompound::new();
    let mut indices = NbtCompound::new();
    indices.put("0", NbtTag::IntArray(vec![1, 2]));
    upgrade.put_component("Indices", indices);
    upgrade.put_byte("Sides", 3);
    upgrade.put_list(
        "neighbor_block_ticks",
        vec![tick_compound("minecraft:stone", 4)],
    );
    upgrade.put_list(
        "neighbor_fluid_ticks",
        vec![tick_compound("minecraft:water", 5)],
    );
    root.put_component("UpgradeData", upgrade);
    let mut blending = NbtCompound::new();
    blending.put_int("min_section", -4);
    blending.put_int("max_section", 20);
    blending.put_list(
        "heights",
        (0..16).map(|i| NbtTag::Float(i as f32)).collect(),
    );
    root.put_component("blending_data", blending);
    root.put_component("retrogen", {
        let mut record = retrogen_record("minecraft:full", &["minecraft:biomes"]);
        record.put_bool("has_below_zero_retrogen", true);
        record.put("missing_bedrock", NbtTag::LongArray(vec![5, 0, 9]));
        record
    });
    root
}

#[test]
fn a_column_record_with_every_key_loads_and_writes_the_same_compound() {
    let root = chunk_with_every_key();
    let (blocks, biomes) = (crate::PaletteNames::new(), crate::PaletteNames::new());
    let chunk = crate::parse_chunk(&nbt_bytes(&root), &blocks, &biomes).unwrap();
    assert!(chunk.decode_report.is_clean());
    let written = crate::write_chunk(&chunk, -4, &blocks, &biomes).unwrap();
    let written = write::root(&written);
    assert_eq!(sorted_compound(&written), sorted_compound(&root));
}

fn parse_error(root: &NbtCompound) -> String {
    let (blocks, biomes) = (crate::PaletteNames::new(), crate::PaletteNames::new());
    crate::parse_chunk(&nbt_bytes(root), &blocks, &biomes)
        .unwrap_err()
        .to_string()
}

fn edit_compound(root: &mut NbtCompound, key: &str, edit: impl FnOnce(&mut NbtCompound)) {
    let mut inner = root.get_compound(key).unwrap().clone();
    edit(&mut inner);
    root.put_component(key, inner);
}

#[test]
fn an_unknown_key_in_a_column_record_fails_the_load_by_name() {
    let mut cases = vec![("root", {
        let mut root = chunk_with_every_key();
        root.put_int("mcrs_unknown_key", 1);
        root
    })];
    for key in [
        "Heightmaps",
        "UpgradeData",
        "blending_data",
        "retrogen",
        "structures",
    ] {
        let mut root = chunk_with_every_key();
        edit_compound(&mut root, key, |inner| inner.put_int("mcrs_unknown_key", 1));
        cases.push((key, root));
    }
    for (what, root) in cases {
        let error = parse_error(&root);
        assert!(error.contains("mcrs_unknown_key"), "{what}: {error}");
    }
}

fn with_piece(edit: impl FnOnce(&mut NbtCompound)) -> NbtCompound {
    let mut root = chunk_with_every_key();
    edit_compound(&mut root, "structures", |structures| {
        edit_compound(structures, "starts", |starts| {
            edit_compound(starts, "minecraft:buried_treasure", |start| {
                let mut piece = start.get_list("Children").unwrap()[0]
                    .extract_compound()
                    .unwrap()
                    .clone();
                edit(&mut piece);
                start.put_list("Children", vec![NbtTag::Compound(piece)]);
            });
        });
    });
    root
}

#[test]
fn an_unknown_piece_id_or_an_unlisted_piece_key_fails_the_load_by_name() {
    let error = parse_error(&with_piece(|piece| piece.put_int("mcrs_unknown_key", 1)));
    assert!(error.contains("mcrs_unknown_key"), "{error}");
    let error = parse_error(&with_piece(|piece| {
        piece.put_string("id", "minecraft:no_such_piece".to_string());
    }));
    assert!(error.contains("no_such_piece"), "{error}");
}

fn fluid_tick(id: &str, x: i32, z: NbtTag) -> NbtTag {
    let mut tick = NbtCompound::new();
    tick.put_string("i", id.to_string());
    tick.put("x", NbtTag::Int(x));
    tick.put("y", NbtTag::Int(2));
    tick.put("z", z);
    tick.put("t", NbtTag::Int(5));
    tick.put("p", NbtTag::Int(-1));
    NbtTag::Compound(tick)
}

fn edited_tick(z: i32, edit: impl FnOnce(&mut NbtCompound)) -> NbtTag {
    let mut tick = NbtCompound::new();
    tick.put_string("i", "minecraft:water".to_owned());
    for (key, value) in [("x", 1), ("y", 2), ("z", z), ("t", 5), ("p", -1)] {
        tick.put(key, NbtTag::Int(value));
    }
    edit(&mut tick);
    NbtTag::Compound(tick)
}

fn read_ticks(list: &str, ticks: Vec<NbtTag>) -> Result<crate::Chunk, String> {
    let mut root = chunk_nbt(0, 0, Vec::new());
    root.put_list(list, ticks);
    let (blocks, biomes) = (crate::PaletteNames::new(), crate::PaletteNames::new());
    crate::parse_chunk(&nbt_bytes(&root), &blocks, &biomes).map_err(|error| error.to_string())
}

#[test]
fn a_scheduled_tick_that_does_not_load_fails_the_column() {
    let extra_key = edited_tick(3, |tick| tick.put_int("extra", 1));
    let no_priority = edited_tick(3, |tick| tick.child_tags.retain(|(key, _)| key != "p"));
    let bad = [
        (
            "an unknown fluid",
            fluid_tick("minecraft:flowing_water", 1, NbtTag::Int(3)),
        ),
        (
            "a key of the wrong type",
            fluid_tick("minecraft:water", 1, NbtTag::String("4".into())),
        ),
        ("an entry that is no compound", NbtTag::Int(7)),
        ("an unlisted key", extra_key),
        ("a missing key", no_priority),
    ];
    for (what, entry) in bad {
        let kept = fluid_tick("minecraft:lava", 17, NbtTag::Int(4));
        assert!(
            read_ticks("fluid_ticks", vec![kept, entry]).is_err(),
            "{what} loaded"
        );
    }
    let unknown_block = fluid_tick("minecraft:no_such_block", 1, NbtTag::Int(3));
    assert!(read_ticks("block_ticks", vec![unknown_block]).is_err());
    assert!(read_ticks("fluid_ticks", vec![NbtTag::Int(7)]).is_err());
}

#[test]
fn a_tick_priority_outside_the_range_reads_as_the_nearest_end() {
    let tick = |priority| edited_tick(4, |tick| tick.put("p", NbtTag::Int(priority)));
    let chunk = read_ticks("fluid_ticks", vec![tick(9), tick(-9), tick(2)]).unwrap();
    let priorities: Vec<i32> = chunk.fluid_ticks.iter().map(|tick| tick.priority).collect();
    assert_eq!(priorities, [3, -3, 2]);
}

#[test]
fn a_start_with_only_its_pieces_reads_zero_counts_and_writes_every_key() {
    let mut root = chunk_nbt(3, -2, Vec::new());
    let mut start = NbtCompound::new();
    start.put_list("Children", vec![structure_piece("minecraft:btp")]);
    let mut starts = NbtCompound::new();
    starts.put_component("minecraft:shipwreck", start);
    let mut structures = NbtCompound::new();
    structures.put_component("starts", starts);
    root.put_component("structures", structures);
    let (blocks, biomes) = (crate::PaletteNames::new(), crate::PaletteNames::new());
    let chunk = crate::parse_chunk(&nbt_bytes(&root), &blocks, &biomes).unwrap();
    let kept = chunk.structures.starts.values().next().unwrap();
    assert_eq!(kept.references, 0);

    let written = crate::write_chunk(&chunk, -4, &blocks, &biomes).unwrap();
    let saved: NbtCompound =
        mcrs_minecraft_nbt::from_bytes(std::io::Cursor::new(&written[..])).unwrap();
    let start = saved
        .get_compound("structures")
        .and_then(|structures| structures.get_compound("starts"))
        .and_then(|starts| starts.get_compound("minecraft:shipwreck"))
        .unwrap();
    assert_eq!(start.get("ChunkX"), Some(&NbtTag::Int(3)));
    assert_eq!(start.get("ChunkZ"), Some(&NbtTag::Int(-2)));
    assert_eq!(start.get("references"), Some(&NbtTag::Int(0)));
    assert_eq!(start.get_list("Children").map(<[_]>::len), Some(1));
}

fn structure_start(chunk: ColumnPos, children: Option<Vec<NbtTag>>) -> NbtTag {
    let mut start = NbtCompound::new();
    start.put_int("ChunkX", chunk.x);
    start.put_int("ChunkZ", chunk.z);
    start.put_int("references", 3);
    if let Some(children) = children {
        start.put_list("Children", children);
    }
    NbtTag::Compound(start)
}

fn structure_piece(id: &str) -> NbtTag {
    let mut piece = NbtCompound::new();
    piece.put_string("id", id.to_string());
    piece.put("BB", NbtTag::IntArray(vec![0, 1, 2, 3, 4, 5]));
    piece.put_int("O", -1);
    piece.put_int("GD", 1);
    NbtTag::Compound(piece)
}

fn packed_chunk(x: i32, z: i32) -> i64 {
    (i64::from(x) & 0xFFFF_FFFF) | (i64::from(z) << 32)
}

struct StructureCase {
    what: &'static str,
    starts: Vec<(&'static str, NbtTag)>,
    references: Vec<(&'static str, NbtTag)>,
    kept_starts: &'static [&'static str],
    kept_references: &'static [(&'static str, &'static [(i32, i32)])],
    dropped: Vec<crate::DroppedStructure>,
    written_as_read: bool,
}

const STRUCTURE_CHUNK: ColumnPos = ColumnPos::new(2, -3);

fn structure_cases() -> [StructureCase; 4] {
    use crate::DroppedStructure;
    use StructureCase as Case;

    let pos = STRUCTURE_CHUNK;
    let rl = |id: &str| ResourceLocationBuf::read(id).unwrap();
    let piece = || Some(vec![structure_piece("minecraft:btp")]);
    let mut unreadable = NbtCompound::new();
    unreadable.put_string("id", "minecraft:btp".to_string());
    let unreadable = NbtTag::Compound(unreadable);
    [
        Case {
            what: "a start and a reference the game wrote",
            starts: vec![("minecraft:shipwreck", structure_start(pos, piece()))],
            references: vec![(
                "minecraft:shipwreck",
                NbtTag::LongArray(vec![packed_chunk(-6, 5), packed_chunk(2, -3)]),
            )],
            kept_starts: &["minecraft:shipwreck"],
            kept_references: &[("minecraft:shipwreck", &[(-6, 5), (2, -3)])],
            dropped: Vec::new(),
            written_as_read: true,
        },
        Case {
            what: "starts with no pieces",
            starts: vec![
                ("minecraft:igloo", structure_start(pos, Some(Vec::new()))),
                ("minecraft:mineshaft", structure_start(pos, None)),
            ],
            references: Vec::new(),
            kept_starts: &[],
            kept_references: &[],
            dropped: ["minecraft:igloo", "minecraft:mineshaft"]
                .map(|id| DroppedStructure::StartWithoutPieces(rl(id)))
                .into(),
            written_as_read: false,
        },
        Case {
            what: "odd keys",
            starts: vec![
                ("Not An Id", structure_start(pos, Some(vec![unreadable]))),
                ("mymod:tower", structure_start(pos, piece())),
                ("desert_pyramid", structure_start(pos, piece())),
            ],
            references: vec![
                ("Not An Id", NbtTag::LongArray(vec![packed_chunk(2, -3)])),
                ("minecraft:jungle_pyramid", NbtTag::LongArray(Vec::new())),
            ],
            kept_starts: &["minecraft:desert_pyramid", "mymod:tower"],
            kept_references: &[],
            dropped: vec![
                DroppedStructure::StartId("Not An Id".into()),
                DroppedStructure::ReferenceId("Not An Id".into()),
            ],
            written_as_read: false,
        },
        Case {
            what: "a reference from more than eight chunks away",
            starts: Vec::new(),
            references: vec![(
                "minecraft:ocean_ruin_cold",
                NbtTag::LongArray(vec![packed_chunk(11, -3), packed_chunk(10, 5)]),
            )],
            kept_starts: &[],
            kept_references: &[("minecraft:ocean_ruin_cold", &[(10, 5)])],
            dropped: vec![DroppedStructure::FarReference {
                structure: rl("minecraft:ocean_ruin_cold"),
                chunk: ColumnPos::new(11, -3),
            }],
            written_as_read: false,
        },
    ]
}

#[test]
fn structure_starts_load_keyed_by_structure_and_write_back_unchanged() {
    let pos = STRUCTURE_CHUNK;
    for case in structure_cases() {
        let what = case.what;
        let mut structures = NbtCompound::new();
        structures.put_component(
            "starts",
            case.starts
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        );
        structures.put_component(
            "References",
            case.references
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        );
        let mut root = chunk_nbt(pos.x, pos.z, Vec::new());
        root.put_component("structures", structures.clone());
        let (blocks, biomes) = (crate::PaletteNames::new(), crate::PaletteNames::new());
        let chunk = crate::parse_chunk(&nbt_bytes(&root), &blocks, &biomes).unwrap();

        let starts: Vec<&str> = chunk
            .structures
            .starts
            .keys()
            .map(|id| id.as_str())
            .collect();
        assert_eq!(starts, case.kept_starts, "{what}");
        for start in chunk.structures.starts.values() {
            assert_eq!((start.references, start.pieces.len()), (3, 1), "{what}");
        }
        let references: Vec<(&str, Vec<(i32, i32)>)> = chunk
            .structures
            .references
            .iter()
            .map(|(id, chunks)| (id.as_str(), chunks.iter().map(|c| (c.x, c.z)).collect()))
            .collect();
        let expected: Vec<(&str, Vec<(i32, i32)>)> = case
            .kept_references
            .iter()
            .map(|&(id, chunks)| (id, chunks.to_vec()))
            .collect();
        assert_eq!(references, expected, "{what}");
        assert_eq!(
            chunk.decode_report.dropped_structures, case.dropped,
            "{what}"
        );

        let written = crate::write_chunk(&chunk, -4, &blocks, &biomes).unwrap();
        if case.written_as_read {
            assert_eq!(
                write::root(&written).get("structures"),
                Some(&NbtTag::Compound(structures)),
                "{what}"
            );
        }
        let read = crate::parse_chunk(&written, &blocks, &biomes).unwrap();
        assert_eq!(read.structures, chunk.structures, "{what}");
        assert!(read.decode_report.is_clean(), "{what}");
    }
}

fn retrogen_error(name: &str, record: NbtCompound) -> String {
    let fixture = Fixture::new(name);
    let err = read_one(
        &fixture,
        ZLIB,
        &chunk_with_retrogen("minecraft:terrain", record),
    )
    .unwrap_err();
    assert!(matches!(err.kind, ErrorKind::Nbt(_)), "{err}");
    err.to_string()
}

#[test]
fn an_unregistered_status_in_retrogen_is_a_load_error() {
    retrogen_error(
        "retrogen_unregistered_target",
        retrogen_record("minecraft:not_a_status", &[]),
    );
    retrogen_error(
        "retrogen_unregistered_rerun",
        retrogen_record("minecraft:full", &["minecraft:not_a_status"]),
    );
}

#[test]
fn a_malformed_missing_bedrock_reads_as_absent() {
    let fixture = Fixture::new("malformed_bedrock");
    let malformed = [
        NbtTag::String("not a bit set".to_string()),
        NbtTag::Int(7),
        NbtTag::Compound(NbtCompound::new()),
        NbtTag::List(vec![NbtTag::String("x".to_string())]),
        NbtTag::List(vec![NbtTag::Long(1), NbtTag::String("x".to_string())]),
    ];
    for value in malformed {
        let mut record = retrogen_record("minecraft:full", &["minecraft:biomes"]);
        record.put_bool("has_below_zero_retrogen", true);
        record.put("missing_bedrock", value.clone());
        let chunk = read_one(
            &fixture,
            ZLIB,
            &chunk_with_retrogen("minecraft:terrain", record),
        )
        .unwrap_or_else(|err| panic!("{value:?}: {err}"));
        let retrogen = chunk.retrogen.unwrap();
        assert!(retrogen.missing_bedrock.is_empty(), "{value:?}");
        assert!(retrogen.has_below_zero_retrogen, "{value:?}");
        assert_eq!(retrogen.statuses_to_rerun, vec![ChunkStatus::Biomes]);
    }
}

#[test]
fn missing_bedrock_reads_an_array_or_a_list_of_numbers_element_by_element() {
    let fixture = Fixture::new("bedrock_by_element");
    let stored = [
        (NbtTag::IntArray(vec![1, 2]), vec![1, 2]),
        (NbtTag::IntArray(vec![1, 2, 3]), vec![1, 2, 3]),
        (NbtTag::IntArray(vec![-1, 4]), vec![-1, 4]),
        (NbtTag::ByteArray(Box::new([1; 8])), vec![1; 8]),
        (NbtTag::ByteArray(Box::new([0xff, 2])), vec![-1, 2]),
        (NbtTag::LongArray(vec![i64::MIN, 9]), vec![i64::MIN, 9]),
        (
            NbtTag::List(vec![NbtTag::Int(1), NbtTag::Int(2)]),
            vec![1, 2],
        ),
        (
            NbtTag::List(vec![NbtTag::Long(6), NbtTag::Short(-7)]),
            vec![6, -7],
        ),
        (NbtTag::List(vec![NbtTag::Double(5.0)]), vec![5]),
        (
            NbtTag::List(vec![NbtTag::Double(-2.7), NbtTag::Float(3.9)]),
            vec![-2, 3],
        ),
    ];
    for (value, words) in stored {
        let mut record = retrogen_record("minecraft:full", &["minecraft:biomes"]);
        record.put("missing_bedrock", value.clone());
        let chunk = read_one(
            &fixture,
            ZLIB,
            &chunk_with_retrogen("minecraft:terrain", record),
        )
        .unwrap_or_else(|err| panic!("{value:?}: {err}"));
        assert_eq!(chunk.retrogen.unwrap().missing_bedrock, words, "{value:?}");
    }
}

#[test]
fn a_bad_file_name_is_rejected_before_any_bytes_are_read() {
    let err = RegionFile::open(Path::new("/nowhere/region.mca")).unwrap_err();
    assert!(matches!(err.kind, ErrorKind::FileName), "{err}");
}

#[test]
fn a_sector_past_the_end_of_the_file_is_an_error() {
    let fixture = Fixture::new("sector_out_of_bounds");
    let path = fixture.region(0, 0, &single_slot(NONE, &chunk_nbt(0, 0, Vec::new())));
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[..4].copy_from_slice(&(900i32 << 8 | 1).to_be_bytes());
    std::fs::write(&path, bytes).unwrap();
    let err = RegionFile::open(&path)
        .unwrap()
        .read_chunk(
            ColumnPos::new(0, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::SectorOutOfBounds { sector: 900, .. }),
        "{err}"
    );
}

#[test]
fn a_record_of_no_sectors_is_a_damaged_slot() {
    let fixture = Fixture::new("empty_record");
    let path = fixture.region(0, 0, &single_slot(NONE, &chunk_nbt(0, 0, Vec::new())));
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[..4].copy_from_slice(&(2i32 << 8).to_be_bytes());
    std::fs::write(&path, bytes).unwrap();
    let region = RegionFile::open(&path).unwrap();
    assert!(region.has_damaged_slot());
    let err = region
        .read_chunk(
            ColumnPos::new(0, 0),
            &TestRegistry::default(),
            &TestRegistry::default(),
        )
        .unwrap_err();
    assert!(matches!(err.kind, ErrorKind::NoSectors { .. }), "{err}");
}

#[test]
fn the_index_formulas_match_the_reference() {
    assert_eq!(Blocks::index(0, 0, 0), 0);
    assert_eq!(Blocks::index(1, 0, 0), 1);
    assert_eq!(Blocks::index(0, 0, 1), 16);
    assert_eq!(Blocks::index(0, 1, 0), 256);
    assert_eq!(Blocks::index(15, 15, 15), 4095);
    assert_eq!(Blocks::ENTRY_COUNT, 4096);

    assert_eq!(Biomes::index(1, 0, 0), 1);
    assert_eq!(Biomes::index(0, 0, 1), 16);
    assert_eq!(Biomes::index(0, 1, 0), 256);
    assert_eq!(Biomes::index(15, 15, 15), 4095);
    assert_eq!(Biomes::ENTRY_COUNT, 4096);

    assert_eq!(NoiseBiomes::index(1, 0, 0), 1);
    assert_eq!(NoiseBiomes::index(0, 0, 1), 4);
    assert_eq!(NoiseBiomes::index(0, 1, 0), 16);
    assert_eq!(NoiseBiomes::index(3, 3, 3), 63);
    assert_eq!(NoiseBiomes::ENTRY_COUNT, 64);
}

#[test]
fn a_section_reads_its_noise_biomes_at_the_quart_size() {
    let fixture = Fixture::new("noise_biomes_read");
    let mut entries = vec![0u16; NoiseBiomes::ENTRY_COUNT];
    entries[NoiseBiomes::index(0, 0, 0)] = 1;
    entries[NoiseBiomes::index(3, 3, 3)] = 1;
    entries[NoiseBiomes::index(1, 2, 3)] = 1;
    let section = section_with_noise_biomes(0, quart_biomes(&entries));
    let chunk = read_one(
        &fixture,
        ZLIB,
        &chunk_at("minecraft:terrain", vec![NbtTag::Compound(section)]),
    )
    .unwrap();
    let noise = chunk.sections[0].noise_biomes.as_ref().unwrap();
    assert_eq!(noise.get(0, 0, 0), Some(DESERT));
    assert_eq!(noise.get(3, 3, 3), Some(DESERT));
    assert_eq!(noise.get(1, 2, 3), Some(DESERT));
    assert_eq!(noise.get(2, 0, 0), Some(PLAINS));
    assert_eq!(noise.get(1, 2, 2), Some(PLAINS));
    assert!(chunk.sections[0].biomes.is_none());
}

#[test]
fn a_full_chunk_keeps_no_noise_biomes() {
    let fixture = Fixture::new("noise_biomes_full");
    let section = section_with_noise_biomes(0, quart_biomes(&[0; NoiseBiomes::ENTRY_COUNT]));
    let chunk = read_one(
        &fixture,
        ZLIB,
        &chunk_at("minecraft:full", vec![NbtTag::Compound(section)]),
    )
    .unwrap();
    assert!(chunk.sections[0].noise_biomes.is_none());
}

#[test]
fn a_malformed_noise_biomes_container_is_a_load_error() {
    let fixture = Fixture::new("noise_biomes_malformed");
    let short = container(
        vec![
            NbtTag::String("minecraft:plains".to_string()),
            NbtTag::String("minecraft:desert".to_string()),
        ],
        Some(vec![0, 0]),
    );
    for status in ["minecraft:terrain", "minecraft:full"] {
        let section = section_with_noise_biomes(0, short.clone());
        let err = read_one(
            &fixture,
            ZLIB,
            &chunk_at(status, vec![NbtTag::Compound(section)]),
        )
        .unwrap_err();
        assert!(
            matches!(
                err.kind,
                ErrorKind::DataLength {
                    field: "noise_biomes",
                    found: 2,
                    expected: 1,
                    bits: 1,
                    ..
                }
            ),
            "{status}: {err}"
        );
    }
}

pub(crate) mod write {
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::path::Path;

    use mcrs_minecraft_chunk::PalettedContainer;
    use mcrs_minecraft_nbt::deserializer::NbtReadHelper;
    use mcrs_voxel::BlockPos;

    use super::*;
    use crate::fixture::{self, region_chunks};
    use crate::{Chunk, PaletteId, PaletteNames, SynchronousWrites, write_chunk};

    pub(crate) struct Named {
        pub(crate) chunk: Chunk,
        pub(crate) blocks: PaletteNames<VoxelId>,
        pub(crate) biomes: PaletteNames<u8>,
    }

    fn read_named(region: &RegionFile, pos: ColumnPos) -> Named {
        let (blocks, biomes) = (PaletteNames::new(), PaletteNames::new());
        let chunk = region
            .read_chunk(pos, &blocks, &biomes)
            .unwrap()
            .unwrap()
            .chunk;
        Named {
            chunk,
            blocks,
            biomes,
        }
    }

    fn fixture_region(fixture: &Fixture, chunks: usize) -> RegionFile {
        let slots: Vec<_> = region_chunks()
            .take(chunks)
            .enumerate()
            .map(|(i, nbt)| {
                let version = [GZIP, ZLIB, NONE, LZ4][i % 4];
                (
                    i as i32 % 32,
                    i as i32 / 32,
                    version,
                    compress(version, &nbt),
                )
            })
            .collect();
        RegionFile::open(fixture.region(0, 0, &slots)).unwrap()
    }

    pub(crate) fn root(nbt: &[u8]) -> NbtCompound {
        mcrs_minecraft_nbt::Nbt::read(&mut NbtReadHelper::new(Cursor::new(nbt)))
            .unwrap()
            .root_tag
    }

    fn translation<V: PaletteId>(from: &PaletteNames<V>, into: &PaletteNames<V>) -> Vec<V> {
        (0..from.len())
            .map(|index| {
                let (name, properties) = from.entry(V::from_index(index).unwrap()).unwrap();
                let properties = properties.iter().map(|(k, v)| (k.as_str(), v.as_str()));
                into.intern(&name, properties).unwrap()
            })
            .collect()
    }

    fn cells<V: Copy + Eq + std::hash::Hash + Default, const DIM: usize>(
        container: &PalettedContainer<V, DIM>,
    ) -> Vec<V> {
        match container {
            PalettedContainer::Homogeneous(value) => vec![*value; DIM * DIM * DIM],
            PalettedContainer::Heterogeneous(data) => {
                data.cube.as_flattened().as_flattened().to_vec()
            }
        }
    }

    fn biome_cells_of(
        container: &Option<PalettedContainer<u8, { NoiseBiomes::SIZE }>>,
        table: Option<&[u8]>,
    ) -> Option<Vec<u8>> {
        container.as_ref().map(|c| {
            cells(c)
                .into_iter()
                .map(|v| table.map_or(v, |t| t[v.index()]))
                .collect()
        })
    }

    pub(crate) fn assert_same_chunk(read: &Named, original: &Named, what: &str) {
        let blocks = translation(&read.blocks, &original.blocks);
        let biomes = translation(&read.biomes, &original.biomes);
        let (a, b) = (&read.chunk, &original.chunk);
        assert_eq!(
            (a.pos, &a.status, a.is_light_on),
            (b.pos, &b.status, b.is_light_on),
            "{what}"
        );
        assert_eq!(
            (
                a.inhabited_time,
                a.last_update,
                &a.heightmaps,
                &a.block_entities,
                &a.retrogen,
                &a.structures
            ),
            (
                b.inhabited_time,
                b.last_update,
                &b.heightmaps,
                &b.block_entities,
                &b.retrogen,
                &b.structures
            ),
            "{what}"
        );
        assert_eq!(a.sections.len(), b.sections.len(), "{what}");
        for (sa, sb) in a.sections.iter().zip(&b.sections) {
            assert_eq!(sa.y, sb.y, "{what}");
            let block_cells = |s: &crate::Section, table: Option<&[VoxelId]>| {
                s.block_states.as_ref().map(|c| {
                    cells(c)
                        .into_iter()
                        .map(|v| table.map_or(v, |t| t[v.index()]))
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(
                block_cells(sa, Some(&blocks)),
                block_cells(sb, None),
                "{what}, section {}",
                sa.y
            );
            let biome_cells = |s: &crate::Section, table: Option<&[u8]>| {
                s.biomes.as_ref().map(|c| {
                    cells(c)
                        .into_iter()
                        .map(|v| table.map_or(v, |t| t[v.index()]))
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(
                biome_cells(sa, Some(&biomes)),
                biome_cells(sb, None),
                "{what}, section {}",
                sa.y
            );
            assert_eq!(
                biome_cells_of(&sa.noise_biomes, Some(&biomes)),
                biome_cells_of(&sb.noise_biomes, None),
                "{what}, section {}, noise biomes",
                sa.y
            );
            assert_eq!(sa.block_light, sb.block_light, "{what}, section {}", sa.y);
            assert_eq!(sa.sky_light, sb.sky_light, "{what}, section {}", sa.y);
        }
    }

    fn records(bytes: &[u8]) -> HashMap<usize, (&[u8], i32)> {
        (0..1024)
            .filter_map(|slot| {
                let entry = u32::from_be_bytes(bytes[slot * 4..slot * 4 + 4].try_into().unwrap());
                let (sector, count) = ((entry >> 8) as usize, (entry & 0xff) as usize);
                let at = SECTOR_BYTES + slot * 4;
                let timestamp = i32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
                (entry != 0).then(|| {
                    let span = &bytes[sector * SECTOR_BYTES..(sector + count) * SECTOR_BYTES];
                    (slot, (span, timestamp))
                })
            })
            .collect()
    }

    fn rewrite(
        region: &mut RegionFile,
        replaced: &[(ColumnPos, Vec<u8>)],
        dir: &Path,
    ) -> RegionFile {
        let out = dir.join(region.path().file_name().unwrap());
        std::fs::copy(region.path(), &out).unwrap();
        let mut copy = RegionFile::open(&out).unwrap();
        for (pos, nbt) in replaced {
            copy.write_record(*pos, &deflated(nbt), SynchronousWrites::Off)
                .unwrap();
        }
        RegionFile::open(out).unwrap()
    }

    #[test]
    fn a_region_read_and_written_back_reads_equal() {
        reads_equal_after_a_round_trip("write", 8);
    }

    mod exhaustive {
        #[test]
        fn a_region_read_and_written_back_reads_equal() {
            super::reads_equal_after_a_round_trip("write_all", super::fixture::CHUNKS);
        }
    }

    fn reads_equal_after_a_round_trip(name: &str, chunks: usize) {
        let src = Fixture::new(&format!("{name}_src"));
        let dst = Fixture::new(&format!("{name}_dst"));
        let mut region = fixture_region(&src, chunks);
        let originals: Vec<(ColumnPos, Named)> = region
            .present()
            .map(|pos| (pos, read_named(&region, pos)))
            .collect();
        assert_eq!(originals.len(), chunks);
        let replaced: Vec<(ColumnPos, Vec<u8>)> = originals
            .iter()
            .map(|(pos, n)| {
                (
                    *pos,
                    write_chunk(&n.chunk, -4, &n.blocks, &n.biomes).unwrap(),
                )
            })
            .collect();

        let mut arrays = 0;
        for (pos, nbt) in &replaced {
            let root = root(nbt);
            for section in root.get_list("sections").unwrap() {
                let NbtTag::Compound(section) = section else {
                    panic!("chunk {pos:?}: a section is not a compound");
                };
                for field in ["block_states", "biomes"] {
                    let container = section.get_compound(field).unwrap();
                    if let Some(data) = container.get("data") {
                        assert!(
                            matches!(data, NbtTag::LongArray(_)),
                            "{field} data: {data:?}"
                        );
                        arrays += 1;
                    }
                }
                for field in ["BlockLight", "SkyLight"] {
                    if let Some(light) = section.get(field) {
                        assert!(matches!(light, NbtTag::ByteArray(_)), "{field}: {light:?}");
                        arrays += 1;
                    }
                }
            }
        }
        assert!(arrays > 0, "no packed data or light was written");

        let written = rewrite(&mut region, &replaced, &dst.dir);
        for (pos, original) in &originals {
            let entries_before = (original.blocks.len(), original.biomes.len());
            let read = read_named(&written, *pos);
            assert_same_chunk(&read, original, &format!("chunk {pos:?}"));
            assert_eq!(
                (original.blocks.len(), original.biomes.len()),
                entries_before,
                "chunk {pos:?}: a written palette entry differs in text from every original one"
            );
        }
    }

    fn written_retrogen(record: NbtCompound, dir: &Fixture, name: &str) -> NbtCompound {
        let src = Fixture::new(name);
        let mut region = RegionFile::open(src.region(
            0,
            0,
            &single_slot(ZLIB, &chunk_with_retrogen("minecraft:terrain", record)),
        ))
        .unwrap();
        let pos = ColumnPos::new(0, 0);
        let original = read_named(&region, pos);
        let nbt = write_chunk(&original.chunk, -4, &original.blocks, &original.biomes).unwrap();
        let read = read_named(&rewrite(&mut region, &[(pos, nbt.clone())], &dir.dir), pos);
        assert_same_chunk(&read, &original, name);
        root(&nbt).get_compound("retrogen").unwrap().clone()
    }

    #[test]
    fn an_empty_missing_bedrock_is_not_written() {
        let dst = Fixture::new("retrogen_empty_dst");
        let mut record = retrogen_record("minecraft:full", &["minecraft:biomes"]);
        record.put("missing_bedrock", NbtTag::LongArray(Vec::new()));
        let written = written_retrogen(record, &dst, "retrogen_empty_src");
        assert!(written.get("missing_bedrock").is_none());

        let mut record = retrogen_record("minecraft:full", &["minecraft:biomes"]);
        record.put("missing_bedrock", NbtTag::LongArray(vec![3, 0, 0]));
        let written = written_retrogen(record, &dst, "retrogen_zero_words_src");
        assert_eq!(
            written.get("missing_bedrock"),
            Some(&NbtTag::LongArray(vec![3]))
        );
    }

    #[test]
    fn noise_biomes_are_written_back_only_when_held() {
        let (src, dst) = (Fixture::new("noise_src"), Fixture::new("noise_dst"));
        let mut entries = vec![0u16; NoiseBiomes::ENTRY_COUNT];
        entries[NoiseBiomes::index(2, 1, 3)] = 1;
        let held = section_with_noise_biomes(0, quart_biomes(&entries));
        let bare = section(
            1,
            container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
        );
        let root_in = chunk_at(
            "minecraft:terrain",
            vec![NbtTag::Compound(held), NbtTag::Compound(bare)],
        );
        let mut region = RegionFile::open(src.region(0, 0, &single_slot(ZLIB, &root_in))).unwrap();
        let pos = ColumnPos::new(0, 0);
        let original = read_named(&region, pos);
        assert!(original.chunk.sections[0].noise_biomes.is_some());
        assert!(original.chunk.sections[1].noise_biomes.is_none());

        let nbt = write_chunk(&original.chunk, -4, &original.blocks, &original.biomes).unwrap();
        let written = root(&nbt);
        let sections = written.get_list("sections").unwrap();
        let has_key = |index: usize| {
            let NbtTag::Compound(section) = &sections[index] else {
                panic!("a section is not a compound");
            };
            section.get("noise_biomes").is_some()
        };
        assert!(has_key(0));
        assert!(!has_key(1));

        let read = read_named(&rewrite(&mut region, &[(pos, nbt)], &dst.dir), pos);
        assert_same_chunk(&read, &original, "noise biomes");
    }

    #[test]
    fn a_block_set_by_name_reads_back() {
        let (src, dst) = (Fixture::new("set_block_src"), Fixture::new("set_block_dst"));
        let mut region = fixture_region(&src, 1);
        let pos = ColumnPos::new(0, 0);
        let mut original = read_named(&region, pos);
        let untouched = read_named(&region, pos);
        let torch = original
            .blocks
            .intern("minecraft:torch", std::iter::empty())
            .unwrap();
        let at = BlockPos::new(5, 70, 9);
        original.chunk.set_block(at, torch).unwrap();
        let nbt = write_chunk(&original.chunk, -4, &original.blocks, &original.biomes).unwrap();

        let read = read_named(&rewrite(&mut region, &[(pos, nbt)], &dst.dir), pos);
        let section = read.chunk.sections.iter().find(|s| s.y == 70 >> 4).unwrap();
        let id = section
            .block_states
            .as_ref()
            .unwrap()
            .get(5, 70 & 15, 9)
            .unwrap();
        assert_eq!(
            read.blocks.entry(id),
            Some(("minecraft:torch".to_string(), vec![]))
        );

        let table = translation(&read.blocks, &untouched.blocks);
        let torch_in_untouched = untouched
            .blocks
            .intern("minecraft:torch", std::iter::empty())
            .unwrap();
        for (sa, sb) in read.chunk.sections.iter().zip(&untouched.chunk.sections) {
            let a: Vec<VoxelId> = cells(sa.block_states.as_ref().unwrap())
                .into_iter()
                .map(|v| table[v.index()])
                .collect();
            let mut b = cells(sb.block_states.as_ref().unwrap());
            if sb.y == 70 >> 4 {
                b[Blocks::index(5, 70 & 15, 9)] = torch_in_untouched;
            }
            assert_eq!(a, b, "section {}", sa.y);
        }
    }

    #[test]
    fn a_written_chunk_carries_the_current_data_version_and_asks_for_light() {
        let (src, dst) = (Fixture::new("version_src"), Fixture::new("version_dst"));
        let root_in = chunk_nbt_versioned(
            0,
            0,
            vec![NbtTag::Compound(section(
                0,
                container(vec![NbtTag::Compound(block("minecraft:stone"))], None),
            ))],
            VERSION.world_version,
        );
        let mut region = RegionFile::open(src.region(0, 0, &single_slot(ZLIB, &root_in))).unwrap();
        let pos = ColumnPos::new(0, 0);
        let mut edited = read_named(&region, pos);
        assert!(edited.chunk.is_light_on);
        let glowstone = edited
            .blocks
            .intern("minecraft:glowstone", std::iter::empty())
            .unwrap();
        edited
            .chunk
            .set_block(BlockPos::new(1, 2, 3), glowstone)
            .unwrap();
        let nbt = write_chunk(&edited.chunk, -4, &edited.blocks, &edited.biomes).unwrap();

        assert_eq!(
            root(&nbt).get_int("DataVersion"),
            Some(VERSION.world_version)
        );
        let read = read_named(&rewrite(&mut region, &[(pos, nbt)], &dst.dir), pos);
        assert!(!read.chunk.is_light_on);
    }

    #[test]
    fn an_edited_chunk_drops_its_saved_light_and_heightmaps() {
        let (src, dst) = (Fixture::new("stale_src"), Fixture::new("stale_dst"));
        let mut region = fixture_region(&src, 8);
        let lit = region
            .present()
            .find(|&pos| {
                let n = read_named(&region, pos);
                !n.chunk.heightmaps.is_empty()
                    && n.chunk.sections.iter().any(|s| s.block_light.is_some())
            })
            .expect("a fixture chunk carries light and heightmaps");
        let mut edited = read_named(&region, lit);
        let torch = edited
            .blocks
            .intern("minecraft:torch", std::iter::empty())
            .unwrap();
        let at = BlockPos::new(lit.x * 16 + 3, 64, lit.z * 16 + 4);
        edited.chunk.set_block(at, torch).unwrap();
        let nbt = write_chunk(&edited.chunk, -4, &edited.blocks, &edited.biomes).unwrap();
        assert!(
            root(&nbt)
                .get_compound("Heightmaps")
                .is_some_and(|maps| maps.child_tags.is_empty())
        );

        let read = read_named(&rewrite(&mut region, &[(lit, nbt)], &dst.dir), lit);
        assert!(read.chunk.heightmaps.is_empty());
        for section in &read.chunk.sections {
            assert!(section.block_light.is_none(), "section {}", section.y);
            assert!(section.sky_light.is_none(), "section {}", section.y);
        }
    }

    #[test]
    fn a_chunk_needing_256_sectors_goes_to_an_external_file() {
        let (src, dst) = (Fixture::new("external_src"), Fixture::new("external_dst"));
        let root_in = chunk_nbt(
            33,
            2,
            vec![NbtTag::Compound(section(
                1,
                container(vec![NbtTag::Compound(block("minecraft:deepslate"))], None),
            ))],
        );
        let mut region = RegionFile::open(src.region(
            1,
            0,
            &[(33, 2, ZLIB, compress(ZLIB, &nbt_bytes(&root_in)))],
        ))
        .unwrap();
        let pos = ColumnPos::new(33, 2);
        let mut original = read_named(&region, pos);

        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let noise: Box<[u8]> = (0..(1 << 20) + (1 << 17))
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        let mut chest = NbtCompound::new();
        chest.put_string("id", "minecraft:chest".to_string());
        chest.put_int("x", 33 * 16);
        chest.put_int("y", 20);
        chest.put_int("z", 2 * 16);
        chest.put("noise", NbtTag::ByteArray(noise));
        original.chunk.block_entities.push(chest);
        let nbt = write_chunk(&original.chunk, -4, &original.blocks, &original.biomes).unwrap();

        let written = rewrite(&mut region, &[(pos, nbt)], &dst.dir);
        let bytes = std::fs::read(written.path()).unwrap();
        let (record, _) = records(&bytes)[&(2 * 32 + 1)];
        assert_eq!(record.len(), SECTOR_BYTES, "the stub takes one sector");
        assert_eq!(&record[..5], &[0, 0, 0, 1, ZLIB | EXTERNAL]);
        assert!(dst.dir.join("c.33.2.mcc").is_file());

        let read = read_named(&written, pos);
        assert_same_chunk(&read, &original, "external chunk");
    }

    #[test]
    fn writing_onto_the_file_it_was_read_from_keeps_the_other_chunks() {
        let fixture = Fixture::new("in_place");
        let mut region = fixture_region(&fixture, 2);
        let first = ColumnPos::new(0, 0);
        let second = ColumnPos::new(1, 0);
        let before_first = read_named(&region, first);
        let before_second = read_named(&region, second);
        let replaced = [(
            first,
            write_chunk(
                &before_first.chunk,
                -4,
                &before_first.blocks,
                &before_first.biomes,
            )
            .unwrap(),
        )];

        for (pos, nbt) in &replaced {
            region
                .write_record(*pos, &deflated(nbt), SynchronousWrites::On)
                .unwrap();
        }
        assert_eq!(region.bytes_held(), 2 * SECTOR_BYTES);

        let reopened = RegionFile::open(region.path()).unwrap();
        assert_eq!(reopened.bytes_held(), 2 * SECTOR_BYTES);
        assert_same_chunk(
            &read_named(&reopened, first),
            &before_first,
            "the replaced chunk",
        );
        assert_same_chunk(
            &read_named(&reopened, second),
            &before_second,
            "the untouched neighbour",
        );
    }

    #[test]
    fn a_second_write_to_a_new_relative_path_keeps_the_first() {
        let fixture = Fixture::new("relative");
        std::env::set_current_dir(&fixture.dir).unwrap();
        let mut region = RegionFile::create(mcrs_minecraft_core::RegionPos::new(0, 0), "r.0.0.mca");
        for x in [0, 1] {
            let nbt = nbt_bytes(&chunk_nbt(x, 0, Vec::new()));
            region
                .write_record(ColumnPos::new(x, 0), &deflated(&nbt), SynchronousWrites::On)
                .unwrap();
        }

        let reopened = RegionFile::open(fixture.dir.join("r.0.0.mca")).unwrap();
        assert_eq!(
            reopened.present().collect::<Vec<_>>(),
            [ColumnPos::new(0, 0), ColumnPos::new(1, 0)]
        );
    }

    #[test]
    fn a_state_without_properties_is_written_as_a_bare_name() {
        let fixture = Fixture::new("bare_names");
        let root_in = chunk_nbt(
            0,
            0,
            vec![NbtTag::Compound(section(
                0,
                container(
                    vec![
                        NbtTag::String("minecraft:stone".to_string()),
                        NbtTag::Compound(block_with("minecraft:oak_log", "axis", "y")),
                    ],
                    Some(pack(&[0, 1].repeat(2048), 4)),
                ),
            ))],
        );
        let region = RegionFile::open(fixture.region(0, 0, &single_slot(ZLIB, &root_in))).unwrap();
        let n = read_named(&region, ColumnPos::new(0, 0));
        let root = root(&write_chunk(&n.chunk, -4, &n.blocks, &n.biomes).unwrap());
        let NbtTag::Compound(section) = &root.get_list("sections").unwrap()[0] else {
            panic!("a section is not a compound");
        };
        let palette = section
            .get_compound("block_states")
            .unwrap()
            .get_list("palette")
            .unwrap();
        assert_eq!(palette[0], NbtTag::String("minecraft:stone".to_string()));
        assert_eq!(
            palette[1],
            NbtTag::Compound(block_with("minecraft:oak_log", "axis", "y"))
        );
    }

    #[test]
    fn a_record_write_keeps_the_sectors_bytes_and_timestamps_of_every_other_slot() {
        let src = Fixture::new("verbatim_src");
        let mut region = fixture_region(&src, 40);
        let pos = ColumnPos::new(5, 0);
        let n = read_named(&region, pos);
        let nbt = write_chunk(&n.chunk, -4, &n.blocks, &n.biomes).unwrap();
        let before = std::fs::read(region.path()).unwrap();

        region
            .write_record(pos, &deflated(&nbt), SynchronousWrites::Off)
            .unwrap();

        let after = std::fs::read(region.path()).unwrap();
        assert!(after.len() >= before.len(), "the file never shrinks");
        let entries = |bytes: &[u8]| -> Vec<u32> {
            (0..1024)
                .map(|slot| u32::from_be_bytes(bytes[slot * 4..slot * 4 + 4].try_into().unwrap()))
                .collect()
        };
        let (entries_before, entries_after) = (entries(&before), entries(&after));
        let (before, after) = (records(&before), records(&after));
        assert_eq!(before.len(), 40);
        assert_eq!(after.len(), 40);
        for (slot, record) in &before {
            if *slot == 5 {
                assert_ne!(
                    entries_after[5], entries_before[5],
                    "the new record takes new sectors"
                );
                continue;
            }
            assert_eq!(entries_after[*slot], entries_before[*slot], "slot {slot}");
            assert_eq!(after.get(slot), Some(record), "slot {slot}");
        }
    }
}
