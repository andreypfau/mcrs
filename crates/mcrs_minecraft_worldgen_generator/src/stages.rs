use mcrs_minecraft_core::BoundingBox;
use mcrs_voxel::BlockStateId;
use mcrs_voxel::{BlockPos, LocalPos, SectionPos};
use std::ops::Range;
use std::sync::Arc;

use crate::stored_biomes::column_cell;
use fixedbitset::FixedBitSet;
use mcrs_minecraft_biome::source::BiomeSource;
use mcrs_minecraft_block::definition::BlockDefinitions;
use mcrs_minecraft_block_entity::GeneratedBlockEntity;
use mcrs_minecraft_block_predicate::predicate::HeightmapName;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_random::Random;
use mcrs_minecraft_random::worldgen::WorldgenRandom;
use mcrs_minecraft_simulation::{PendingTick, ScheduleTicks};
use mcrs_minecraft_value_provider::HeightContext;
use mcrs_minecraft_volume::{
    Access, BiomeVolume, BlockEntityVolume, BlockEntityVolumeMut, ColumnLayout, Denied,
    HeightVolume, Unavailable, Volume, VoxelStore, VoxelStoreMut,
};
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_density::router::NoiseRouter;
use mcrs_minecraft_worldgen_feature::placer::{
    GenerationKinds, StateMask, WorldGenVolume, WorldStates, decorate, scan_height_at_least,
    set_held,
};
use mcrs_minecraft_worldgen_feature_place::entity::GeneratedEntity;
use mcrs_minecraft_worldgen_structure::piece::Start;
use mcrs_minecraft_worldgen_surface::compile::MaterialProgram;
use mcrs_voxel::ColumnPos;
use tracing::{error, info_span};

use crate::feature_program::FeatureProgram;
use crate::flat::FlatLayers;
use crate::generation_planner::{ColumnCarving, ColumnPlan, PlanCarving, PlanInputs};
use crate::ids::FillIds;
use crate::modern_carvers::{
    CarverBiomeTable, ModernCarverBlockIds, TerrainCarving, carve_unsurfaced,
};
use crate::multi_noise_biomes::PresetBiomeTables;
use crate::ring_cubes::RingCubes;
use crate::staging::{
    ColumnDelta, FilledSnapshot, RegionSnapshots, TerrainHeightmaps, cell_index, rank,
    region_column, region_slot,
};
use crate::structures::index::{BiomeLookup, StructureIndex};
use crate::structures::place::{column_clip, place_structures};
use crate::task::ColumnSource;
use crate::{
    BetaCaveBlockIds, ClimateBox, ColumnBiomes, ColumnBlocks, DecorationScratch, GenerationScratch,
    SurfaceIds, SurfaceStates, apply_beta_carvers, apply_beta_surface, apply_material_surface,
    beta_surface_rng, fill_column_dense_any, spans_dimension,
};
use mcrs_minecraft_heightmap::{
    ColumnHeightmapSet, HeightmapKinds, HeightmapPredicates, build_column_heightmaps,
    build_dense_heightmaps, rebuild_column_heightmaps,
};
use mcrs_minecraft_worldgen_structure::frozen::DimensionStructureTables;

#[derive(Clone)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::resource::Resource))]
pub struct FillContext {
    pub router: Option<Arc<NoiseRouter>>,
    pub material: Option<Arc<MaterialProgram>>,
    pub blocks: Arc<BlockDefinitions>,
    pub y_sections: Arc<[i32]>,
    pub biome: Option<Arc<BiomeSource>>,
    pub predicates: HeightmapPredicates,
    pub program: ColumnProgram,
    pub structures: Option<Arc<StructureIndex>>,
}

#[derive(Clone)]
pub struct ColumnProgram {
    pub generator: ColumnGenerator,
    pub biomes: ColumnBiomes,
    pub carvers: Option<Arc<CarverBiomeTable>>,
    pub features: Option<Arc<FeatureProgram>>,
}

#[derive(Clone)]
pub enum ColumnGenerator {
    Beta(Arc<BetaCaveBlockIds>),
    Modern {
        surface: Option<(Arc<SurfaceIds>, SurfaceStates)>,
        carver_blocks: Arc<ModernCarverBlockIds>,
    },
    Flat(Arc<FlatLayers>),
}

pub enum GeneratorSetup {
    Noise {
        router: Arc<NoiseRouter>,
        material: Option<Arc<MaterialProgram>>,
    },
    Flat(Arc<FlatLayers>),
}

impl ColumnProgram {
    #[cfg(any(test, feature = "test-support"))]
    pub fn modern(features: Option<Arc<FeatureProgram>>) -> Self {
        ColumnProgram {
            generator: ColumnGenerator::Modern {
                surface: None,
                carver_blocks: Arc::new(ModernCarverBlockIds::for_test(Vec::new())),
            },
            biomes: ColumnBiomes::None,
            carvers: None,
            features,
        }
    }
}

impl FillContext {
    #[cfg_attr(
        mcrs_lint,
        expect(
            mcrs::too_many_arguments,
            reason = "each stage input is independent and optional"
        )
    )]
    pub fn build(
        setup: GeneratorSetup,
        blocks: Arc<BlockDefinitions>,
        y_sections: Arc<[i32]>,
        biome: Option<Arc<BiomeSource>>,
        preset_tables: &PresetBiomeTables,
        predicates: HeightmapPredicates,
        carver_biomes: Option<Arc<CarverBiomeTable>>,
        surface_ids: Arc<SurfaceIds>,
        fill_ids: &FillIds,
        features: Option<Arc<FeatureProgram>>,
        structures: Option<Arc<DimensionStructureTables>>,
    ) -> Self {
        let (router, material) = match setup {
            GeneratorSetup::Noise { router, material } => (router, material),
            GeneratorSetup::Flat(layers) => {
                let biomes =
                    ColumnBiomes::new(biome.as_deref(), None, None).unwrap_or_else(|error| {
                        error!(%error, "the biome of a flat dimension does not fit the palette");
                        ColumnBiomes::None
                    });
                return FillContext {
                    router: None,
                    material: None,
                    blocks,
                    y_sections,
                    biome,
                    predicates,
                    program: ColumnProgram {
                        generator: ColumnGenerator::Flat(layers),
                        biomes,
                        carvers: None,
                        features: None,
                    },
                    structures: None,
                };
            }
        };
        let multi_noise = biome.as_ref().and_then(|source| {
            let BiomeSource::MultiNoise(multi) = source.as_ref() else {
                return None;
            };
            match preset_tables.table_of(multi) {
                Ok(table) => Some(table),
                Err(error) => {
                    error!(%error, "the multi-noise biome source has no climate table");
                    None
                }
            }
        });
        let structures = structures.map(|tables| {
            let biome_lookup = structure_biomes(multi_noise.as_ref(), biome.as_deref(), fill_ids);
            let (min_y, height) = match y_sections.first() {
                Some(&first) => (
                    first << SectionPos::BITS,
                    (y_sections.len() as i32) << SectionPos::BITS,
                ),
                None => (router.noise.min_y, router.noise.height.get() as i32),
            };
            Arc::new(StructureIndex::new(
                tables,
                router.world_seed as i64,
                Arc::clone(&router),
                biome_lookup,
                Some(predicates.clone()),
                features
                    .as_ref()
                    .map_or_else(Default::default, |program| Arc::clone(&program.world)),
                features
                    .as_ref()
                    .map_or_else(|| Arc::from([]), |program| Arc::clone(&program.climate)),
                min_y,
                height,
            ))
        });
        let generator = match &biome {
            Some(source) if matches!(source.as_ref(), BiomeSource::Beta { .. }) => {
                ColumnGenerator::Beta(Arc::new(BetaCaveBlockIds::resolve(&blocks)))
            }
            _ => ColumnGenerator::Modern {
                surface: biome
                    .as_ref()
                    .map(|_| (surface_ids, SurfaceStates::new(&blocks))),
                carver_blocks: Arc::new(ModernCarverBlockIds::resolve(
                    &blocks,
                    (fill_ids.uncarvable.into_iter())
                        .flat_map(|tag| fill_ids.block_tags.members(tag)),
                )),
            },
        };
        let biomes = ColumnBiomes::new(biome.as_deref(), multi_noise, Some(fill_ids.end))
            .unwrap_or_else(|error| {
                error!(%error, "a biome of the source does not fit the palette");
                ColumnBiomes::None
            });
        let program = ColumnProgram {
            generator,
            biomes,
            carvers: carver_biomes.filter(|_| biome.is_some()),
            features,
        };
        FillContext {
            router: Some(router),
            material,
            blocks,
            y_sections,
            biome,
            predicates,
            program,
            structures,
        }
    }

    pub fn height_context(&self) -> HeightContext {
        match self.router.as_deref() {
            Some(router) => extent(router),
            None => {
                let min_y = self
                    .y_sections
                    .first()
                    .map_or(0, |&bottom| bottom << SectionPos::BITS);
                HeightContext {
                    min_y,
                    depth: (self.y_sections.len() as i32) << SectionPos::BITS,
                    sea_level: min_y,
                }
            }
        }
    }

    #[must_use]
    pub fn plan_inputs(&self) -> Option<PlanInputs<'_>> {
        let router = self.router.as_deref()?;
        let carving = match (&self.program.generator, self.program.carvers.as_deref()) {
            (ColumnGenerator::Modern { .. }, Some(table)) => PlanCarving::Regions(table),
            (ColumnGenerator::Beta(_), Some(table)) => PlanCarving::Windows(table),
            _ => PlanCarving::None,
        };
        Some(PlanInputs {
            router,
            world_seed: router.world_seed as i64,
            height: extent(router),
            carving,
            structures: self.structures.as_deref(),
        })
    }

    #[must_use]
    pub fn rung_places_structures(&self, rung: usize) -> bool {
        let steps = self
            .features()
            .and_then(|program| program.rungs().get(rung).cloned());
        match (&self.structures, steps) {
            (Some(index), Some(steps)) => index.places_in(&steps),
            _ => false,
        }
    }

    fn biome_source(&self) -> Option<&BiomeSource> {
        self.biome.as_deref()
    }

    pub fn features(&self) -> Option<&FeatureProgram> {
        self.program.features.as_deref()
    }

    pub fn rungs(&self) -> usize {
        self.features().map_or(0, |program| program.rungs().len())
    }
}

pub fn extent(router: &NoiseRouter) -> HeightContext {
    HeightContext {
        min_y: router.noise.min_y,
        depth: router.noise.height.get() as i32,
        sea_level: router.sea_level,
    }
}

pub fn build_terrain_heightmaps(
    column: &ColumnBlocks,
    predicates: &HeightmapPredicates,
) -> Option<TerrainHeightmaps> {
    let set = build_dense_heightmaps(
        column.y_sections(),
        HeightmapKinds::SURFACE.union(HeightmapKinds::SOLID),
        |index| column.section_cells(index),
        predicates,
    )?;
    Some(TerrainHeightmaps::new(set.surface.0, set.solid.0))
}

fn terrain_maps(ctx: &FillContext, column: &ColumnBlocks) -> Option<TerrainHeightmaps> {
    let _span = info_span!("world::column_terrain_maps").entered();
    build_terrain_heightmaps(column, &ctx.predicates)
}

fn beta_surface_and_caves(
    ctx: &FillContext,
    col: ColumnPos,
    column: &mut ColumnBlocks,
    router: &NoiseRouter,
    carving: &ColumnCarving,
    height: HeightContext,
    ids: &BetaCaveBlockIds,
) {
    let src = ctx
        .biome_source()
        .expect("a beta program has a biome source");
    let mut rng = beta_surface_rng(col.x, col.z);
    apply_beta_surface(
        column,
        col.x * 16,
        col.z * 16,
        router,
        src,
        &ctx.blocks,
        &mut rng,
    );
    if let (Some(carvers), ColumnCarving::Window(window)) = (&ctx.program.carvers, carving) {
        let world_seed = router.world_seed as i64;
        apply_beta_carvers(
            column, col.x, col.z, world_seed, carvers, window, height, ids,
        );
    }
}

pub fn fill_pooled(
    ctx: &FillContext,
    col: ColumnPos,
    plan: ColumnPlan,
    climate: Option<&ClimateBox>,
    cells: &mut AquiferCells,
    scratch: &mut GenerationScratch,
) -> Option<FilledSnapshot> {
    let GenerationScratch {
        column,
        caches,
        material: material_scratch,
        ..
    } = scratch;
    let _span = info_span!("world::column_load").entered();
    let y_sections = &ctx.y_sections;

    if let ColumnGenerator::Flat(layers) = &ctx.program.generator {
        return Some(flat_column(ctx, col, column, layers));
    }
    let Some(router) = ctx.router.as_deref() else {
        error!(
            x = col.x,
            z = col.z,
            "a noise dimension has no noise router"
        );
        return None;
    };

    let beard = ctx.structures.as_deref().and_then(|index| {
        let _beard = info_span!("world::column_beard").entered();
        index.beard_from(col, plan.adapting_starts.iter().map(|(_, start)| start))
    });
    let mut filled = {
        let _gen = info_span!("world::column_gen").entered();
        fill_column_dense_any(
            column,
            col.x,
            col.z,
            y_sections,
            router,
            cells,
            &ctx.program.biomes,
            climate,
            beard.as_ref(),
            caches,
        )
    };

    let height = extent(router);
    let modern_mask = match (&ctx.program.generator, &plan.carving) {
        (ColumnGenerator::Modern { .. }, ColumnCarving::Mask(mask)) => Some(mask),
        _ => None,
    };

    match &ctx.program.generator {
        ColumnGenerator::Beta(ids) => {
            beta_surface_and_caves(ctx, col, column, router, &plan.carving, height, ids);
        }
        ColumnGenerator::Modern {
            surface,
            carver_blocks,
            ..
        } => {
            let mut carving = modern_mask.map(|mask| {
                TerrainCarving::new(mask, carver_blocks, &mut filled.fluid, router, col.x, col.z)
            });
            let surfaced = match (surface, ctx.material.as_deref()) {
                (Some((ids, states)), Some(material)) if filled.material_surface => {
                    debug_assert!(
                        spans_dimension(
                            y_sections,
                            router.noise.min_y,
                            router.noise.height.get() as i32
                        ),
                        "the descent needs the whole column, not the sections this dispatch owes"
                    );
                    apply_material_surface(
                        column,
                        col.x,
                        col.z,
                        &mut filled.tops,
                        &filled.biomes,
                        y_sections.first().copied().unwrap_or(0),
                        router,
                        material,
                        ids,
                        states,
                        material_scratch,
                        carving.as_mut(),
                    );
                    true
                }
                _ => false,
            };
            if !surfaced && let Some(carving) = carving.as_mut() {
                carve_unsurfaced(column, carving);
            }
        }
        ColumnGenerator::Flat(_) => return None,
    }
    filled.fluid.keep_memory(&mut caches.aquifer);

    let terrain = terrain_maps(ctx, column);

    Some(pack(ctx, col, column, &filled.biomes, terrain))
}

fn flat_column(
    ctx: &FillContext,
    col: ColumnPos,
    column: &mut ColumnBlocks,
    layers: &FlatLayers,
) -> FilledSnapshot {
    layers.fill(column, &ctx.y_sections);
    let biomes = match &ctx.program.biomes {
        ColumnBiomes::Fixed(biome) => {
            vec![
                mcrs_minecraft_chunk::palette::BiomePalette::homogeneous(*biome);
                ctx.y_sections.len()
            ]
        }
        _ => vec![mcrs_minecraft_chunk::palette::BiomePalette::default(); ctx.y_sections.len()],
    };
    let terrain = terrain_maps(ctx, column);
    pack(ctx, col, column, &biomes, terrain)
}

fn pack(
    ctx: &FillContext,
    col: ColumnPos,
    column: &ColumnBlocks,
    biomes: &[mcrs_minecraft_chunk::palette::BiomePalette],
    terrain: Option<TerrainHeightmaps>,
) -> FilledSnapshot {
    let sections = column.into_sections(biomes);
    let maps = build_column_heightmaps(&sections, &ctx.y_sections, &ctx.predicates);
    FilledSnapshot {
        col,
        y_sections: ctx.y_sections.clone(),
        sections,
        terrain,
        maps,
        source: ColumnSource::Generated,
        block_entities: Vec::new(),
        entities: Vec::new(),
        ticks: Vec::new(),
    }
}

pub struct ColumnRegion<'a> {
    center: ColumnPos,
    layout: ColumnLayout,
    snapshots: &'a RegionSnapshots,
    blocks: &'a mut ColumnBlocks,
    ctx: &'a FillContext,
    state_count: usize,
    maps: Option<ColumnHeightmapSet>,
    own: Vec<(u32, VoxelId)>,
    cubes: &'a mut RingCubes,
    block_entities: Vec<GeneratedBlockEntity>,
    entities: Vec<GeneratedEntity>,
    ticks: Vec<PendingTick<GenerationKinds>>,
}

impl<'a> ColumnRegion<'a> {
    pub fn new(
        snapshots: &'a RegionSnapshots,
        blocks: &'a mut ColumnBlocks,
        ctx: &'a FillContext,
        cubes: &'a mut RingCubes,
    ) -> Self {
        let y_sections = &snapshots[4].y_sections;
        let layout = ColumnLayout {
            min_section_y: y_sections.first().copied().unwrap_or(0),
            sections: y_sections.len() as u32,
        };
        cubes.begin(y_sections.len());
        Self {
            center: snapshots[4].col,
            layout,
            snapshots,
            blocks,
            ctx,
            state_count: ctx.blocks.state_count(),
            maps: snapshots[4].maps.clone(),
            own: Vec::new(),
            cubes,
            block_entities: Vec::new(),
            entities: Vec::new(),
            ticks: Vec::new(),
        }
    }

    pub fn center(&self) -> ColumnPos {
        self.center
    }

    #[inline]
    fn locate(&self, p: BlockPos) -> Option<(usize, usize, usize)> {
        let lx = p.x.wrapping_sub(self.center.x.wrapping_mul(16)) as u32;
        let lz = p.z.wrapping_sub(self.center.z.wrapping_mul(16)) as u32;
        if lx < 16 && lz < 16 {
            return Some((4, lx as usize, lz as usize));
        }
        let slot = region_slot(
            self.center,
            ColumnPos::new(p.x.div_euclid(16), p.z.div_euclid(16)),
        )?;
        Some((
            slot,
            p.x.rem_euclid(16) as usize,
            p.z.rem_euclid(16) as usize,
        ))
    }

    pub fn map_height(&self, kind: HeightmapName, x: i32, z: i32) -> Option<i32> {
        let (slot, lx, lz) = self.locate(BlockPos::new(x, 0, z))?;
        let snapshot = &self.snapshots[slot];
        let maps = || {
            if slot == 4 {
                self.maps.as_ref()
            } else {
                snapshot.maps.as_ref()
            }
        };
        let heights = match kind {
            HeightmapName::WorldSurfaceWg => &snapshot.terrain.as_ref()?.surface,
            HeightmapName::OceanFloorWg => &snapshot.terrain.as_ref()?.solid,
            HeightmapName::WorldSurface => &maps()?.surface.0,
            HeightmapName::OceanFloor => &maps()?.solid.0,
            HeightmapName::MotionBlocking => &maps()?.motion.0,
            HeightmapName::MotionBlockingNoLeaves => &maps()?.no_leaves.0,
        };
        Some(heights.get(lx, lz))
    }

    fn stored_biome(&self, p: BlockPos) -> Result<u16, Unavailable> {
        let slot = region_slot(
            self.center,
            ColumnPos::new(p.x.div_euclid(16), p.z.div_euclid(16)),
        )
        .ok_or(Unavailable::Outside)?;
        let snapshot = &self.snapshots[slot];
        let &first = snapshot.y_sections.first().ok_or(Unavailable::Unloaded)?;
        let (section, y) = column_cell(first, snapshot.y_sections.len(), p.y);
        let (_, biomes) = snapshot
            .sections
            .get(section)
            .and_then(Option::as_ref)
            .ok_or(Unavailable::Unloaded)?;
        let biome = biomes
            .0
            .get(p.x.rem_euclid(16) as usize, y, p.z.rem_euclid(16) as usize)
            .ok_or(Unavailable::Outside)?;
        Ok(u16::from(biome))
    }

    pub fn finish(self) -> Vec<(ColumnPos, ColumnDelta)> {
        let source_rank = rank(self.center);
        let cubes = self.cubes;
        let mut writes: [Vec<(u32, VoxelId)>; 9] =
            std::array::from_fn(|slot| cubes.drain_writes(slot));
        writes[4] = self.own;
        let mut block_entities: [Vec<GeneratedBlockEntity>; 9] = Default::default();
        for entity in self.block_entities {
            let at = entity.position();
            let col = ColumnPos::new(at.x.div_euclid(16), at.z.div_euclid(16));
            match region_slot(self.center, col) {
                Some(slot) => block_entities[slot].push(entity),
                None => debug_assert!(
                    false,
                    "a block entity at {at} left the region of {:?}",
                    self.center
                ),
            }
        }
        let mut entities: [Vec<GeneratedEntity>; 9] = Default::default();
        for entity in self.entities {
            match region_slot(self.center, entity.column()) {
                Some(slot) => entities[slot].push(entity),
                None => debug_assert!(
                    false,
                    "an entity at {:?} left the region of {:?}",
                    entity.pos, self.center
                ),
            }
        }
        let mut ticks: [Vec<PendingTick<GenerationKinds>>; 9] = Default::default();
        for tick in self.ticks {
            let at = tick.pos();
            let col = ColumnPos::new(at.x.div_euclid(16), at.z.div_euclid(16));
            if let Some(slot) = region_slot(self.center, col) {
                ticks[slot].push(tick);
            }
        }
        writes
            .into_iter()
            .zip(block_entities)
            .zip(entities)
            .zip(ticks)
            .enumerate()
            .filter(|(_, (((writes, block_entities), entities), ticks))| {
                !writes.is_empty()
                    || !block_entities.is_empty()
                    || !entities.is_empty()
                    || !ticks.is_empty()
            })
            .map(|(slot, (((writes, block_entities), entities), ticks))| {
                let delta = ColumnDelta {
                    source_rank,
                    writes,
                    block_entities,
                    entities,
                    ticks,
                };
                (region_column(self.center, slot), delta)
            })
            .collect()
    }
}

impl Volume for ColumnRegion<'_> {
    fn bounds(&self) -> BoundingBox {
        BoundingBox {
            min: BlockPos::new(
                (self.center.x - 1) * 16,
                self.layout.min_y(),
                (self.center.z - 1) * 16,
            ),
            max: BlockPos::new(
                (self.center.x + 2) * 16 - 1,
                self.layout.min_y() + self.layout.height() as i32 - 1,
                (self.center.z + 2) * 16 - 1,
            ),
        }
    }

    fn access(&self, section: SectionPos) -> Access {
        let column = ColumnPos::new(section.x, section.z);
        let Some(slot) = region_slot(self.center, column) else {
            return Access::Outside;
        };
        if !self.layout.contains_section_y(section.y) {
            return Access::Outside;
        }
        match self.snapshots[slot].slot(section.y * 16) {
            Some(_) => Access::Write,
            None => Access::Unloaded,
        }
    }

    fn column_layout(&self) -> Option<ColumnLayout> {
        Some(self.layout)
    }
}

fn filled_voxel(snapshot: &FilledSnapshot, section: usize, local: LocalPos) -> VoxelId {
    snapshot.sections[section]
        .as_ref()
        .map_or(VoxelId::default(), |(blocks, _)| blocks.0.get_local(local))
}

impl ColumnRegion<'_> {
    fn state(&self, voxel: VoxelId) -> BlockStateId {
        BlockStateId::checked(voxel.0, self.state_count).unwrap_or(BlockStateId::AIR)
    }
}

impl VoxelStore for ColumnRegion<'_> {
    fn voxel(&self, p: BlockPos) -> BlockStateId {
        let Some((slot, lx, lz)) = self.locate(p) else {
            debug_assert!(false, "a read at {p} left the region of {:?}", self.center);
            return BlockStateId::AIR;
        };
        if slot == 4 {
            let state = self.blocks.get(lx as i32, p.y, lz as i32);
            return self.state(state.unwrap_or_default());
        }
        let snapshot = &self.snapshots[slot];
        let Some(section) = snapshot.slot(p.y) else {
            return BlockStateId::AIR;
        };
        let local = LocalPos::from(p);
        let state = match self.cubes.get(slot, section, local.index()) {
            Some(written) => written,
            None => filled_voxel(snapshot, section, local),
        };
        self.state(state)
    }
}

impl VoxelStoreMut for ColumnRegion<'_> {
    fn set_voxel(&mut self, p: BlockPos, state: BlockStateId) -> BlockStateId {
        let state = VoxelId(state.number());
        let Some((slot, lx, lz)) = self.locate(p) else {
            debug_assert!(false, "a write at {p} left the region of {:?}", self.center);
            return BlockStateId::AIR;
        };
        let snapshot = &self.snapshots[slot];
        let Some(section) = snapshot.slot(p.y) else {
            return BlockStateId::AIR;
        };
        let local = LocalPos::from(p);
        let cell = cell_index(section, local);
        if slot != 4 {
            let old = self
                .cubes
                .replace(slot, section, local.index(), state)
                .unwrap_or_else(|| filled_voxel(snapshot, section, local));
            return self.state(old);
        }
        let old = self
            .blocks
            .get(lx as i32, p.y, lz as i32)
            .unwrap_or_default();
        self.blocks.set(lx as i32, p.y, lz as i32, state);
        self.own.push((cell, state));
        if let Some(maps) = self.maps.as_mut() {
            let predicates = &self.ctx.predicates;
            let kinds = predicates.get(state);
            let read = |at: i32| {
                self.blocks
                    .get(lx as i32, at, lz as i32)
                    .unwrap_or_default()
            };
            maps.apply_write(lx, lz, p.y, kinds, predicates, &read);
        }
        self.state(old)
    }
}

impl HeightVolume for ColumnRegion<'_> {
    fn heightmap(&self, kind: HeightmapName, x: i32, z: i32) -> Result<i32, Unavailable> {
        if !self.contains(BlockPos::new(x, self.layout.min_y(), z)) {
            return Err(Unavailable::Outside);
        }
        self.map_height(kind, x, z).ok_or(Unavailable::Unloaded)
    }
}

impl BiomeVolume for ColumnRegion<'_> {
    fn biome_at(&self, p: BlockPos) -> Result<u16, Unavailable> {
        self.stored_biome(p)
    }
}

impl BlockEntityVolume for ColumnRegion<'_> {
    type BlockEntity = GeneratedBlockEntity;

    fn block_entity(&self, at: BlockPos) -> Result<Option<&GeneratedBlockEntity>, Unavailable> {
        self.access(SectionPos::from(at)).check_read()?;
        if let Some(own) = self
            .block_entities
            .iter()
            .find(|held| held.position() == at)
        {
            return Ok(Some(own));
        }
        let column = ColumnPos::new(at.x.div_euclid(16), at.z.div_euclid(16));
        Ok(region_slot(self.center, column).and_then(|slot| {
            self.snapshots[slot]
                .block_entities
                .iter()
                .find(|held| held.position() == at)
        }))
    }
}

impl BlockEntityVolumeMut for ColumnRegion<'_> {
    fn set_block_entity(
        &mut self,
        at: BlockPos,
        entity: GeneratedBlockEntity,
    ) -> Result<Option<GeneratedBlockEntity>, Denied> {
        self.access(SectionPos::from(at)).check_write()?;
        Ok(set_held(&mut self.block_entities, at, entity))
    }

    fn block_entity_mut(
        &mut self,
        at: BlockPos,
    ) -> Result<Option<&mut GeneratedBlockEntity>, Denied> {
        self.access(SectionPos::from(at)).check_write()?;
        Ok(self
            .block_entities
            .iter_mut()
            .find(|held| held.position() == at))
    }
}

impl ScheduleTicks<GenerationKinds> for ColumnRegion<'_> {
    fn schedule_tick(&mut self, tick: PendingTick<GenerationKinds>) -> Result<(), Denied> {
        let at = tick.pos();
        self.access(SectionPos::from(at)).check_write()?;
        self.ticks.push(tick);
        Ok(())
    }
}

impl WorldGenVolume for ColumnRegion<'_> {
    fn world(&self) -> &WorldStates {
        &self
            .ctx
            .features()
            .expect("a region asked for the world states without a feature program")
            .world
    }

    fn get(&self, p: BlockPos) -> VoxelId {
        VoxelId(self.voxel(p).number())
    }

    fn any_height_at_least(
        &self,
        kind: HeightmapName,
        xs: Range<i32>,
        zs: Range<i32>,
        floor: i32,
    ) -> bool {
        if !matches!(kind, HeightmapName::OceanFloorWg) || xs.is_empty() || zs.is_empty() {
            return scan_height_at_least(self, kind, xs, zs, floor);
        }
        let outside_reaches = self.extent().min_y >= floor;
        for chunk_z in zs.start.div_euclid(16)..=(zs.end - 1).div_euclid(16) {
            for chunk_x in xs.start.div_euclid(16)..=(xs.end - 1).div_euclid(16) {
                let terrain = region_slot(self.center, ColumnPos::new(chunk_x, chunk_z))
                    .and_then(|slot| self.snapshots[slot].terrain.as_ref());
                let Some(terrain) = terrain else {
                    if outside_reaches {
                        return true;
                    }
                    continue;
                };
                let x_from = xs.start.max(chunk_x * 16);
                let x_to = xs.end.min(chunk_x * 16 + 16);
                let z_from = zs.start.max(chunk_z * 16);
                let z_to = zs.end.min(chunk_z * 16 + 16);
                if terrain.solid_reaches(x_from..x_to, z_from..z_to, floor) {
                    return true;
                }
            }
        }
        false
    }

    fn set(&mut self, p: BlockPos, state: VoxelId) {
        if let Some(state) = BlockStateId::checked(state.0, self.state_count) {
            self.set_voxel(p, state);
        }
    }

    fn extent(&self) -> HeightContext {
        self.ctx.height_context()
    }

    fn would_survive(&self, state: VoxelId, p: BlockPos) -> bool {
        let program = self
            .ctx
            .features()
            .expect("a region tested survival without a feature program");
        program.would_survive(state, p, |q| self.get(q))
    }
}

pub fn run_column(
    ctx: &FillContext,
    region: &mut ColumnRegion,
    rung: usize,
    starts: &[(ColumnPos, Start)],
    decoration: &mut DecorationScratch,
) {
    let col = region.center();
    let Some(program) = ctx.features() else {
        return;
    };
    let Some(steps) = program.rungs().get(rung).cloned() else {
        return;
    };

    let mut slots: Vec<usize> = Vec::new();
    for snapshot in region.snapshots {
        for section in snapshot.sections.iter().flatten() {
            section.1.for_each_distinct(|biome| {
                if let Some(slot) = program.slot_of(u16::from(biome))
                    && !slots.contains(&slot)
                {
                    slots.push(slot);
                }
            });
        }
    }
    let present = program.present(&slots);
    let starts = match &ctx.structures {
        Some(index) if index.places_in(&steps) => starts,
        _ => &[],
    };
    if starts.is_empty() && present[steps.clone()].iter().all(FixedBitSet::is_clear) {
        return;
    }

    let Some(router) = ctx.router.as_deref() else {
        return;
    };
    let origin = BlockPos::new(col.x * 16, router.noise.min_y, col.z * 16);
    let seed = decoration_seed(router.world_seed as i64, origin.x, origin.z);
    let clip = column_clip(col, &ctx.y_sections);
    let DecorationScratch { placer, pool } = decoration;
    let mut run = program.run(std::mem::take(pool));
    for step in steps {
        if let Some(index) = &ctx.structures {
            let frozen = &index.tables().frozen;
            place_structures(frozen, program, &mut run, region, starts, step, clip, seed);
        }
        decorate(
            &present,
            step..step + 1,
            |step, index| program.chain(step, index),
            |biome, step, index| program.carries(biome, step, index),
            region,
            placer,
            origin,
            seed,
            |(step, index), region, rng, at| match program.generator_at(step, index) {
                Some(generator) => {
                    let carries = |biome: u16| program.carries(biome, step, index);
                    generator.place(&mut run, region, rng, at, &carries)
                }
                None => false,
            },
        );
    }
    (region.entities, *pool) = run.finish();
}

pub(crate) fn decoration_seed(world_seed: i64, origin_x: i32, origin_z: i32) -> i64 {
    let mut rng = WorldgenRandom::new(world_seed as u64);
    let a = rng.next_java_long() | 1;
    let b = rng.next_java_long() | 1;
    (origin_x as i64)
        .wrapping_mul(a)
        .wrapping_add((origin_z as i64).wrapping_mul(b))
        ^ world_seed
}

pub fn merge_column(
    mut merged: FilledSnapshot,
    deltas: &[Arc<ColumnDelta>],
    predicates: &HeightmapPredicates,
    has_block_entity: Option<&StateMask>,
) -> FilledSnapshot {
    let _span = info_span!("world::column_merge").entered();
    let block_entities = std::mem::take(&mut merged.block_entities);
    merged
        .ticks
        .extend(deltas.iter().flat_map(|delta| delta.ticks.iter()).copied());
    let mut touched = [false; SectionPos::AREA];
    let mut any_touched = false;
    for &(cell, state) in deltas.iter().flat_map(|delta| &delta.writes) {
        let (slot, index) = (
            cell as usize / ColumnBlocks::SECTION_VOLUME,
            cell as usize % ColumnBlocks::SECTION_VOLUME,
        );
        if let Some(Some((blocks, _))) = merged.sections.get_mut(slot) {
            let local = LocalPos::from_index(index);

            blocks.0.set(
                local.x() as usize,
                local.y() as usize,
                local.z() as usize,
                state,
            );
            touched[local.z() as usize * SectionPos::SIZE + local.x() as usize] = true;
            any_touched = true;
        }
    }
    if any_touched {
        match &mut merged.maps {
            Some(maps) => rebuild_column_heightmaps(
                maps,
                &merged.sections,
                &merged.y_sections,
                predicates,
                &touched,
            ),
            None => {
                merged.maps =
                    build_column_heightmaps(&merged.sections, &merged.y_sections, predicates);
            }
        }
    }
    merged.block_entities = settle_block_entities(
        block_entities
            .iter()
            .chain(deltas.iter().flat_map(|delta| delta.block_entities.iter())),
        &merged,
        has_block_entity,
    );
    merged.entities.extend(
        deltas
            .iter()
            .flat_map(|delta| delta.entities.iter())
            .cloned(),
    );
    merged
}

fn settle_block_entities<'a>(
    entities: impl Iterator<Item = &'a GeneratedBlockEntity>,
    merged: &FilledSnapshot,
    has_block_entity: Option<&StateMask>,
) -> Vec<GeneratedBlockEntity> {
    let mut settled: Vec<GeneratedBlockEntity> = Vec::new();
    for entity in entities {
        match settled
            .iter_mut()
            .find(|held| held.position() == entity.position())
        {
            Some(held) => *held = entity.clone(),
            None => settled.push(entity.clone()),
        }
    }
    if let Some(mask) = has_block_entity {
        settled.retain(|entity| {
            let at = entity.position();
            let local = LocalPos::from(at);
            merged
                .slot(at.y)
                .and_then(|slot| merged.sections[slot].as_ref())
                .is_some_and(|(blocks, _)| mask.contains(blocks.0.get_local(local).0 as usize))
        });
    }
    settled
}

pub fn fill_group_climate<I>(ctx: &FillContext, columns: I) -> Option<ClimateBox>
where
    I: IntoIterator<Item = ColumnPos>,
    I::IntoIter: Clone,
{
    let ColumnBiomes::MultiNoise(table) = &ctx.program.biomes else {
        return None;
    };
    if let ColumnGenerator::Flat(_) = ctx.program.generator {
        return None;
    }
    ClimateBox::sample(ctx.router.as_deref()?, table, columns, &ctx.y_sections)
}

pub fn run_region(
    ctx: &FillContext,
    snapshots: &RegionSnapshots,
    rung: usize,
    starts: &[(ColumnPos, Start)],
    scratch: &mut GenerationScratch,
) -> Vec<(ColumnPos, ColumnDelta)> {
    let centre = &snapshots[4];
    let _span = info_span!("world::column_run").entered();
    let GenerationScratch {
        column,
        decoration,
        cubes,
        ..
    } = scratch;
    column.reset(&centre.y_sections);
    column.unpack(&centre.sections);
    let mut region = ColumnRegion::new(snapshots, column, ctx, cubes);
    run_column(ctx, &mut region, rung, starts, decoration);
    region.finish()
}

#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn plan_alone(ctx: &FillContext, col: ColumnPos) -> ColumnPlan {
    let mut planner = crate::generation_planner::GenerationPlanner::default();
    let mut ws = mcrs_minecraft_worldgen_density::program::Workspace::new();
    ctx.plan_inputs()
        .and_then(|inputs| planner.plan_now(&inputs, col, &mut ws))
        .unwrap_or_default()
}

#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn starts_alone(ctx: &FillContext, col: ColumnPos, rung: usize) -> Vec<(ColumnPos, Start)> {
    let mut planner = crate::generation_planner::GenerationPlanner::default();
    let mut ws = mcrs_minecraft_worldgen_density::program::Workspace::new();
    match ctx.plan_inputs() {
        Some(inputs) if ctx.rung_places_structures(rung) => planner
            .starts_now(&inputs, col, &mut ws)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn flat_y_sections(min_y: i32, section_count: u32) -> Arc<[i32]> {
    let bottom = min_y >> SectionPos::BITS;
    (bottom..bottom + section_count as i32).collect()
}

pub fn dimension_y_sections(router: &NoiseRouter, min_y: i32, section_count: u32) -> Arc<[i32]> {
    let config_bottom = min_y >> SectionPos::BITS;
    let noise_bottom = router.noise.min_y >> SectionPos::BITS;
    let bottom = config_bottom.min(noise_bottom);
    let top = (config_bottom + section_count as i32)
        .max(noise_bottom + (router.noise.height.get() as i32 >> SectionPos::BITS));
    (bottom..top).collect()
}

fn structure_biomes(
    multi_noise: Option<&Arc<crate::multi_noise_biomes::MultiNoiseBiomeTable>>,
    biome: Option<&BiomeSource>,
    fill_ids: &FillIds,
) -> BiomeLookup {
    match (multi_noise, biome) {
        (Some(table), _) => BiomeLookup::MultiNoise(Arc::clone(table)),
        (None, Some(BiomeSource::Fixed { biome })) => BiomeLookup::Fixed(biome.number()),
        (None, Some(BiomeSource::TheEnd)) => BiomeLookup::TheEnd(fill_ids.end),
        (None, _) => BiomeLookup::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::staging::StagingStore;
    use crate::tests::{bare_fill_context, block_tags, blocks, build_beta_router};
    use mcrs_minecraft_heightmap::heightmap_predicates;

    fn predicates() -> HeightmapPredicates {
        heightmap_predicates(blocks(), block_tags())
    }

    fn flat_snapshot(col: ColumnPos, y_sections: &Arc<[i32]>, fill: VoxelId) -> FilledSnapshot {
        crate::tests::flat_snapshot(col, y_sections, |_| Some(fill), None)
    }

    fn region_of(center: ColumnPos, y_sections: &Arc<[i32]>, fill: VoxelId) -> RegionSnapshots {
        crate::tests::region_of(center, |col| flat_snapshot(col, y_sections, fill))
    }

    #[test]
    fn the_decoration_seed_is_the_reference_chain() {
        for (chunk_x, chunk_z, stream_seed) in [
            (0, 0, 64320i64),
            (7, -3, 707511858771705856),
            (-12, 25, 6263296114296960368),
        ] {
            let seed = decoration_seed(0x5EED, chunk_x * 16, chunk_z * 16);
            assert_eq!(seed.wrapping_add(19 + 40_000), stream_seed);
        }
    }

    #[test]
    fn the_writer_keeps_the_centre_and_routes_the_ring() {
        let y_sections: Arc<[i32]> = Arc::from(vec![0i32, 1]);
        let center = ColumnPos::new(-1, 2);
        let snapshots = region_of(center, &y_sections, VoxelId(1));
        let mut column = ColumnBlocks::new(&y_sections);
        column.unpack(&snapshots[4].sections);
        let ctx = bare_fill_context(build_beta_router());
        let mut cubes = crate::RingCubes::default();
        let mut region = ColumnRegion::new(&snapshots, &mut column, &ctx, &mut cubes);

        let (cx, cz) = (center.x * 16 + 3, center.z * 16 + 4);
        region.set(BlockPos::new(cx, 20, cz), VoxelId(7));
        region.set(BlockPos::new(cx - 16, 20, cz), VoxelId(8));
        region.set(BlockPos::new(cx, 20, cz + 16), VoxelId(9));
        region.set(BlockPos::new(cx, 300, cz), VoxelId(10));

        assert_eq!(
            region.get(BlockPos::new(cx, 20, cz)),
            VoxelId(7),
            "own centre write"
        );
        assert_eq!(
            region.get(BlockPos::new(cx - 16, 20, cz)),
            VoxelId(8),
            "own ring write"
        );
        assert_eq!(
            region.get(BlockPos::new(cx, 21, cz)),
            VoxelId(1),
            "the filled block"
        );
        assert_eq!(
            region.get(BlockPos::new(cx, 300, cz)),
            VoxelId::default(),
            "above the column"
        );

        let deltas = region.finish();
        assert_eq!(deltas.len(), 3, "centre plus two ring columns");
        for (target, delta) in &deltas {
            assert_eq!(delta.source_rank, rank(center));
            assert_eq!(delta.writes.len(), 1, "{target:?} took one write");
        }
        assert!(deltas.iter().any(|(target, _)| *target == center));
    }

    #[test]
    fn an_entity_reaches_the_column_under_it_and_merges_in_once() {
        use mcrs_minecraft_worldgen_feature_place::entity::witch;

        let y_sections: Arc<[i32]> = Arc::from(vec![0i32, 1]);
        let center = ColumnPos::new(-1, 2);
        let snapshots = region_of(center, &y_sections, VoxelId(1));
        let mut column = ColumnBlocks::new(&y_sections);
        column.unpack(&snapshots[4].sections);
        let ctx = bare_fill_context(build_beta_router());
        let mut cubes = crate::RingCubes::default();
        let mut region = ColumnRegion::new(&snapshots, &mut column, &ctx, &mut cubes);
        let mut rng = WorldgenRandom::new(3);
        let own = witch(
            BlockPos::new(center.x * 16 + 3, 20, center.z * 16 + 4),
            &mut rng,
        );
        let west = ColumnPos::new(center.x - 1, center.z);
        let neighbour = witch(BlockPos::new(west.x * 16 + 15, 20, west.z * 16), &mut rng);
        assert_eq!(
            neighbour.column(),
            west,
            "the block's bottom centre floors into its column"
        );
        region.entities = vec![own.clone(), neighbour.clone()];

        let deltas = region.finish();
        assert_eq!(deltas.len(), 2);
        let of = |col: ColumnPos| &deltas.iter().find(|(target, _)| *target == col).unwrap().1;
        assert_eq!(of(center).entities, vec![own]);
        assert_eq!(of(west).entities, vec![neighbour.clone()]);
        assert!(of(west).writes.is_empty());

        let merged = merge_column(
            flat_snapshot(west, &y_sections, VoxelId(1)),
            &[Arc::new(ColumnDelta {
                source_rank: rank(center),
                writes: Vec::new(),
                block_entities: Vec::new(),
                entities: of(west).entities.clone(),
                ticks: Vec::new(),
            })],
            &predicates(),
            None,
        );
        assert_eq!(merged.entities, vec![neighbour]);
    }

    #[test]
    fn a_merge_applies_deltas_in_ascending_rank() {
        let y_sections: Arc<[i32]> = Arc::from(vec![0i32]);
        let col = ColumnPos::new(0, 0);
        let snapshot = flat_snapshot(col, &y_sections, VoxelId(1));
        let cell = cell_index(0, LocalPos::new(5, 6, 7));
        let mut store = StagingStore::default();
        for source in [
            ColumnPos::new(-1, 1),
            ColumnPos::new(0, -1),
            ColumnPos::new(1, -1),
        ] {
            let rank = rank(source);
            store.push_delta(
                source,
                0,
                col,
                ColumnDelta {
                    source_rank: rank,
                    writes: vec![(cell, VoxelId(rank as u16 * 10))],
                    block_entities: Vec::new(),
                    entities: Vec::new(),
                    ticks: Vec::new(),
                },
            );
        }
        let merged = merge_column(snapshot.clone(), &store.deltas(col, 0), &predicates(), None);
        let (palette, _) = merged.sections[0].as_ref().expect("the section survives");
        assert_eq!(
            palette.0.get(5, 6, 7),
            Some(VoxelId(70)),
            "the highest rank stands whatever order the deltas arrived in"
        );
        assert_eq!(
            palette.0.get(0, 0, 0),
            Some(VoxelId(1)),
            "the fill is untouched"
        );
    }

    #[test]
    fn a_merge_repairs_the_heightmaps_of_the_columns_it_wrote_and_keeps_the_rest() {
        let y_sections: Arc<[i32]> = Arc::from(vec![0i32, 1]);
        let col = ColumnPos::new(0, 0);
        let mut snapshot = flat_snapshot(col, &y_sections, VoxelId(1));
        snapshot.maps = build_column_heightmaps(&snapshot.sections, &y_sections, &predicates());
        let air = VoxelId(0);
        let writes = vec![
            (cell_index(1, LocalPos::new(5, 15, 7)), air),
            (cell_index(1, LocalPos::new(5, 14, 7)), air),
            (cell_index(1, LocalPos::new(0, 3, 0)), air),
            (cell_index(0, LocalPos::new(9, 0, 2)), air),
        ];
        let delta = Arc::new(ColumnDelta {
            source_rank: rank(col),
            writes,
            block_entities: Vec::new(),
            entities: Vec::new(),
            ticks: Vec::new(),
        });
        let merged = merge_column(snapshot, std::slice::from_ref(&delta), &predicates(), None);
        let rebuilt = build_column_heightmaps(&merged.sections, &y_sections, &predicates())
            .expect("the column has sections");
        let kept = merged.maps.expect("the column keeps its maps");
        assert_eq!(kept.surface.0.get(5, 7), 30);
        for (kept, rebuilt) in [
            (&kept.surface.0, &rebuilt.surface.0),
            (&kept.solid.0, &rebuilt.solid.0),
            (&kept.motion.0, &rebuilt.motion.0),
            (&kept.no_leaves.0, &rebuilt.no_leaves.0),
        ] {
            assert_eq!(kept.raw_longs(), rebuilt.raw_longs());
        }
    }

    #[test]
    fn a_merge_carries_the_block_entities_the_snapshot_arrived_with() {
        let y_sections: Arc<[i32]> = Arc::from(vec![0i32]);
        let col = ColumnPos::new(1, -1);
        let mut snapshot = flat_snapshot(col, &y_sections, VoxelId(1));
        snapshot.source = ColumnSource::Saved;
        snapshot.block_entities = vec![GeneratedBlockEntity::Beehive {
            x: 20,
            y: 70,
            z: -10,
            bees: Vec::new(),
        }];

        let merged = merge_column(snapshot.clone(), &[], &predicates(), None);
        assert_eq!(
            merged.block_entities, snapshot.block_entities,
            "a saved column's block entities reach its delivery"
        );

        let delta = Arc::new(ColumnDelta {
            source_rank: rank(col),
            writes: Vec::new(),
            block_entities: vec![GeneratedBlockEntity::chest(
                BlockPos::new(21, 71, -11),
                "minecraft:chests/simple_dungeon".to_owned(),
                0,
            )],
            entities: Vec::new(),
            ticks: Vec::new(),
        });
        let merged = merge_column(
            snapshot.clone(),
            std::slice::from_ref(&delta),
            &predicates(),
            None,
        );
        assert_eq!(
            merged.block_entities.len(),
            2,
            "and the ones a neighbour's run grew join them"
        );
    }

    mod exhaustive {
        use super::*;

        #[test]
        fn the_terrain_maps_are_taken_after_the_carvers() {
            use crate::tests::beta_carver_table;

            let router = Arc::new(build_beta_router());
            let (source, _) = crate::tests::beta_surface::build_beta_biome_source();
            let source = Arc::new(source);
            let carved = FillContext {
                y_sections: dimension_y_sections(&router, -64, 24),
                blocks: blocks().0.clone(),
                biome: Some(Arc::clone(&source)),
                predicates: heightmap_predicates(blocks(), block_tags()),
                program: ColumnProgram {
                    generator: ColumnGenerator::Beta(Arc::new(BetaCaveBlockIds::resolve(
                        &blocks().0,
                    ))),
                    biomes: ColumnBiomes::new(Some(&source), None, None).unwrap(),
                    carvers: Some(Arc::new(beta_carver_table(&source))),
                    features: None,
                },
                router: Some(router),
                material: None,
                structures: None,
            };
            let mut uncarved = carved.clone();
            uncarved.program.carvers = None;

            let mut scratch = GenerationScratch::default();
            let mut cells = AquiferCells::default();
            let mut opened = 0;
            let columns = (-5..=5).flat_map(|x| (-5..=5).map(move |z| ColumnPos::new(x, z)));
            for col in columns {
                let after = fill_pooled(
                    &carved,
                    col,
                    plan_alone(&carved, col),
                    None,
                    &mut cells,
                    &mut scratch,
                )
                .unwrap();
                let before = fill_pooled(
                    &uncarved,
                    col,
                    plan_alone(&uncarved, col),
                    None,
                    &mut cells,
                    &mut scratch,
                )
                .unwrap();
                let (terrain, maps) = (after.terrain.unwrap(), after.maps.unwrap());
                let before = before.terrain.unwrap();
                for index in 0..256 {
                    let (lx, lz) = (index / 16, index % 16);
                    assert_eq!(
                        terrain.surface.get(lx, lz),
                        maps.surface.0.get(lx, lz),
                        "WORLD_SURFACE_WG of {col:?} at ({lx}, {lz})"
                    );
                    assert_eq!(
                        terrain.solid.get(lx, lz),
                        maps.solid.0.get(lx, lz),
                        "OCEAN_FLOOR_WG of {col:?} at ({lx}, {lz})"
                    );
                    opened += usize::from(terrain.surface.get(lx, lz) < before.surface.get(lx, lz));
                }
            }
            assert!(
                opened > 0,
                "no cave opened the surface in the sampled columns"
            );
        }
    }

    #[test]
    fn a_merge_drops_the_block_entity_of_an_overwritten_block() {
        let y_sections: Arc<[i32]> = Arc::from(vec![4i32]);
        let col = ColumnPos::new(0, 0);
        let (stone, chest) = (VoxelId(1), VoxelId(2));
        let snapshot = flat_snapshot(col, &y_sections, stone);
        let at = BlockPos::new(3, 70, 5);
        let cell = cell_index(0, LocalPos::from(at));
        let entity = |seed| {
            GeneratedBlockEntity::chest(at, "minecraft:chests/simple_dungeon".to_owned(), seed)
        };
        let placed = Arc::new(ColumnDelta {
            source_rank: 2,
            writes: vec![(cell, chest)],
            block_entities: vec![entity(1)],
            entities: Vec::new(),
            ticks: Vec::new(),
        });
        let has_block_entity = mcrs_minecraft_worldgen_feature::placer::mask_of([chest.0]);

        let merged = merge_column(
            snapshot.clone(),
            std::slice::from_ref(&placed),
            &predicates(),
            Some(&has_block_entity),
        );
        assert_eq!(merged.block_entities, vec![entity(1)], "the chest stands");

        let replaced = Arc::new(ColumnDelta {
            source_rank: 5,
            writes: vec![(cell, chest)],
            block_entities: vec![entity(2)],
            entities: Vec::new(),
            ticks: Vec::new(),
        });
        let merged = merge_column(
            snapshot.clone(),
            &[Arc::clone(&placed), replaced],
            &predicates(),
            Some(&has_block_entity),
        );
        assert_eq!(
            merged.block_entities,
            vec![entity(2)],
            "the last entity written at a position stands alone"
        );

        let buried = Arc::new(ColumnDelta {
            source_rank: 5,
            writes: vec![(cell, stone)],
            block_entities: Vec::new(),
            entities: Vec::new(),
            ticks: Vec::new(),
        });
        let merged = merge_column(
            snapshot.clone(),
            &[placed, buried],
            &predicates(),
            Some(&has_block_entity),
        );
        assert!(
            merged.block_entities.is_empty(),
            "a block without an entity buries the one written before it"
        );
    }
}
