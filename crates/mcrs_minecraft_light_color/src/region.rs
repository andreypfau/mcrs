use mcrs_minecraft_chunk::VoxelId;
use mcrs_minecraft_core::Direction;
use mcrs_minecraft_light_engine::block::LightRegistry;
use mcrs_minecraft_light_engine::level::LightBounds;
use mcrs_minecraft_volume::{BlockVolume, SectionBlocks};
use mcrs_voxel::{BlockPos, LocalPos, SectionPos};

use crate::colors::{LightColors, LightType};

pub const REACH: i32 = 14;

pub const EAST_FACE: u8 = 1 << 0;
pub const UP_FACE: u8 = 1 << 1;
pub const SOUTH_FACE: u8 = 1 << 2;

pub fn section_output(section: SectionPos) -> (BlockPos, i32) {
    let size = SectionPos::SIZE as i32;
    (
        BlockPos::new(
            section.x * size - 1,
            section.y * size - 1,
            section.z * size - 1,
        ),
        size + 2,
    )
}

pub struct Region {
    pub min: BlockPos,
    pub size: i32,
    pub blocks: Box<[VoxelId]>,
}

impl Region {
    pub fn new(
        output_min: BlockPos,
        output_size: i32,
        bounds: LightBounds,
        registry: &LightRegistry,
        blocks: &impl BlockVolume,
    ) -> Region {
        let min = BlockPos::new(
            output_min.x - REACH,
            output_min.y - REACH,
            output_min.z - REACH,
        );
        Region::covering(min, output_size + 2 * REACH, bounds, registry, blocks)
    }

    pub fn covering(
        min: BlockPos,
        size: i32,
        bounds: LightBounds,
        registry: &LightRegistry,
        blocks: &impl BlockVolume,
    ) -> Region {
        let max = BlockPos::new(min.x + size - 1, min.y + size - 1, min.z + size - 1);
        let mut region = Region {
            min,
            size,
            blocks: vec![VoxelId(0); (size * size * size) as usize].into_boxed_slice(),
        };

        let (low, high) = (SectionPos::from(min), SectionPos::from(max));
        let width = SectionPos::SIZE as i32;
        for sy in low.y..=high.y {
            for sz in low.z..=high.z {
                for sx in low.x..=high.x {
                    let section = SectionPos::new(sx, sy, sz);
                    let source = if sy < bounds.min_section_y || sy > bounds.max_section_y {
                        Err(registry.outside())
                    } else {
                        blocks.section(section).map_err(|_| registry.unloaded())
                    };
                    let base = BlockPos::new(sx * width, sy * width, sz * width);
                    region.fill_section(base, max, source);
                }
            }
        }
        region
    }

    #[inline]
    fn fill_section(
        &mut self,
        base: BlockPos,
        max: BlockPos,
        source: Result<impl SectionBlocks, VoxelId>,
    ) {
        let min = self.min;
        let width = SectionPos::SIZE as i32;
        for y in base.y.max(min.y)..(base.y + width).min(max.y + 1) {
            for z in base.z.max(min.z)..(base.z + width).min(max.z + 1) {
                for x in base.x.max(min.x)..(base.x + width).min(max.x + 1) {
                    let block = match source {
                        Ok(ref cells) => {
                            let local = (x - base.x) | (z - base.z) << 4 | (y - base.y) << 8;
                            cells.get(LocalPos::from_index(local as usize)).into()
                        }
                        Err(filler) => filler,
                    };
                    let index = self.index(x - min.x, y - min.y, z - min.z);
                    if let Some(cell) = self.blocks.get_mut(index) {
                        *cell = block;
                    }
                }
            }
        }
    }

    #[inline]
    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (x + self.size * (z + self.size * y)) as usize
    }

    pub fn cell_count(&self) -> usize {
        self.blocks.len()
    }
}

pub struct EdgeCosts {
    pub entry: Box<[u8]>,
    pub veto: Box<[u8]>,
}

impl EdgeCosts {
    pub fn new(region: &Region, registry: &LightRegistry) -> EdgeCosts {
        let cells = region.cell_count();
        let size = region.size as usize;
        let mut costs = EdgeCosts {
            entry: vec![0u8; cells].into_boxed_slice(),
            veto: vec![0u8; cells].into_boxed_slice(),
        };

        for y in 0..size {
            for z in 0..size {
                for x in 0..size {
                    let here = x + size * (z + size * y);
                    let faces = [
                        Face {
                            bit: EAST_FACE,
                            dir: Direction::East,
                            inside: x + 1 < size,
                            stride: 1,
                        },
                        Face {
                            bit: UP_FACE,
                            dir: Direction::Up,
                            inside: y + 1 < size,
                            stride: size * size,
                        },
                        Face {
                            bit: SOUTH_FACE,
                            dir: Direction::South,
                            inside: z + 1 < size,
                            stride: size,
                        },
                    ];
                    for face in faces {
                        costs.edge(region, registry, here, face);
                    }
                }
            }
        }

        costs
    }

    #[inline]
    fn edge(&mut self, region: &Region, registry: &LightRegistry, here: usize, face: Face) {
        if !face.inside {
            return;
        }
        let Face { bit, dir, .. } = face;
        let there = here + face.stride;
        let (Some(&a), Some(&b)) = (region.blocks.get(here), region.blocks.get(there)) else {
            return;
        };
        let forward = registry.attenuation(a, b, dir);
        let backward = registry.attenuation(b, a, dir.opposite());
        debug_assert_eq!(
            forward.is_none(),
            backward.is_none(),
            "the shape veto between {a:?} and {b:?} depends on direction"
        );
        match forward {
            None => {
                if let Some(veto) = self.veto.get_mut(here) {
                    *veto |= bit;
                }
            }
            Some(cost) => self.record(there, cost),
        }
        if let Some(cost) = backward {
            self.record(here, cost);
        }
    }

    #[inline]
    fn record(&mut self, cell: usize, cost: u8) {
        let Some(entry) = self.entry.get_mut(cell) else {
            return;
        };
        debug_assert!(
            *entry == 0 || *entry == cost,
            "entering a block costs {} from one side and {cost} from another",
            *entry
        );
        *entry = cost;
    }
}

struct Face {
    bit: u8,
    dir: Direction,
    inside: bool,
    stride: usize,
}

pub struct Palette {
    pub types: Vec<LightType>,
}

impl Palette {
    pub fn of(region: &Region, registry: &LightRegistry, colours: &LightColors) -> Palette {
        let mut present = [false; 256];
        for &id in &region.blocks {
            if !registry.emission(id).is_zero()
                && let Some(present) = present.get_mut(colours.light_type(id).0 as usize)
            {
                *present = true;
            }
        }
        let types = (0..=u8::MAX)
            .zip(present)
            .filter_map(|(t, present)| present.then_some(LightType(t)))
            .collect();
        Palette { types }
    }

    pub fn lane(&self, t: LightType) -> Option<usize> {
        self.types.binary_search(&t).ok()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seed {
    pub light_type: LightType,
    pub emission: u8,
}

pub struct SectionBricks {
    pub entry: Box<[u8]>,
    pub veto: Box<[u8]>,
    pub seeds: Box<[Seed]>,
}

pub fn section_bricks(
    section: SectionPos,
    bounds: LightBounds,
    registry: &LightRegistry,
    colours: &LightColors,
    blocks: &impl BlockVolume,
) -> SectionBricks {
    let (min, size) = section_output(section);
    let region = Region::covering(min, size, bounds, registry, blocks);
    let costs = EdgeCosts::new(&region, registry);
    let mut bricks = SectionBricks {
        entry: vec![0; SectionPos::VOLUME].into_boxed_slice(),
        veto: vec![0; SectionPos::VOLUME].into_boxed_slice(),
        seeds: vec![Seed::default(); SectionPos::VOLUME].into_boxed_slice(),
    };
    let cells = bricks
        .entry
        .iter_mut()
        .zip(bricks.veto.iter_mut())
        .zip(bricks.seeds.iter_mut())
        .enumerate();
    for (local, ((entry, veto), seed)) in cells {
        let (x, z, y) = (local & 15, local >> 4 & 15, local >> 8);
        let cell = region.index(1 + x as i32, 1 + y as i32, 1 + z as i32);
        let (Some(&id), Some(&cell_entry), Some(&cell_veto)) = (
            region.blocks.get(cell),
            costs.entry.get(cell),
            costs.veto.get(cell),
        ) else {
            continue;
        };
        *entry = cell_entry;
        *veto = cell_veto;
        let emission = registry.emission(id);
        if !emission.is_zero() {
            *seed = Seed {
                light_type: colours.light_type(id),
                emission: emission.get(),
            };
        }
    }
    bricks
}
