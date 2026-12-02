#[cfg(test)]
use super::corpus;
#[cfg(test)]
use crate::ColumnBiomes;
#[cfg(test)]
use crate::ColumnCaches;
#[cfg(test)]
use crate::GenerationScratch;
#[cfg(test)]
use crate::modern_carvers::{ModernCarverBlockIds, TerrainCarving};
use crate::multi_noise_biomes::MultiNoiseBiomeTable;
#[cfg(test)]
use crate::surface::{Descent, Visit, descend_strip, set_block};
#[cfg(test)]
use crate::task::CancellationToken;
use crate::{ColumnBlocks, SurfaceStates};
#[cfg(test)]
use crate::{
    NO_TOP, SurfaceIds, apply_material_surface, fill_column_dense_any, multi_noise_grid,
    multi_noise_palettes, spans_dimension,
};
use mcrs_minecraft_biome::overworld_preset::overworld_parameter_list;
#[cfg(test)]
use mcrs_minecraft_biome::parameter_list::Preset;
#[cfg(test)]
use mcrs_minecraft_biome::zoom::FiddleCache;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_registries::Registries;
#[cfg(test)]
use mcrs_minecraft_worldgen_carver::mask::CarvingMask;
#[cfg(test)]
use mcrs_minecraft_worldgen_density::aquifer::WAY_BELOW_MIN_Y;
#[cfg(test)]
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_density::router::NoiseRouter;
use mcrs_minecraft_worldgen_surface::compile::MaterialProgram;
#[cfg(test)]
use mcrs_minecraft_worldgen_surface::{MaterialScratch, NO_WATER};
use std::collections::HashMap;

#[cfg(test)]
const AIR: VoxelId = VoxelId(0);

#[cfg(test)]
const STONE: VoxelId = VoxelId(1);

#[cfg(test)]
const WATER: VoxelId = VoxelId(2);

#[cfg(test)]
fn walk(column: &mut ColumnBlocks, height: i32, min_y: i32) -> Vec<(i32, i32, i32, i32)> {
    let mut seen = Vec::new();
    descend_strip(
        column,
        0,
        0,
        height,
        min_y,
        [WATER, VoxelId(3)],
        |_, step| {
            if let Visit::Block {
                y,
                depth_above,
                depth_below,
                water_level,
            } = step
            {
                seen.push((y, depth_above, depth_below, water_level));
            }
            Descent::Step
        },
    );
    seen
}

pub fn fill(column: &mut ColumnBlocks, range: std::ops::RangeInclusive<i32>, state: VoxelId) {
    for y in range {
        column.set(0, y, 0, state);
    }
}

#[test]
fn the_descent_reports_depths_water_and_the_floor_below_a_run() {
    let mut column = ColumnBlocks::new(&[0, 1]);
    fill(&mut column, 3..=9, STONE);
    fill(&mut column, 10..=12, WATER);

    let seen = walk(&mut column, 13, 0);

    let expected: Vec<_> = (3..=9)
        .rev()
        .enumerate()
        .map(|(step, y)| (y, step as i32 + 1, y - 2, 13))
        .collect();
    assert_eq!(seen, expected);
}

#[test]
fn a_run_down_to_the_bottom_of_the_dimension_has_no_floor_under_it() {
    let mut column = ColumnBlocks::new(&[0, 1]);
    fill(&mut column, 0..=31, STONE);

    let seen = walk(&mut column, 32, 0);

    let below = |y: i32| y - WAY_BELOW_MIN_Y + 1;
    assert_eq!(seen.first().copied(), Some((31, 1, below(31), NO_WATER)));
    assert_eq!(seen.last().copied(), Some((0, 32, below(0), NO_WATER)));
}

#[test]
fn a_section_this_dispatch_does_not_carry_is_skipped_rather_than_the_bottom() {
    let mut column = ColumnBlocks::new(&[0, 2]);
    fill(&mut column, 0..=15, STONE);
    fill(&mut column, 32..=47, STONE);

    let seen = walk(&mut column, 48, 0);

    let below = |y: i32| y - WAY_BELOW_MIN_Y + 1;
    assert_eq!(seen.first().copied(), Some((47, 1, below(47), NO_WATER)));
    assert!(
        seen.iter().any(|(y, _, _, _)| *y == 15),
        "the descent stopped at the gap instead of skipping it"
    );
    assert_eq!(seen.last().copied(), Some((0, 32, below(0), NO_WATER)));
}

#[test]
fn writing_air_at_the_top_lowers_the_height_and_writing_a_block_raises_it() {
    let mut column = ColumnBlocks::new(&[0, 1]);
    fill(&mut column, 0..=9, STONE);
    fill(&mut column, 12..=12, STONE);
    let mut tops = [NO_TOP; 256];
    tops[0] = 12;

    set_block(&mut column, &mut tops, 0, 0, 12, 0, AIR);
    assert_eq!(tops[0], 9);
    set_block(&mut column, &mut tops, 0, 0, 5, 0, AIR);
    assert_eq!(tops[0], 9, "carving below the top leaves the height alone");
    set_block(&mut column, &mut tops, 0, 0, 20, 0, STONE);
    assert_eq!(tops[0], 20);

    for y in (0..=9).rev() {
        set_block(&mut column, &mut tops, 0, 0, y, 0, AIR);
    }
    set_block(&mut column, &mut tops, 0, 0, 20, 0, AIR);
    assert_eq!(tops[0], NO_TOP);
}

#[cfg(test)]
pub(super) fn biome_ids() -> HashMap<String, u16> {
    let mut ids = HashMap::new();
    for (_, biome) in overworld_parameter_list().values() {
        let next = u16::try_from(ids.len()).unwrap();
        ids.entry(biome.to_string()).or_insert(next);
    }
    ids
}

fn corpus_over(ids: &HashMap<String, u16>) -> Registries {
    let mut named: Vec<(u16, &str)> = ids.iter().map(|(name, id)| (*id, name.as_str())).collect();
    named.sort();
    let names: Vec<&str> = named.into_iter().map(|(_, name)| name).collect();
    super::registries_over(&names)
}

#[cfg(test)]
fn table_over(ids: &HashMap<String, u16>) -> MultiNoiseBiomeTable {
    MultiNoiseBiomeTable::of_preset(Preset::Overworld, super::biomes_of(&corpus_over(ids)))
        .expect("the overworld preset resolves")
}

pub fn overworld_material_router(
    seed: u64,
    ids: &HashMap<String, u16>,
) -> (NoiseRouter, MaterialProgram) {
    super::material_router("overworld", seed, &corpus_over(ids))
}

#[cfg(test)]
fn surface_ids(ids: &HashMap<String, u16>) -> std::sync::Arc<SurfaceIds> {
    super::surface_ids_over(&corpus_over(ids))
}

#[cfg(test)]
fn surface_states() -> SurfaceStates {
    SurfaceStates::new(&super::blocks().0)
}

#[cfg(test)]
pub(super) fn surfaced_column(
    router: &NoiseRouter,
    material: &MaterialProgram,
    ids: &HashMap<String, u16>,
    section_x: i32,
    section_z: i32,
    y_sections: &[i32],
    bypass_shortcuts: bool,
) -> ColumnBlocks {
    surfaced_column_with(
        router,
        material,
        ids,
        (section_x, section_z),
        y_sections,
        bypass_shortcuts,
        Carved::No,
    )
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq)]
enum Carved {
    No,
    Lattice,
}

#[cfg(test)]
fn surfaced_column_with(
    router: &NoiseRouter,
    material: &MaterialProgram,
    ids: &HashMap<String, u16>,
    (section_x, section_z): (i32, i32),
    y_sections: &[i32],
    bypass_shortcuts: bool,
    carved: Carved,
) -> ColumnBlocks {
    let table = table_over(ids);

    let mut column = ColumnBlocks::new(y_sections);
    let mut cells = AquiferCells::default();
    let mut filled = fill_column_dense_any(
        &mut column,
        section_x,
        section_z,
        y_sections,
        router,
        &mut cells,
        &ColumnBiomes::None,
        None,
        None,
        &CancellationToken::new(),
        &mut ColumnCaches::default(),
    )
    .expect("the column fills");
    let biomes = multi_noise_palettes(
        router,
        &table,
        None,
        section_x * 16,
        section_z * 16,
        y_sections,
        &mut FiddleCache::default(),
    );

    let mut mask = CarvingMask::new(-63, 319 - 7);
    if carved == Carved::Lattice {
        for x in 0..16 {
            for z in 0..16 {
                for y in -63..=312 {
                    if (x * 31 + y * 17 + z * 13_i32).rem_euclid(5) == 0 {
                        mask.carve(x, y, z);
                    }
                }
            }
        }
    }
    let carver_ids = ModernCarverBlockIds::for_test(Vec::new());
    let mut carving = TerrainCarving::new(
        &mask,
        &carver_ids,
        &mut filled.fluid,
        router,
        section_x,
        section_z,
    );

    let mut scratch = MaterialScratch::default();
    scratch.bypass_shortcuts(bypass_shortcuts);
    apply_material_surface(
        &mut column,
        section_x,
        section_z,
        &mut filled.tops,
        &biomes,
        y_sections[0],
        router,
        material,
        &surface_ids(ids),
        &surface_states(),
        &mut scratch,
        (carved == Carved::Lattice).then_some(&mut carving),
    );
    column
}

#[test]
fn only_a_whole_column_is_surfaced() {
    let (min_y, height) = (-64, 384);
    let spans = |sections: &[i32]| spans_dimension(sections, min_y, height);
    let whole: Vec<i32> = (-4..20).collect();

    assert!(spans(&whole));
    assert!(!spans(&whole[..12]));
    assert!(!spans(&whole[12..]));
    assert!(!spans(&[]));

    let mut holed = whole.clone();
    holed.remove(6);
    holed.push(20);
    assert!(!spans(&holed));
}

#[test]
fn bypassing_every_shortcut_writes_the_same_blocks_under_carving() {
    let ids = biome_ids();
    let (router, material) = overworld_material_router(845, &ids);
    let y_sections: Vec<i32> = (-4..20).collect();
    let mut carved_changes = 0;
    for index in 0..24_i32 {
        let section_x = (index * 7_919).rem_euclid(4_001) - 2_000;
        let section_z = (index * 6_271).rem_euclid(4_001) - 2_000;
        let column = |bypass, carved| {
            surfaced_column_with(
                &router,
                &material,
                &ids,
                (section_x, section_z),
                &y_sections,
                bypass,
                carved,
            )
        };
        let memoised = column(false, Carved::Lattice);
        let bypassed = column(true, Carved::Lattice);
        let uncarved = column(false, Carved::No);
        for (section, section_y) in y_sections.iter().enumerate() {
            let cells = memoised.section_cells(section).iter();
            let others = bypassed.section_cells(section).iter();
            let plain = uncarved.section_cells(section).iter();
            for (at, ((left, right), plain)) in cells.zip(others).zip(plain).enumerate() {
                assert_eq!(
                    *left, *right,
                    "section {section_y} block {at} of {section_x},{section_z} differs under carving"
                );
                carved_changes += usize::from(*left != *plain);
            }
        }
    }
    assert!(carved_changes > 0, "the carving lattice changed no block");
}

#[cfg(test)]
struct CarvedTops {
    mask: CarvingMask,
    grass_tops: Vec<(i32, i32, i32)>,
    water_tops: Vec<(i32, i32, i32)>,
}

#[cfg(test)]
fn carve_tops(plain: &ColumnBlocks, grass: VoxelId, dirt: VoxelId, fluid: VoxelId) -> CarvedTops {
    let top_of = |column: &ColumnBlocks, x: i32, z: i32| {
        (-64..320)
            .rev()
            .find(|&y| column.get(x, y, z).is_some_and(|state| state != AIR))
    };

    let mut mask = CarvingMask::new(-63, 319 - 7);
    let mut grass_tops = Vec::new();
    let mut water_tops = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            let Some(top) = top_of(plain, x, z) else {
                continue;
            };
            match plain.get(x, top, z) {
                Some(state) if state == grass && plain.get(x, top - 1, z) == Some(dirt) => {
                    grass_tops.push((x, top, z));
                    mask.carve(x, top, z);
                }
                Some(state) if state == fluid => {
                    water_tops.push((x, top, z));
                    mask.carve(x, top, z);
                }
                _ => {}
            }
        }
    }
    CarvedTops {
        mask,
        grass_tops,
        water_tops,
    }
}

#[test]
fn a_carved_top_bares_dirt_that_is_surfaced_again_and_water_is_never_carved() {
    let ids = biome_ids();
    let (router, material) = overworld_material_router(2, &ids);
    let y_sections: Vec<i32> = (-4..20).collect();
    let (mut regrown, mut kept_water) = (0, 0);
    for (section_x, section_z) in [(3, -7), (40, 0), (-12, 5), (0, 0)] {
        let plain = surfaced_column(
            &router,
            &material,
            &ids,
            section_x,
            section_z,
            &y_sections,
            false,
        );

        let state = |name| VoxelId::from(corpus().default_state(name).unwrap().number());
        let (grass, dirt) = (state("minecraft:grass_block"), state("minecraft:dirt"));
        let fluid = router.default_fluid_state;
        let CarvedTops {
            mask,
            grass_tops,
            water_tops,
        } = carve_tops(&plain, grass, dirt, fluid);

        let table = table_over(&ids);
        let mut column = ColumnBlocks::new(&y_sections);
        let mut cells = AquiferCells::default();
        let mut filled = fill_column_dense_any(
            &mut column,
            section_x,
            section_z,
            &y_sections,
            &router,
            &mut cells,
            &ColumnBiomes::None,
            None,
            None,
            &CancellationToken::new(),
            &mut ColumnCaches::default(),
        )
        .expect("the column fills");
        let biomes = multi_noise_palettes(
            &router,
            &table,
            None,
            section_x * 16,
            section_z * 16,
            &y_sections,
            &mut FiddleCache::default(),
        );
        let carver_ids = ModernCarverBlockIds::for_test(Vec::new());
        apply_material_surface(
            &mut column,
            section_x,
            section_z,
            &mut filled.tops,
            &biomes,
            y_sections[0],
            &router,
            &material,
            &surface_ids(&ids),
            &surface_states(),
            &mut MaterialScratch::default(),
            Some(&mut TerrainCarving::new(
                &mask,
                &carver_ids,
                &mut filled.fluid,
                &router,
                section_x,
                section_z,
            )),
        );

        for &(x, top, z) in &grass_tops {
            let opened = column.get(x, top, z).unwrap();
            assert_ne!(
                opened, grass,
                "the carved top at {x},{top},{z} still stands"
            );
            if opened == AIR {
                assert_eq!(
                    column.get(x, top - 1, z),
                    Some(grass),
                    "the dirt bared at {x},{},{z} was not surfaced again",
                    top - 1
                );
                regrown += 1;
            }
        }
        for &(x, y, z) in &water_tops {
            assert_eq!(
                column.get(x, y, z),
                Some(fluid),
                "water carved at {x},{y},{z}"
            );
            kept_water += 1;
        }
    }
    assert!(regrown > 0, "no carved top opened to air");
    assert!(kept_water > 0, "no carved water was left standing");
}

#[test]
fn bypassing_every_shortcut_writes_the_same_blocks() {
    let ids = biome_ids();
    let (router, material) = overworld_material_router(2, &ids);
    let sulfur = VoxelId::from(corpus().default_state("minecraft:sulfur").unwrap().number());
    let cinnabar = VoxelId::from(
        corpus()
            .default_state("minecraft:cinnabar")
            .unwrap()
            .number(),
    );
    let mut banded = 0;
    let mut multi_biome = 0;

    for (section_x, section_z, y_sections) in [
        (3, -7, (2..6).collect::<Vec<i32>>()),
        (-22, 38, (-4..0).collect()),
        (3, -7, (-4..20).collect()),
        (-22, 38, (-4..20).collect()),
    ] {
        if grid_biomes(&router, &ids, section_x, section_z, &y_sections) > 1 {
            multi_biome += 1;
        }
        let memoised = surfaced_column(
            &router,
            &material,
            &ids,
            section_x,
            section_z,
            &y_sections,
            false,
        );
        let bypassed = surfaced_column(
            &router,
            &material,
            &ids,
            section_x,
            section_z,
            &y_sections,
            true,
        );

        for (index, &section_y) in y_sections.iter().enumerate() {
            let (left, right) = (memoised.section_cells(index), bypassed.section_cells(index));
            for (at, (left, right)) in left.iter().zip(right).enumerate() {
                let (left, right) = (*left, *right);
                assert_eq!(
                    left, right,
                    "section {section_y} block {at} of {section_x},{section_z} differs with the shortcuts bypassed"
                );
                if left == sulfur || left == cinnabar {
                    banded += 1;
                }
            }
        }
    }
    assert!(
        banded > 0,
        "no sulfur cave band was painted, so the 3D noise cache went untested"
    );
    assert!(
        multi_biome > 0,
        "every column held one biome, so folding a biome set over a strip went untested"
    );
}

#[cfg(test)]
fn grid_biomes(
    router: &NoiseRouter,
    ids: &HashMap<String, u16>,
    section_x: i32,
    section_z: i32,
    y_sections: &[i32],
) -> usize {
    let table = table_over(ids);
    let grid = multi_noise_grid(
        router,
        &table,
        None,
        section_x * 16,
        section_z * 16,
        y_sections,
    )
    .expect("the multi-noise fill widens a grid");
    let mut present = [false; 256];
    for id in &grid.ids {
        present[*id as usize] = true;
    }
    present.iter().filter(|seen| **seen).count()
}

pub fn overworld_biome_registry() -> (Registries, HashMap<String, u16>) {
    let texts: Vec<String> = (overworld_parameter_list().values().iter())
        .map(|(_, biome)| biome.to_string())
        .collect();
    let mut names: Vec<&str> = Vec::new();
    for biome in &texts {
        if !names.contains(&biome.as_str()) {
            names.push(biome);
        }
    }
    names.sort_unstable();
    let registry = super::biome_registry(&names);
    let ids = names
        .iter()
        .map(|name| {
            let id = super::biome_id(&registry, name);
            ((*name).to_owned(), id.number())
        })
        .collect();
    (registry, ids)
}

pub fn fill_context(
    router: NoiseRouter,
    material: MaterialProgram,
    registry: Registries,
    source: mcrs_minecraft_biome::source::BiomeSource,
) -> crate::stages::FillContext {
    use mcrs_minecraft_biome::source::{BiomeSource, MultiNoiseBiomeSource};

    use super::blocks;
    let surface = (
        super::surface_ids_over(&registry),
        SurfaceStates::new(&blocks().0),
    );
    let multi_noise = match &source {
        BiomeSource::MultiNoise(multi) => {
            let table = match multi {
                MultiNoiseBiomeSource::Preset(list) => {
                    let preset = crate::tests::parameter_lists()
                        .get(list.index())
                        .expect("the source names a shipped list")
                        .preset;
                    MultiNoiseBiomeTable::of_preset(preset, super::biomes_of(&registry))
                }
                MultiNoiseBiomeSource::Biomes(entries) => {
                    MultiNoiseBiomeTable::from_entries(entries)
                }
            };
            Some(std::sync::Arc::new(
                table.expect("the source resolves a table"),
            ))
        }
        _ => None,
    };
    let biomes = crate::ColumnBiomes::new(Some(&source), multi_noise, None).unwrap();
    crate::stages::FillContext {
        biome: Some(std::sync::Arc::new(source)),
        program: crate::stages::ColumnProgram {
            generator: crate::stages::ColumnGenerator::Modern {
                surface: Some(surface),
                carver_blocks: std::sync::Arc::new(
                    crate::modern_carvers::ModernCarverBlockIds::for_test(Vec::new()),
                ),
            },
            biomes,
            carvers: None,
            features: None,
        },
        material: Some(std::sync::Arc::new(material)),
        ..super::bare_fill_context(router)
    }
}

#[cfg(test)]
fn a_fixed_biome_source_drives_that_biome_s_material_rules() {
    use mcrs_minecraft_biome::source::BiomeSource;
    use mcrs_voxel::ColumnPos;

    use crate::stages::fill_pooled;
    use crate::task::CancellationToken;

    let generate = |biome: &str| -> (Vec<VoxelId>, Vec<u8>) {
        let (registry, ids) = overworld_biome_registry();
        let (router, material) = overworld_material_router(2, &ids);
        let fixed = super::biome_id(&registry, biome);
        let ctx = fill_context(
            router,
            material,
            registry,
            BiomeSource::Fixed { biome: fixed },
        );

        let mut scratch = GenerationScratch::default();
        let mut cells = AquiferCells::default();
        let snapshot = fill_pooled(
            &ctx,
            ColumnPos::new(3, -7),
            None,
            &mut cells,
            &CancellationToken::new(),
            &mut scratch,
        )
        .expect("the fill was not cancelled");

        let mut states = Vec::new();
        let mut biomes = Vec::new();
        for payload in &snapshot.sections {
            let Some((palette, biome_palette)) = payload.as_ref() else {
                continue;
            };
            palette.0.for_each(|state| states.push(state));
            for cx in 0..16 {
                for cy in 0..16 {
                    for cz in 0..16 {
                        biomes.push(biome_palette.get_cell(cx, cy, cz).unwrap());
                    }
                }
            }
        }
        (states, biomes)
    };

    let badlands_id = {
        let (registry, _) = overworld_biome_registry();
        super::biome_id(&registry, "minecraft:badlands")
            .narrow::<u8>()
            .expect("a biome id the palette can store")
    };

    let (badlands_blocks, badlands_biomes) = generate("minecraft:badlands");
    assert!(
        !badlands_biomes.is_empty() && badlands_biomes.iter().all(|id| *id == badlands_id),
        "a fixed source must answer one biome at every cell"
    );

    let terracotta = VoxelId::from(
        corpus()
            .default_state("minecraft:terracotta")
            .unwrap()
            .number(),
    );
    let orange = VoxelId::from(
        corpus()
            .default_state("minecraft:orange_terracotta")
            .unwrap()
            .number(),
    );
    assert!(
        badlands_blocks
            .iter()
            .any(|state| *state == terracotta || *state == orange),
        "the clay band rule never ran: no terracotta anywhere in the column"
    );

    let (plains_blocks, _) = generate("minecraft:plains");
    assert_ne!(
        badlands_blocks, plains_blocks,
        "the fixed biome did not reach the rule dispatch: two biomes gave one column"
    );
}

#[cfg(test)]
fn surfaced_column_fixed(
    router: &NoiseRouter,
    material: &MaterialProgram,
    ids: &HashMap<String, u16>,
    biome: &str,
    (section_x, section_z): (i32, i32),
    y_sections: &[i32],
    bypass_shortcuts: bool,
) -> ColumnBlocks {
    use mcrs_minecraft_chunk::palette::BiomePalette;

    let mut column = ColumnBlocks::new(y_sections);
    let mut cells = AquiferCells::default();
    let mut filled = fill_column_dense_any(
        &mut column,
        section_x,
        section_z,
        y_sections,
        router,
        &mut cells,
        &ColumnBiomes::None,
        None,
        None,
        &CancellationToken::new(),
        &mut ColumnCaches::default(),
    )
    .expect("the column fills");

    let id = u8::try_from(ids[biome]).expect("a biome id the palette can store");
    let biomes = vec![BiomePalette::homogeneous(id); y_sections.len()];

    let mut scratch = MaterialScratch::default();
    scratch.bypass_shortcuts(bypass_shortcuts);
    apply_material_surface(
        &mut column,
        section_x,
        section_z,
        &mut filled.tops,
        &biomes,
        y_sections[0],
        router,
        material,
        &surface_ids(ids),
        &surface_states(),
        &mut scratch,
        None,
    );
    column
}

#[test]
fn fixed_badlands_clay_bands_match_the_descent() {
    a_fixed_biome_source_drives_that_biome_s_material_rules();
    settled_badlands_runs_write_the_bands_the_descent_would(&[(3, -7)]);
}

mod exhaustive {
    #[test]
    fn a_settled_badlands_run_writes_the_bands_the_descent_would() {
        super::settled_badlands_runs_write_the_bands_the_descent_would(&[(-22, 38)]);
    }

    #[test]
    fn the_shortcuts_write_the_blocks_of_the_full_descent_across_seeds() {
        super::shortcuts_write_the_blocks_of_the_full_descent(&[2, 845, 1_234_567], 128);
    }
}

#[cfg(test)]
fn shortcuts_write_the_blocks_of_the_full_descent(seeds: &[u64], columns: i32) {
    let ids = biome_ids();
    let y_sections: Vec<i32> = (-4..20).collect();
    let mut seen = std::collections::BTreeSet::new();
    for &seed in seeds {
        let (router, material) = overworld_material_router(seed, &ids);
        for index in 0..columns {
            let section_x = (index * 7_919).rem_euclid(4_001) - 2_000;
            let section_z = (index * 6_271).rem_euclid(4_001) - 2_000;
            let memoised = surfaced_column(
                &router,
                &material,
                &ids,
                section_x,
                section_z,
                &y_sections,
                false,
            );
            let bypassed = surfaced_column(
                &router,
                &material,
                &ids,
                section_x,
                section_z,
                &y_sections,
                true,
            );
            for (section, &section_y) in y_sections.iter().enumerate() {
                let cells = memoised.section_cells(section).iter();
                for (at, (left, right)) in cells.zip(bypassed.section_cells(section)).enumerate() {
                    let (left, right) = (*left, *right);
                    assert_eq!(
                        left, right,
                        "seed {seed}: section {section_y} block {at} of {section_x},{section_z} \
                         differs with the shortcuts bypassed"
                    );
                    seen.insert(left);
                }
            }
        }
    }
    for name in [
        "minecraft:sulfur",
        "minecraft:calcite",
        "minecraft:packed_ice",
        "minecraft:snow_block",
        "minecraft:orange_terracotta",
        "minecraft:raw_iron_block",
        "minecraft:copper_ore",
    ] {
        let state = VoxelId::from(corpus().default_state(name).unwrap().number());
        assert!(
            seen.contains(&state),
            "no column wrote {name}, so the rules that place it went untested"
        );
    }
}

#[cfg(test)]
fn settled_badlands_runs_write_the_bands_the_descent_would(columns: &[(i32, i32)]) {
    let ids = biome_ids();
    let (router, material) = overworld_material_router(2, &ids);
    let y_sections: Vec<i32> = (-4..20).collect();
    let bands: Vec<VoxelId> = material.clay_bands().to_vec();
    assert!(!bands.is_empty());

    let mut banded = 0;
    for biome in [
        "minecraft:badlands",
        "minecraft:eroded_badlands",
        "minecraft:wooded_badlands",
    ] {
        for &(section_x, section_z) in columns {
            let settled = surfaced_column_fixed(
                &router,
                &material,
                &ids,
                biome,
                (section_x, section_z),
                &y_sections,
                false,
            );
            let walked = surfaced_column_fixed(
                &router,
                &material,
                &ids,
                biome,
                (section_x, section_z),
                &y_sections,
                true,
            );

            for index in 0..y_sections.len() {
                let (left, right) = (settled.section_cells(index), walked.section_cells(index));
                for (at, (left, right)) in left.iter().zip(right).enumerate() {
                    let (left, right) = (*left, *right);
                    assert_eq!(
                        left, right,
                        "{biome} block {at} of section {index} at {section_x},{section_z} \
                         differs between the settled run and the full descent"
                    );
                    if bands.contains(&left) {
                        banded += 1;
                    }
                }
            }
        }
    }
    assert!(
        banded > 0,
        "no clay band was written, so the settled bandlands path went untested"
    );
}
