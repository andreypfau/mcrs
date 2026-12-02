use glam::IVec3;

const COLUMN_WIDTH: i32 = 16;

#[derive(Clone, Copy)]
pub(crate) struct VeinGrid {
    cell: IVec3,
    size: IVec3,
}

impl VeinGrid {
    pub(crate) fn cells(cell: IVec3, height: u32) -> Option<Self> {
        let height = i32::try_from(height).ok().filter(|height| *height > 0)?;
        if cell.cmple(IVec3::ZERO).any()
            || COLUMN_WIDTH % cell.x != 0
            || COLUMN_WIDTH % cell.z != 0
            || height % cell.y != 0
        {
            return None;
        }
        Some(Self {
            cell,
            size: IVec3::new(COLUMN_WIDTH, height, COLUMN_WIDTH) / cell,
        })
    }

    pub(crate) fn column(height: u32) -> Self {
        let height = i32::try_from(height).unwrap_or(i32::MAX).max(1);
        Self {
            cell: IVec3::new(COLUMN_WIDTH, height, COLUMN_WIDTH),
            size: IVec3::ONE,
        }
    }

    #[inline]
    pub(crate) fn cell(&self) -> IVec3 {
        self.cell
    }

    #[inline]
    pub(crate) fn size(&self) -> IVec3 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_grid_needs_a_positive_cell_that_tiles_the_column() {
        let cases = [
            (IVec3::new(4, 8, 4), 384, Some(IVec3::new(4, 48, 4))),
            (IVec3::new(4, 8, 4), 0, None),
            (IVec3::new(0, 8, 0), 384, None),
            (IVec3::new(4, 0, 4), 384, None),
            (IVec3::new(-4, 8, -4), 384, None),
            (IVec3::new(3, 8, 3), 384, None),
            (IVec3::new(4, 5, 4), 384, None),
        ];
        for (cell, height, size) in cases {
            assert_eq!(
                VeinGrid::cells(cell, height).map(|grid| grid.size()),
                size,
                "{cell} over {height}"
            );
        }
        assert!(VeinGrid::column(0).cell().y > 0, "the column cell divides");
    }
}
