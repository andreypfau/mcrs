use mcrs_minecraft_chunk::VoxelId;
use mcrs_voxel::SectionPos;

const WORD_BITS: usize = u64::BITS as usize;
const WORDS: usize = SectionPos::VOLUME / WORD_BITS;
const RING_SLOTS: usize = 9;

struct SectionCube {
    written: [u64; WORDS],
    ids: [VoxelId; SectionPos::VOLUME],
}

impl SectionCube {
    fn new() -> Box<Self> {
        Box::new(Self {
            written: [0; WORDS],
            ids: [VoxelId(0); SectionPos::VOLUME],
        })
    }

    #[inline]
    fn get(&self, index: usize) -> Option<VoxelId> {
        let word = self.written.get(index / WORD_BITS)?;
        if word >> (index % WORD_BITS) & 1 == 0 {
            return None;
        }
        self.ids.get(index).copied()
    }

    #[inline]
    fn replace(&mut self, index: usize, value: VoxelId) -> Option<VoxelId> {
        let word = self.written.get_mut(index / WORD_BITS)?;
        let slot = self.ids.get_mut(index)?;
        let bit = 1u64 << (index % WORD_BITS);
        let previous = (*word & bit != 0).then_some(*slot);
        *word |= bit;
        *slot = value;
        previous
    }

    fn written_count(&self) -> usize {
        self.written
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }
}

#[derive(Default)]
pub struct RingCubes {
    pool: Vec<Box<SectionCube>>,
    tables: [Vec<Option<Box<SectionCube>>>; RING_SLOTS],
}

impl RingCubes {
    pub fn begin(&mut self, sections: usize) {
        for table in &mut self.tables {
            for entry in table.iter_mut() {
                if let Some(mut cube) = entry.take() {
                    cube.written = [0; WORDS];
                    self.pool.push(cube);
                }
            }
            table.resize_with(sections, || None);
        }
    }

    #[inline]
    pub(crate) fn get(&self, slot: usize, section: usize, index: usize) -> Option<VoxelId> {
        self.tables.get(slot)?.get(section)?.as_ref()?.get(index)
    }

    #[inline]
    pub(crate) fn replace(
        &mut self,
        slot: usize,
        section: usize,
        index: usize,
        value: VoxelId,
    ) -> Option<VoxelId> {
        let entry = self.tables.get_mut(slot)?.get_mut(section)?;
        if entry.is_none() {
            *entry = Some(self.pool.pop().unwrap_or_else(SectionCube::new));
        }
        entry.as_mut()?.replace(index, value)
    }

    pub(crate) fn drain_writes(&mut self, slot: usize) -> Vec<(u32, VoxelId)> {
        let Some(table) = self.tables.get_mut(slot) else {
            return Vec::new();
        };
        let total = table
            .iter()
            .flatten()
            .map(|cube| cube.written_count())
            .sum();
        let mut writes = Vec::with_capacity(total);
        for (section, entry) in table.iter_mut().enumerate() {
            let Some(mut cube) = entry.take() else {
                continue;
            };
            for (word_index, &word) in cube.written.iter().enumerate() {
                let mut bits = word;
                while bits != 0 {
                    let index = word_index * WORD_BITS + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if let Some(&id) = cube.ids.get(index) {
                        writes.push(((section * SectionPos::VOLUME + index) as u32, id));
                    }
                }
            }
            cube.written = [0; WORDS];
            self.pool.push(cube);
        }
        writes
    }
}
