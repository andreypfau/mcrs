use crate::aquifer::FluidStatus;
use crate::router::NoiseRouter;
use crate::router_key::RouterKey;
use glam::IVec3;

const SIDE_BITS: u32 = 8;
const SIDE: usize = 1 << SIDE_BITS;
const CELL_SIDE_BITS: u32 = 6;
const CELL_HEIGHT_BITS: u32 = 5;

#[derive(Clone, Copy, Debug)]
struct Known {
    quart_x: i32,
    quart_z: i32,
    level: i32,
}

#[derive(Clone, Copy, Debug)]
struct KnownStatus {
    cell: IVec3,
    status: FluidStatus,
}

#[derive(Default, Debug)]
pub struct AquiferMemory {
    owner: Option<RouterKey>,
    slots: Box<[Option<Known>]>,
    statuses: Box<[Option<KnownStatus>]>,
}

impl AquiferMemory {
    pub(crate) fn retarget(&mut self, router: &NoiseRouter) {
        let owner = router.key();
        if self.owner == Some(owner) {
            return;
        }
        self.owner = Some(owner);
        if self.slots.is_empty() {
            self.slots = vec![None; SIDE * SIDE].into_boxed_slice();
        } else {
            self.slots.fill(None);
        }
        let cells = 1 << (2 * CELL_SIDE_BITS + CELL_HEIGHT_BITS);
        if self.statuses.is_empty() {
            self.statuses = vec![None; cells].into_boxed_slice();
        } else {
            self.statuses.fill(None);
        }
    }

    pub(crate) fn status(&self, cell: IVec3) -> Option<FluidStatus> {
        let known = self.statuses.get(cell_slot(cell)).copied().flatten()?;
        (known.cell == cell).then_some(known.status)
    }

    pub(crate) fn put_status(&mut self, cell: IVec3, status: FluidStatus) {
        if let Some(kept) = self.statuses.get_mut(cell_slot(cell)) {
            *kept = Some(KnownStatus { cell, status });
        }
    }

    pub(crate) fn serves(&self, router: &NoiseRouter) -> bool {
        self.owner == Some(router.key())
    }

    pub(crate) fn get(&self, quart_x: i32, quart_z: i32) -> Option<i32> {
        let known = self.slots.get(slot(quart_x, quart_z)).copied().flatten()?;
        (known.quart_x == quart_x && known.quart_z == quart_z).then_some(known.level)
    }

    pub(crate) fn put(&mut self, quart_x: i32, quart_z: i32, level: i32) {
        if let Some(kept) = self.slots.get_mut(slot(quart_x, quart_z)) {
            *kept = Some(Known {
                quart_x,
                quart_z,
                level,
            });
        }
    }
}

fn slot(quart_x: i32, quart_z: i32) -> usize {
    let mask = SIDE - 1;
    ((quart_z as usize & mask) << SIDE_BITS) | (quart_x as usize & mask)
}

fn cell_slot(cell: IVec3) -> usize {
    let side = (1 << CELL_SIDE_BITS) - 1;
    let height = (1 << CELL_HEIGHT_BITS) - 1;
    let (x, y, z) = (
        cell.x as usize & side,
        cell.y as usize & height,
        cell.z as usize & side,
    );
    (((y << CELL_SIDE_BITS) | z) << CELL_SIDE_BITS) | x
}
