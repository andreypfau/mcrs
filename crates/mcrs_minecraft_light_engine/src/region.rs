use mcrs_minecraft_core::BoundingBox;
use mcrs_voxel::{BlockPos, SectionPos};

pub const INFLUENCE_RADIUS: i32 = 15;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Change {
    Rewrite,
    Load,
    Raise,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum SectionErase {
    None,
    All,
    Partial,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Influence {
    pub core: BoundingBox,
    pub(crate) change: Change,
}

impl Influence {
    pub fn new(core: BoundingBox) -> Self {
        Self {
            core,
            change: Change::Rewrite,
        }
    }

    pub(crate) fn loaded(section: SectionPos) -> Self {
        Self {
            core: BoundingBox::of_section(section),
            change: Change::Load,
        }
    }

    pub(crate) fn raised(core: BoundingBox) -> Self {
        Self {
            core,
            change: Change::Raise,
        }
    }

    pub fn around(pos: BlockPos) -> Self {
        Self::new(BoundingBox::point(pos))
    }

    pub fn contains(&self, pos: BlockPos) -> bool {
        self.core.distance_to(pos) <= INFLUENCE_RADIUS
    }

    pub fn bounds(&self) -> BoundingBox {
        self.core.inflated(INFLUENCE_RADIUS)
    }
}

#[derive(Clone, Debug)]
pub enum ErasePlan {
    Everything(BoundingBox),
    Selective(Regions),
    Inserted(Insertion),
}

impl ErasePlan {
    pub fn covers(&self, pos: BlockPos) -> bool {
        match self {
            ErasePlan::Everything(bounds) => bounds.is_inside(pos),
            ErasePlan::Selective(regions) => regions.contains(pos),
            ErasePlan::Inserted(_) => false,
        }
    }

    pub fn meets(&self, section: BoundingBox) -> SectionErase {
        match self {
            ErasePlan::Everything(bounds) => {
                if bounds.contains(section) {
                    SectionErase::All
                } else if bounds.intersects(section) {
                    SectionErase::Partial
                } else {
                    SectionErase::None
                }
            }
            ErasePlan::Selective(regions) => regions.meets(section),
            ErasePlan::Inserted(insertion) => insertion.meets(section),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Insertion {
    loaded: Vec<BoundingBox>,
    raised: Vec<BoundingBox>,
}

impl Insertion {
    fn meets(&self, section: BoundingBox) -> SectionErase {
        if self.loaded.iter().any(|loaded| loaded.contains(section)) {
            SectionErase::All
        } else {
            SectionErase::None
        }
    }

    pub(crate) fn raises(&self, section: BoundingBox) -> bool {
        self.raised.iter().any(|raised| raised.intersects(section))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Regions {
    influences: Vec<Influence>,
}

impl Regions {
    pub fn push(&mut self, influence: Influence) {
        self.influences.push(influence);
    }

    pub fn bounds(&self) -> Option<BoundingBox> {
        self.influences
            .iter()
            .map(Influence::bounds)
            .reduce(BoundingBox::union)
    }

    pub fn erase_plan(self, area_cells: u64, influenced: BoundingBox) -> ErasePlan {
        if self
            .influences
            .iter()
            .all(|influence| influence.change != Change::Rewrite)
        {
            let mut insertion = Insertion::default();
            for influence in &self.influences {
                match influence.change {
                    Change::Load => insertion.loaded.push(influence.core),
                    Change::Raise => insertion.raised.push(influence.core),
                    Change::Rewrite => {}
                }
            }
            return ErasePlan::Inserted(insertion);
        }
        let marking_cost: u64 = self
            .influences
            .iter()
            .map(|influence| influence.bounds().cells())
            .sum();
        if marking_cost >= area_cells {
            ErasePlan::Everything(influenced)
        } else {
            ErasePlan::Selective(self)
        }
    }

    fn contains(&self, pos: BlockPos) -> bool {
        self.influences.iter().any(|i| i.contains(pos))
    }

    fn meets(&self, section: BoundingBox) -> SectionErase {
        let mut touched = false;
        for influence in &self.influences {
            if !influence.bounds().intersects(section) {
                continue;
            }
            if section.corners().iter().all(|&c| influence.contains(c)) {
                return SectionErase::All;
            }
            touched = true;
        }
        if touched {
            SectionErase::Partial
        } else {
            SectionErase::None
        }
    }
}
