use mcrs_minecraft_physics::CollisionSection;
use mcrs_minecraft_physics::CollisionTable;
use mcrs_minecraft_physics::CollisionWorld;
use mcrs_minecraft_physics::SectionLookup;
use mcrs_minecraft_physics::SectionMasks;
use mcrs_minecraft_physics::WorldBorder;
use mcrs_voxel::BlockPos;
use mcrs_voxel::BlockStateId;
use mcrs_voxel::LocalPos;
use mcrs_voxel::SectionPos;

pub struct DenseSection {
    states: Box<[BlockStateId; 4096]>,
    masks: SectionMasks,
}

impl DenseSection {
    fn air() -> Self {
        Self {
            states: Box::new([BlockStateId::AIR; 4096]),
            masks: SectionMasks::EMPTY,
        }
    }
}

pub struct DenseWorld {
    radius: i32,
    sections: Vec<DenseSection>,
    air: DenseSection,
}

impl DenseWorld {
    pub fn new(radius: i32) -> Self {
        let side = (2 * radius).max(0) as usize;
        Self {
            radius,
            sections: (0..side * side).map(|_| DenseSection::air()).collect(),
            air: DenseSection::air(),
        }
    }

    fn side(&self) -> i32 {
        2 * self.radius
    }

    fn section_index(&self, section_x: i32, section_z: i32) -> Option<usize> {
        let x = section_x + self.radius;
        let z = section_z + self.radius;
        if (0..self.side()).contains(&x) && (0..self.side()).contains(&z) {
            Some((z * self.side() + x) as usize)
        } else {
            None
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "the assert proves the section index and the local index are in range"
    )]
    pub fn set(&mut self, at: BlockPos, state: BlockStateId) {
        let index = self.section_index(at.x.div_euclid(16), at.z.div_euclid(16));
        assert!(
            index.is_some() && (0..16).contains(&at.y),
            "block {at:?} is outside the dense world of radius {}",
            self.radius
        );
        if let Some(index) = index {
            self.sections[index].states[LocalPos::from(at).index()] = state;
        }
    }

    pub fn fill(&mut self, min: BlockPos, max: BlockPos, state: BlockStateId) {
        for z in min.z..=max.z {
            for y in min.y..=max.y {
                for x in min.x..=max.x {
                    self.set(BlockPos::new(x, y, z), state);
                }
            }
        }
    }

    pub fn build_masks(&mut self, table: &CollisionTable) {
        for section in &mut self.sections {
            section.masks =
                SectionMasks::from_states(table, |local| match section.states.get(local.index()) {
                    Some(state) => *state,
                    None => BlockStateId::AIR,
                });
        }
    }
}

impl CollisionSection for &DenseSection {
    fn masks(&self) -> Option<&SectionMasks> {
        Some(&self.masks)
    }

    fn state(&self, at: LocalPos) -> BlockStateId {
        self.states
            .get(at.index())
            .copied()
            .unwrap_or(BlockStateId::AIR)
    }
}

impl CollisionWorld for DenseWorld {
    type Section<'a> = &'a DenseSection;

    fn section(&self, at: SectionPos) -> SectionLookup<&DenseSection> {
        let origin = at.min_block();
        if origin.y + 15 < -64 || origin.y > 319 {
            return SectionLookup::Outside;
        }
        let found = if at.y == 0 {
            self.section_index(at.x, at.z)
                .and_then(|index| self.sections.get(index))
        } else {
            None
        };
        SectionLookup::Loaded(found.unwrap_or(&self.air))
    }

    fn border(&self) -> Option<&WorldBorder> {
        None
    }
}
