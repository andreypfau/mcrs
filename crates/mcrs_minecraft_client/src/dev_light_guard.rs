use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::{Arc, Weak};

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use mcrs_minecraft_block::definition::{BlockStateFlags, Blocks};
use mcrs_minecraft_client_world::column::Column;
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_client_world::columns::Columns;
use mcrs_minecraft_client_world::neighbourhood::Neighbourhood;
use mcrs_minecraft_mesh::SECTION_SIZE;
use mcrs_minecraft_volume::{BlockVolume, LightVolume};
use mcrs_voxel::ColumnPos;
use mcrs_voxel::{BlockPos, BlockStateId};

use crate::dev_knobs::Guard;

const PER_FRAME: usize = 6;
const IN_FLIGHT: usize = 12;

const REPORTS: usize = 40;

pub struct LightGuardPlugin {
    pub level: Guard,
}

impl Plugin for LightGuardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LightGuard {
            level: self.level,
            air: None,
            waiting: default(),
            queued: default(),
            passed: default(),
            running: default(),
        })
        .add_systems(
            Update,
            (
                enqueue.run_if(resource_exists::<ColumnStore>),
                collect.run_if(checks_running),
            )
                .chain(),
        );
    }
}

#[derive(Resource)]
pub struct LightGuard {
    level: Guard,
    air: Option<Arc<[bool]>>,
    waiting: VecDeque<ColumnPos>,
    queued: HashSet<ColumnPos>,
    passed: HashMap<ColumnPos, Weak<Column>>,
    running: Vec<Task<Report>>,
}

struct Report {
    pos: ColumnPos,
    handle: Weak<Column>,
    faults: Vec<Fault>,
}

struct Fault {
    at: IVec3,
    sky: u8,
    state: u16,
    toward: IVec3,
    neighbour_sky: u8,
    neighbour_state: u16,
}

fn air_table(blocks: &Blocks) -> Arc<[bool]> {
    let count = blocks.state_count();
    (0..count)
        .filter_map(|index| BlockStateId::checked(index as u16, count))
        .map(|state| blocks.state(state).flags.contains(BlockStateFlags::IS_AIR))
        .collect()
}

fn surrounded(store: &ColumnStore, pos: ColumnPos) -> bool {
    (-1..=1).all(|dz| (-1..=1).all(|dx| store.holds(ColumnPos::new(pos.x + dx, pos.z + dz))))
}

fn enqueue(mut guard: ResMut<LightGuard>, store: Res<ColumnStore>, blocks: Option<Res<Blocks>>) {
    if guard.air.is_none() {
        let Some(blocks) = blocks else {
            return;
        };
        guard.air = Some(air_table(&blocks));
    }
    let air = guard.air.clone().expect("the table was just built");

    guard.passed.retain(|pos, _| store.holds(*pos));
    for (pos, column) in store.resident() {
        let checked = guard
            .passed
            .get(&pos)
            .is_some_and(|handle| handle.as_ptr() == Arc::as_ptr(column));
        if checked || guard.queued.contains(&pos) {
            continue;
        }
        guard.queued.insert(pos);
        guard.waiting.push_back(pos);
    }

    let pool = AsyncComputeTaskPool::get();
    let mut started = 0;
    while started < PER_FRAME && guard.running.len() < IN_FLIGHT {
        let Some(pos) = guard.waiting.pop_front() else {
            break;
        };
        if !store.holds(pos) {
            guard.queued.remove(&pos);
            continue;
        }
        if !surrounded(&store, pos) {
            guard.waiting.push_back(pos);
            break;
        }
        let handle = store.get(pos).map_or_else(Weak::new, Arc::downgrade);
        let neighbourhood = store.around(pos);
        let air = Arc::clone(&air);
        started += 1;
        guard
            .running
            .push(pool.spawn(async move { check(pos, handle, neighbourhood, air) }));
    }
}

fn checks_running(guard: Res<LightGuard>) -> bool {
    !guard.running.is_empty()
}

fn collect(mut guard: ResMut<LightGuard>, mut finished: Local<Vec<Report>>) {
    let mut running = std::mem::take(&mut guard.running);
    running.retain_mut(|task| match check_ready(task) {
        Some(report) => {
            finished.push(report);
            false
        }
        None => true,
    });
    guard.running = running;

    for report in finished.drain(..) {
        guard.queued.remove(&report.pos);
        if report.faults.is_empty() {
            guard.passed.insert(report.pos, report.handle);
            continue;
        }
        for fault in report.faults.iter().take(REPORTS) {
            error!(
                col_x = report.pos.x,
                col_z = report.pos.z,
                x = fault.at.x,
                y = fault.at.y,
                z = fault.at.z,
                sky = fault.sky,
                state = fault.state,
                nx = fault.toward.x,
                ny = fault.toward.y,
                nz = fault.toward.z,
                neighbour_sky = fault.neighbour_sky,
                neighbour_state = fault.neighbour_state,
                "sky light steps by more than one between two air cells"
            );
        }
        if guard.level != Guard::Panic {
            continue;
        }
        let first = &report.faults[0];
        panic!(
            "light guard: column {},{} carries sky light that cannot be a fixed point: \
             air at {} is {} while the air at {} is {} — one step apart, so they may differ \
             by at most one ({} faults in this column)",
            report.pos.x,
            report.pos.z,
            first.at,
            first.sky,
            first.toward,
            first.neighbour_sky,
            report.faults.len(),
        );
    }
}

const FAULT_LIMIT: usize = 64;

const STEPS: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Z,
    IVec3::NEG_Z,
    IVec3::Y,
    IVec3::NEG_Y,
];

struct Grid<'a> {
    world: &'a Neighbourhood,
    air: &'a [bool],
    bottom: i32,
    top: i32,
}

impl Grid<'_> {
    fn is_air(&self, at: IVec3) -> bool {
        self.air
            .get(self.block(at) as usize)
            .copied()
            .unwrap_or(false)
    }

    fn block(&self, at: IVec3) -> u16 {
        self.world
            .block(BlockPos::new(at.x, at.y, at.z))
            .map_or(0, |state| state.number())
    }

    fn sky(&self, at: IVec3) -> u8 {
        self.world
            .light(BlockPos::new(at.x, at.y, at.z))
            .unwrap_or(0x0f)
            & 0x0f
    }

    fn scan(&self, at: IVec3, faults: &mut Vec<Fault>) -> ControlFlow<()> {
        if !self.is_air(at) {
            return ControlFlow::Continue(());
        }
        let here = self.sky(at);
        for step in STEPS {
            if faults.len() >= FAULT_LIMIT {
                return ControlFlow::Break(());
            }
            let toward = at + step;
            if toward.y < self.bottom || toward.y > self.top || !self.is_air(toward) {
                continue;
            }
            let neighbour_sky = self.sky(toward);
            if here.abs_diff(neighbour_sky) > 1 {
                faults.push(Fault {
                    at,
                    sky: here,
                    state: self.block(at),
                    toward,
                    neighbour_sky,
                    neighbour_state: self.block(toward),
                });
            }
        }
        ControlFlow::Continue(())
    }

    fn scan_column(&self, pos: ColumnPos, faults: &mut Vec<Fault>) -> ControlFlow<()> {
        for y in self.bottom..=self.top {
            for local_z in 0..SECTION_SIZE as i32 {
                for local_x in 0..SECTION_SIZE as i32 {
                    self.scan(
                        IVec3::new(
                            pos.x * SECTION_SIZE as i32 + local_x,
                            y,
                            pos.z * SECTION_SIZE as i32 + local_z,
                        ),
                        faults,
                    )?;
                }
            }
        }
        ControlFlow::Continue(())
    }
}

fn check(pos: ColumnPos, handle: Weak<Column>, world: Neighbourhood, air: Arc<[bool]>) -> Report {
    let mut faults = Vec::new();
    let Some(extent) = world.extent() else {
        return Report {
            pos,
            handle,
            faults,
        };
    };
    let bottom = extent.min_section_y * SECTION_SIZE as i32;
    let grid = Grid {
        world: &world,
        air: &air,
        bottom,
        top: bottom + extent.sections as i32 * SECTION_SIZE as i32 - 1,
    };
    let _ = grid.scan_column(pos, &mut faults);
    Report {
        pos,
        handle,
        faults,
    }
}
