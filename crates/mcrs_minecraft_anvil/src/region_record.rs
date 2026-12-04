use mcrs_voxel::ColumnPos;

use crate::record_payload::RecordPayload;

#[derive(Clone, Copy, Debug)]
pub struct RegionRecord<'a> {
    pub pos: ColumnPos,
    pub payload: &'a RecordPayload,
}
