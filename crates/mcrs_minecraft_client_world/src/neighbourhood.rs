use std::sync::Arc;

use mcrs_voxel::ColumnPos;

use crate::column::Column;
use crate::columns::{Columns, column_volume};
use crate::extent::Extent;

pub struct Neighbourhood {
    extent: Option<Extent>,
    origin: ColumnPos,
    columns: [Option<Arc<Column>>; 9],
}

impl Neighbourhood {
    pub(crate) fn new(
        extent: Option<Extent>,
        origin: ColumnPos,
        columns: [Option<Arc<Column>>; 9],
    ) -> Neighbourhood {
        Neighbourhood {
            extent,
            origin,
            columns,
        }
    }
}

impl Columns for Neighbourhood {
    fn extent(&self) -> Option<Extent> {
        self.extent
    }

    #[inline]
    fn column(&self, sx: i32, sz: i32) -> Option<&Column> {
        let (dx, dz) = (sx - self.origin.x + 1, sz - self.origin.z + 1);
        if !(0..3).contains(&dx) || !(0..3).contains(&dz) {
            return None;
        }
        self.columns.get((dz * 3 + dx) as usize)?.as_deref()
    }
}

column_volume!(Neighbourhood);
