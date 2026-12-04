use mcrs_voxel::ColumnPos;

use crate::sector_record::Record;

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedRecord {
    pub(crate) slot: usize,
    pub(crate) pos: ColumnPos,
    pub(crate) record: Record,
    pub(crate) stored: Stored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    InRegion,
    External,
}
