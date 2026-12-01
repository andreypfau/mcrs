use glam::IVec3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct CellGeometry {
    pub(crate) cell_xz: i32,
    pub(crate) cell_y: i32,
    pub(crate) min_y: i32,
    pub(crate) rows: i32,
}

impl CellGeometry {
    pub(crate) fn new(cell: IVec3, min_y: i32, height: u32) -> Option<Self> {
        let height = i32::try_from(height).ok()?;
        if cell.x != cell.z || cell.x <= 0 || cell.y <= 0 || height % cell.y != 0 {
            return None;
        }
        Some(Self {
            cell_xz: cell.x,
            cell_y: cell.y,
            min_y,
            rows: height / cell.y + 1,
        })
    }

    pub(crate) fn step(self) -> IVec3 {
        IVec3::new(self.cell_xz, self.cell_y, self.cell_xz)
    }

    pub(crate) fn row_y(self, row: i32) -> i32 {
        self.min_y + self.cell_y * row
    }
}
