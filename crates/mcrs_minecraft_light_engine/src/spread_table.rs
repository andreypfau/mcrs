use rayon::prelude::*;

use mcrs_minecraft_chunk::{PalettedContainer, VoxelId};
use mcrs_minecraft_core::Direction;
use mcrs_voxel::{BlockStateId, SectionPos};

use crate::SectionBlocks;
use crate::block::LightRegistry;
use crate::field::{BlockSnapshot, CellIndex, FieldLayout, LOCAL_BITS, LOCAL_MASK, SectionSource};

const NO_SECTION: u32 = u32::MAX;
const PARALLEL_DENSE_LIMIT: usize = 8;

#[derive(Clone, Copy)]
enum SectionCells {
    Uniform(u8),
    Dense(u32),
}

#[derive(Clone, Copy)]
struct SectionEntry {
    cells: SectionCells,
    neighbours: [u32; 6],
}

pub struct SpreadTable {
    sections: Vec<SectionEntry>,
    dense: Vec<u8>,
}

impl SpreadTable {
    pub fn new(layout: &FieldLayout, blocks: &BlockSnapshot, registry: &LightRegistry) -> Self {
        let mut sections = Vec::with_capacity(layout.section_count());
        let mut dense_sources: Vec<&SectionBlocks> = Vec::new();
        let bounds = layout.section_box();
        let dim_x = (bounds.max.x - bounds.min.x + 1) as u32;
        let dim_y = (bounds.max.y - bounds.min.y + 1) as u32;
        let dim_z = (bounds.max.z - bounds.min.z + 1) as u32;
        let (stride_z, stride_y) = (dim_x, dim_x * dim_z);
        let (mut x, mut y, mut z) = (0u32, 0u32, 0u32);
        for section_index in 0..layout.section_count() {
            let index = section_index as u32;
            let cells = match blocks.section(section_index) {
                Some(SectionSource::Loaded(loaded)) => match &loaded.0 {
                    PalettedContainer::Homogeneous(block) => {
                        SectionCells::Uniform(registry.packed(VoxelId::from(*block)))
                    }
                    PalettedContainer::Heterogeneous(data) => {
                        let mut packed = data
                            .palette
                            .iter()
                            .map(|block| registry.packed(VoxelId::from(*block)));
                        let first = packed.next();
                        if let Some(first) = first
                            && packed.all(|other| other == first)
                        {
                            SectionCells::Uniform(first)
                        } else {
                            let slot = dense_sources.len() * SectionPos::VOLUME;
                            dense_sources.push(loaded);
                            SectionCells::Dense(slot as u32)
                        }
                    }
                },
                Some(SectionSource::Open(block) | SectionSource::Absent(block)) => {
                    SectionCells::Uniform(registry.packed(*block))
                }
                None => SectionCells::Uniform(registry.packed(registry.unloaded())),
            };
            let neighbours = [
                if y > 0 { index - stride_y } else { NO_SECTION },
                if y + 1 < dim_y {
                    index + stride_y
                } else {
                    NO_SECTION
                },
                if z > 0 { index - stride_z } else { NO_SECTION },
                if z + 1 < dim_z {
                    index + stride_z
                } else {
                    NO_SECTION
                },
                if x > 0 { index - 1 } else { NO_SECTION },
                if x + 1 < dim_x { index + 1 } else { NO_SECTION },
            ];
            x += 1;
            if x == dim_x {
                x = 0;
                z += 1;
                if z == dim_z {
                    z = 0;
                    y += 1;
                }
            }
            sections.push(SectionEntry { cells, neighbours });
        }

        let mut dense = vec![0u8; dense_sources.len() * SectionPos::VOLUME];
        let fill = |(out, source): (&mut [u8], &&SectionBlocks)| {
            if let PalettedContainer::Heterogeneous(data) = &source.0 {
                let cube: &[BlockStateId] = data.cube.as_flattened().as_flattened();
                for (cell, block) in out.iter_mut().zip(cube) {
                    *cell = registry.packed(VoxelId::from(*block));
                }
            }
        };
        if dense_sources.len() >= PARALLEL_DENSE_LIMIT {
            dense
                .par_chunks_mut(SectionPos::VOLUME)
                .zip(dense_sources.par_iter())
                .for_each(fill);
        } else {
            for pair in dense.chunks_mut(SectionPos::VOLUME).zip(&dense_sources) {
                fill(pair);
            }
        }
        Self { sections, dense }
    }

    #[inline]
    pub fn packed(&self, index: CellIndex) -> Option<u8> {
        let entry = self.sections.get((index >> LOCAL_BITS) as usize)?;
        match entry.cells {
            SectionCells::Uniform(packed) => Some(packed),
            SectionCells::Dense(base) => self
                .dense
                .get(base as usize + (index & LOCAL_MASK) as usize)
                .copied(),
        }
    }

    #[inline]
    pub fn step(&self, index: CellIndex, dir: Direction) -> Option<CellIndex> {
        let shift = match dir.id() >> 1 {
            0 => 8,
            1 => 4,
            _ => 0,
        };
        let forward = dir.id() & 1 == 1;
        let local = (index >> shift) & 15;
        if local != if forward { 15 } else { 0 } {
            let cell = 1u32 << shift;
            return Some(if forward { index + cell } else { index - cell });
        }
        let entry = self.sections.get((index >> LOCAL_BITS) as usize)?;
        let neighbour = *entry.neighbours.get(dir.id())?;
        (neighbour != NO_SECTION)
            .then(|| (neighbour << LOCAL_BITS) | ((index & LOCAL_MASK) ^ (15 << shift)))
    }
}

#[cfg(test)]
mod tests {
    use mcrs_minecraft_core::BoundingBox;
    use mcrs_voxel::BlockPos;

    use crate::block::{LightProperties, SpecialBlocks};
    use crate::field::block_in;

    use super::*;

    fn fixture() -> (FieldLayout, SpreadTable) {
        let layout = FieldLayout::covering(BoundingBox {
            min: BlockPos::new(0, 0, 0),
            max: BlockPos::new(47, 47, 47),
        });
        let registry = LightRegistry::new(
            vec![LightProperties::AIR, LightProperties::SOLID],
            SpecialBlocks {
                unloaded: VoxelId(1),
                outside: VoxelId(0),
            },
        );
        let sections = (0..layout.section_count())
            .map(|_| SectionSource::Open(VoxelId(0)))
            .collect();
        let table = SpreadTable::new(&layout, &BlockSnapshot::new(&layout, sections), &registry);
        (layout, table)
    }

    fn index_of(layout: &FieldLayout, pos: BlockPos) -> CellIndex {
        let section = SectionPos::from(pos);
        let index = (0..layout.section_count())
            .find(|&i| layout.section_pos(i) == section)
            .unwrap_or_default();
        layout.section_base(index) | mcrs_voxel::LocalPos::from(pos).index() as CellIndex
    }

    fn block_of(layout: &FieldLayout, index: CellIndex) -> BlockPos {
        block_in(
            layout.section_pos((index >> LOCAL_BITS) as usize),
            mcrs_voxel::LocalPos::from_index((index & LOCAL_MASK) as usize),
        )
    }

    #[test]
    fn a_step_moves_one_block_along_its_own_axis_inside_and_across_a_section_seam() {
        let (layout, table) = fixture();
        let inside = Direction::all().map(|dir| (BlockPos::new(20, 20, 20), dir));
        let across_a_seam = [
            (BlockPos::new(15, 20, 20), Direction::East),
            (BlockPos::new(16, 20, 20), Direction::West),
            (BlockPos::new(20, 15, 20), Direction::Up),
            (BlockPos::new(20, 16, 20), Direction::Down),
            (BlockPos::new(20, 20, 15), Direction::South),
            (BlockPos::new(20, 20, 16), Direction::North),
        ];
        for (start, dir) in inside.into_iter().chain(across_a_seam) {
            let stepped = table.step(index_of(&layout, start), dir);
            let expected = BlockPos::new(
                start.x + dir.normal().x,
                start.y + dir.normal().y,
                start.z + dir.normal().z,
            );
            assert_eq!(
                stepped.map(|index| block_of(&layout, index)),
                Some(expected),
                "{start:?} {dir:?}"
            );
        }
    }

    #[test]
    fn a_step_off_the_area_has_no_cell() {
        let (layout, table) = fixture();
        let edges = [
            (BlockPos::new(0, 20, 20), Direction::West),
            (BlockPos::new(47, 20, 20), Direction::East),
            (BlockPos::new(20, 47, 20), Direction::Up),
            (BlockPos::new(20, 0, 20), Direction::Down),
            (BlockPos::new(20, 20, 0), Direction::North),
            (BlockPos::new(20, 20, 47), Direction::South),
        ];
        for (start, dir) in edges {
            assert_eq!(
                table.step(index_of(&layout, start), dir),
                None,
                "{start:?} {dir:?}"
            );
        }
    }
}
