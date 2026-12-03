use crate::{ColumnBlocks, beta_chunk_seed};
use glam::IVec3;
use mcrs_minecraft_biome::Biome;
use mcrs_minecraft_biome::climate::{ParameterList, ParameterPoint, TargetPoint};
use mcrs_minecraft_biome::source::{BetaLandBiome, BiomeSource, beta_biome_from_climate};
use mcrs_minecraft_block::block_keys::Block;
use mcrs_minecraft_block::definition::BlockDefinitions;
use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_noise::sample_grid::SampleGrid;
use mcrs_minecraft_random::legacy::LegacyRandom;
use mcrs_minecraft_resource::Id;
use mcrs_minecraft_value_provider::HeightContext;
use mcrs_minecraft_worldgen_carver::beta::carve_beta_caves;
use mcrs_minecraft_worldgen_carver::config::CarverConfig;
use mcrs_minecraft_worldgen_carver::mask::CarvingMask;
use mcrs_minecraft_worldgen_carver::modern::{SOURCE_RADIUS, carve_source_into};
use mcrs_minecraft_worldgen_carver::target::{Region, SingleColumn};
use mcrs_minecraft_worldgen_carver::water::WaterMask;
use mcrs_minecraft_worldgen_density::aquifer::{FluidField, point_barrier};
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_density::router::{
    CLIMATE_ROOTS, NoiseRouter, TEMPERATURE, VEGETATION,
};
use mcrs_voxel::ColumnPos;
use std::collections::HashMap;
use std::hash::Hash;
use std::num::NonZeroUsize;
use std::sync::Arc;

pub fn climate_target_at(
    router: &NoiseRouter,
    ws: &mut Workspace,
    quart_x: i32,
    quart_y: i32,
    quart_z: i32,
) -> TargetPoint {
    let volume = SampleGrid::new(
        IVec3::ONE,
        IVec3::new(quart_x * 4, quart_y * 4, quart_z * 4),
        IVec3::ONE,
    );
    let mut values = [0.0f32; 6];
    router.fill_climate(ws, &volume, &mut values);
    TargetPoint::new(
        values[0], values[1], values[2], values[3], values[4], values[5],
    )
}

pub struct CarverBiomeTable {
    biomes: SourceBiomes,
    width: i32,
}

enum SourceBiomes {
    Climate(Box<ParameterList<Arc<[CarverConfig]>>>),
    Beta {
        lookup: Arc<[[BetaLandBiome; 64]; 64]>,
        land: Box<[Arc<[CarverConfig]>]>,
    },
}

impl SourceBiomes {
    fn carvers(&self, slot: u16) -> &[CarverConfig] {
        match self {
            SourceBiomes::Climate(table) => &table.values()[usize::from(slot)].1,
            SourceBiomes::Beta { land, .. } => &land[usize::from(slot)],
        }
    }

    fn lists(&self) -> impl Iterator<Item = &Arc<[CarverConfig]>> {
        let (climate, beta) = match self {
            SourceBiomes::Climate(table) => (table.values(), &[][..]),
            SourceBiomes::Beta { land, .. } => (&[][..], &land[..]),
        };
        climate.iter().map(|(_, carvers)| carvers).chain(beta)
    }
}

const TILE: i32 = 16;

const TILE_SLOTS: usize = (TILE * TILE) as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceTileKey {
    pub x: i32,
    pub z: i32,
}

impl SourceTileKey {
    fn containing(source_x: i32, source_z: i32) -> Self {
        SourceTileKey {
            x: source_x.div_euclid(TILE),
            z: source_z.div_euclid(TILE),
        }
    }

    pub fn covering(span: ColumnSpan) -> impl Iterator<Item = SourceTileKey> {
        let low = Self::containing(span.min_x, span.min_z);
        let high = Self::containing(span.max_x, span.max_z);
        (low.x..=high.x).flat_map(move |x| (low.z..=high.z).map(move |z| SourceTileKey { x, z }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSpan {
    pub min_x: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_z: i32,
}

impl ColumnSpan {
    #[must_use]
    pub fn around(column: ColumnPos, reach: i32) -> Self {
        ColumnSpan {
            min_x: column.x.saturating_sub(reach),
            min_z: column.z.saturating_sub(reach),
            max_x: column.x.saturating_add(reach),
            max_z: column.z.saturating_add(reach),
        }
    }

    #[must_use]
    pub fn widened(self, reach: i32) -> Self {
        ColumnSpan {
            min_x: self.min_x.saturating_sub(reach),
            min_z: self.min_z.saturating_sub(reach),
            max_x: self.max_x.saturating_add(reach),
            max_z: self.max_z.saturating_add(reach),
        }
    }

    #[must_use]
    pub fn sources(self) -> Self {
        self.widened(SOURCE_RADIUS)
    }
}

#[derive(Clone)]
pub struct SourceTile([u16; TILE_SLOTS]);

impl SourceTile {
    pub(crate) fn empty() -> Self {
        SourceTile([0; TILE_SLOTS])
    }
}

#[derive(Clone, Default)]
pub struct SourceWindow {
    tiles: Vec<(SourceTileKey, SourceTile)>,
}

impl SourceWindow {
    pub fn push(&mut self, key: SourceTileKey, tile: SourceTile) {
        self.tiles.push((key, tile));
    }

    fn slot(&self, source_x: i32, source_z: i32) -> Option<u16> {
        let key = SourceTileKey::containing(source_x, source_z);
        let (_, tile) = self.tiles.iter().find(|(at, _)| *at == key)?;
        let at = source_x.rem_euclid(TILE) * TILE + source_z.rem_euclid(TILE);
        tile.0.get(usize::try_from(at).ok()?).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegionPos {
    pub x: i32,
    pub z: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionSlot {
    pub region: RegionPos,
    pub slot: usize,
}

pub const REGION_WIDTH: i32 = 2;

impl CarverBiomeTable {
    pub fn entry_count(&self) -> usize {
        self.biomes.lists().count()
    }

    pub fn runs(&self, kind: impl Fn(&CarverConfig) -> bool) -> bool {
        self.biomes.lists().any(|carvers| carvers.iter().any(&kind))
    }
}

impl CarverBiomeTable {
    pub fn from_climate<B: Copy + Eq + Hash>(
        climate: &ParameterList<B>,
        lookup: impl Fn(B) -> Arc<[CarverConfig]>,
    ) -> CarverBiomeTable {
        let mut resolved: HashMap<B, Arc<[CarverConfig]>> = HashMap::new();
        let values = climate.map_values(|&biome| {
            resolved
                .entry(biome)
                .or_insert_with(|| lookup(biome))
                .clone()
        });
        CarverBiomeTable {
            biomes: SourceBiomes::Climate(Box::new(values)),
            width: REGION_WIDTH,
        }
    }

    pub fn from_entries<B: Clone + Eq + Hash>(
        entries: Vec<(ParameterPoint, B)>,
        lookup: impl Fn(&B) -> Arc<[CarverConfig]>,
    ) -> Option<CarverBiomeTable> {
        if entries.is_empty() {
            return None;
        }
        let mut resolved = HashMap::new();
        let values = entries
            .into_iter()
            .map(|(point, biome)| {
                let carvers = resolved
                    .entry(biome.clone())
                    .or_insert_with(|| lookup(&biome))
                    .clone();
                (point, carvers)
            })
            .collect();
        Some(CarverBiomeTable {
            biomes: SourceBiomes::Climate(Box::new(ParameterList::new(values))),
            width: REGION_WIDTH,
        })
    }

    pub fn beta(
        source: &BiomeSource,
        lookup: impl Fn(Id<Biome>) -> Arc<[CarverConfig]>,
    ) -> Option<CarverBiomeTable> {
        let BiomeSource::Beta {
            land_biomes,
            lookup: grid,
        } = source
        else {
            return None;
        };
        Some(CarverBiomeTable {
            biomes: SourceBiomes::Beta {
                lookup: grid.clone(),
                land: land_biomes.iter().map(|id| lookup(*id)).collect(),
            },
            width: 1,
        })
    }

    #[must_use]
    pub fn with_region(mut self, width: i32) -> Option<Self> {
        let climate = matches!(self.biomes, SourceBiomes::Climate(_));
        if !climate || !(1..=Region::MAX_WIDTH).contains(&width) {
            return None;
        }
        self.width = width;
        Some(self)
    }

    #[must_use]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[must_use]
    pub fn region_of(&self, column: ColumnPos) -> RegionSlot {
        let width = self.width;
        RegionSlot {
            region: RegionPos {
                x: column.x.div_euclid(width),
                z: column.z.div_euclid(width),
            },
            slot: usize::try_from(column.x.rem_euclid(width) * width + column.z.rem_euclid(width))
                .unwrap_or_default(),
        }
    }

    #[must_use]
    pub fn region_columns(&self, region: RegionPos) -> ColumnSpan {
        let width = self.width;
        ColumnSpan {
            min_x: region.x * width,
            min_z: region.z * width,
            max_x: region.x * width + width - 1,
            max_z: region.z * width + width - 1,
        }
    }

    fn carvers_of_source<'a>(
        &'a self,
        window: &SourceWindow,
        source_x: i32,
        source_z: i32,
    ) -> &'a [CarverConfig] {
        window
            .slot(source_x, source_z)
            .map_or(&[], |slot| self.biomes.carvers(slot))
    }

    pub fn source_tile(
        &self,
        router: &NoiseRouter,
        ws: &mut Workspace,
        key: SourceTileKey,
    ) -> SourceTile {
        let volume = SampleGrid::new(
            IVec3::new(TILE, 1, TILE),
            IVec3::new(key.x * TILE * 16, 0, key.z * TILE * 16),
            IVec3::new(16, 1, 16),
        );
        let points = volume.len();
        let mut slots = [0u16; TILE_SLOTS];
        match &self.biomes {
            SourceBiomes::Climate(table) => {
                let mut values = vec![0.0f32; CLIMATE_ROOTS.len() * points];
                router.fill_climate(ws, &volume, &mut values);
                let mut cursor = table.cursor();
                for dx in 0..TILE {
                    for dz in 0..TILE {
                        let at = volume.index_unchecked(dx, 0, dz);
                        let target = TargetPoint::new(
                            values[at],
                            values[points + at],
                            values[2 * points + at],
                            values[3 * points + at],
                            values[4 * points + at],
                            values[5 * points + at],
                        );
                        if let Some(slot) = cursor.find_slot(target)
                            && let Ok(slot) = u16::try_from(slot)
                        {
                            slots[(dx * TILE + dz) as usize] = slot;
                        }
                    }
                }
            }
            SourceBiomes::Beta { lookup, .. } => {
                let roots = [TEMPERATURE, VEGETATION];
                let mut values = vec![0.0f32; roots.len() * points];
                router.fill_roots(ws, &volume, &roots, &mut values);
                for dx in 0..TILE {
                    for dz in 0..TILE {
                        let at = volume.index_unchecked(dx, 0, dz);
                        let biome =
                            beta_biome_from_climate(lookup, values[at], values[points + at]);
                        slots[(dx * TILE + dz) as usize] = biome as u16;
                    }
                }
            }
        }
        SourceTile(slots)
    }

    #[cfg(test)]
    pub fn carvers_at_for_test(&self, target: TargetPoint) -> &[CarverConfig] {
        let SourceBiomes::Climate(table) = &self.biomes else {
            panic!("only a climate table answers a climate target");
        };
        table
            .find_value(target)
            .expect("a climate table answers every target")
    }

    #[cfg(test)]
    pub fn carvers_of_source_for_test(
        &self,
        router: &NoiseRouter,
        ws: &mut Workspace,
        source_x: i32,
        source_z: i32,
    ) -> &[CarverConfig] {
        let key = SourceTileKey::containing(source_x, source_z);
        let mut window = SourceWindow::default();
        window.push(key, self.source_tile(router, ws, key));
        self.carvers_of_source(&window, source_x, source_z)
    }
}

pub struct ModernCarverBlockIds {
    uncarvable: Box<[VoxelId]>,
}

impl ModernCarverBlockIds {
    pub fn resolve(
        blocks: &BlockDefinitions,
        uncarvable: impl IntoIterator<Item = Id<Block>>,
    ) -> Self {
        let uncarvable = uncarvable
            .into_iter()
            .filter_map(|id| blocks.blocks().get(id.index()))
            .flat_map(|entry| {
                (0..entry.state_count)
                    .filter_map(move |offset| entry.state_at(offset))
                    .map(|state| VoxelId::from(state.number()))
            })
            .collect();
        ModernCarverBlockIds { uncarvable }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(uncarvable: Vec<VoxelId>) -> Self {
        ModernCarverBlockIds {
            uncarvable: uncarvable.into_boxed_slice(),
        }
    }

    #[inline]
    fn is_uncarvable(&self, state: VoxelId) -> bool {
        self.uncarvable.contains(&state)
    }
}

const PROTECTED_BLOCKS_ON_TOP: i32 = 7;

pub(crate) fn carving_mask(height: HeightContext) -> CarvingMask {
    let (bottom, top) = mask_range(height);
    CarvingMask::new(bottom, top)
}

fn mask_range(height: HeightContext) -> (i32, i32) {
    (
        height.min_y + 1,
        height.min_y + height.depth - 1 - PROTECTED_BLOCKS_ON_TOP,
    )
}

pub(crate) fn carve_sources(
    water: impl Fn() -> WaterMask,
    chunk_x: i32,
    chunk_z: i32,
    world_seed: i64,
    biomes: &CarverBiomeTable,
    window: &SourceWindow,
    height: HeightContext,
) -> CarvingMask {
    let mut mask = carving_mask(height);
    let no_water = WaterMask::default();
    let mut beta_water = None;

    for source_x in (chunk_x - SOURCE_RADIUS)..=(chunk_x + SOURCE_RADIUS) {
        for source_z in (chunk_z - SOURCE_RADIUS)..=(chunk_z + SOURCE_RADIUS) {
            let carvers = biomes.carvers_of_source(window, source_x, source_z);
            for (index, config) in carvers.iter().enumerate() {
                if matches!(config, CarverConfig::BetaCave) {
                    let seed = beta_chunk_seed(world_seed, source_x, source_z);
                    carve_beta_caves(
                        chunk_x,
                        chunk_z,
                        source_x,
                        source_z,
                        beta_water.get_or_insert_with(&water),
                        &mut mask,
                        &mut LegacyRandom::new(seed as u64),
                    );
                } else {
                    carve_source_into(
                        config,
                        index,
                        world_seed,
                        height,
                        &mut SingleColumn::new(chunk_x, chunk_z, &no_water, &mut mask),
                        source_x,
                        source_z,
                    );
                }
            }
        }
    }
    mask
}

pub(crate) fn carve_region(
    region: RegionPos,
    world_seed: i64,
    biomes: &CarverBiomeTable,
    window: &SourceWindow,
    height: HeightContext,
) -> Box<[CarvingMask]> {
    let width = biomes.width;
    let columns = biomes.region_columns(region);
    let mut masks: Box<[CarvingMask]> = (0..width * width).map(|_| carving_mask(height)).collect();
    let Some(mut target) = usize::try_from(width)
        .ok()
        .and_then(NonZeroUsize::new)
        .and_then(|side| Region::new(columns.min_x, columns.min_z, side, &mut masks))
    else {
        return masks;
    };
    let sources = columns.sources();
    for source_x in sources.min_x..=sources.max_x {
        for source_z in sources.min_z..=sources.max_z {
            let carvers = biomes.carvers_of_source(window, source_x, source_z);
            for (index, config) in carvers.iter().enumerate() {
                carve_source_into(
                    config,
                    index,
                    world_seed,
                    height,
                    &mut target,
                    source_x,
                    source_z,
                );
            }
        }
    }
    masks
}

pub struct TerrainCarving<'a, 'f> {
    pub mask: &'a CarvingMask,
    pub ids: &'a ModernCarverBlockIds,
    pub fluid: &'a mut FluidField<'f>,
    pub router: &'a NoiseRouter,
    pub ws: Workspace,
    pub block_x: i32,
    pub block_z: i32,
}

impl<'a, 'f> TerrainCarving<'a, 'f> {
    pub fn new(
        mask: &'a CarvingMask,
        ids: &'a ModernCarverBlockIds,
        fluid: &'a mut FluidField<'f>,
        router: &'a NoiseRouter,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Self {
        Self {
            mask,
            ids,
            fluid,
            router,
            ws: Workspace::new(),
            block_x: chunk_x * 16,
            block_z: chunk_z * 16,
        }
    }

    #[inline]
    pub fn is_carved(&self, x: i32, y: i32, z: i32) -> bool {
        self.mask.contains(x, y, z)
    }

    #[inline]
    #[must_use]
    pub fn highest_carved(&self, x: i32, z: i32, bottom: i32, top: i32) -> Option<i32> {
        self.mask.highest_carved(x, z, bottom, top)
    }

    pub fn substance(&mut self, x: i32, y: i32, z: i32, block: Option<VoxelId>) -> Option<VoxelId> {
        if !self.is_carved(x, y, z) || block.is_some_and(|block| self.ids.is_uncarvable(block)) {
            return None;
        }
        let mut barrier = point_barrier(self.router, &mut self.ws);
        self.fluid
            .substance_settled(self.block_x + x, y, self.block_z + z, 0.0, &mut barrier)
    }
}

#[cfg(test)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::too_many_arguments,
        reason = "independent inputs of one chunk's carving"
    )
)]
pub fn apply_modern_carvers(
    column: &mut ColumnBlocks,
    chunk_x: i32,
    chunk_z: i32,
    world_seed: i64,
    router: &NoiseRouter,
    ws: &mut Workspace,
    biomes: &CarverBiomeTable,
    height: HeightContext,
    ids: &ModernCarverBlockIds,
    fluid: &mut FluidField<'_>,
) {
    use crate::generation_planner::{ColumnCarving, GenerationPlanner, PlanCarving, PlanInputs};
    let inputs = PlanInputs {
        router,
        world_seed,
        height,
        carving: PlanCarving::Regions(biomes),
        structures: None,
    };
    let plan = GenerationPlanner::default().plan_now(&inputs, ColumnPos::new(chunk_x, chunk_z), ws);
    let mask = match plan.map(|plan| plan.carving) {
        Some(ColumnCarving::Mask(mask)) => mask,
        _ => carving_mask(height),
    };
    carve_unsurfaced(
        column,
        &mut TerrainCarving::new(&mask, ids, fluid, router, chunk_x, chunk_z),
    );
}

pub fn carve_unsurfaced(column: &mut ColumnBlocks, carving: &mut TerrainCarving<'_, '_>) {
    let router = carving.router;
    let open = [
        VoxelId::default(),
        router.default_fluid_state,
        router.water_state,
        router.lava_state(),
    ];
    let mask = carving.mask;
    mask.visit(|x, z, bottom_y, top_y| {
        for y in (bottom_y..=top_y).rev() {
            let Some(state) = column.get(x, y, z) else {
                continue;
            };
            if open.contains(&state) {
                continue;
            }
            if let Some(substance) = carving.substance(x, y, z, Some(state)) {
                column.set(x, y, z, substance);
            }
        }
    });
}

pub fn whole_climate_space() -> ParameterPoint {
    let full = mcrs_minecraft_biome::climate::Parameter::span(-2.0, 2.0);
    ParameterPoint {
        temperature: full,
        humidity: full,
        continentalness: full,
        erosion: full,
        depth: full,
        weirdness: full,
        offset: 0,
    }
}
