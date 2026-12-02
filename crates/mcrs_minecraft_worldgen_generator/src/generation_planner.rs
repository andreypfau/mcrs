use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::ops::Range;

use mcrs_minecraft_value_provider::HeightContext;
use mcrs_minecraft_worldgen_carver::mask::CarvingMask;
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_density::router::NoiseRouter;
use mcrs_minecraft_worldgen_structure::piece::Start;
use mcrs_voxel::ColumnPos;

use crate::modern_carvers::{
    CarverBiomeTable, ColumnSpan, RegionPos, SourceTile, SourceTileKey, SourceWindow, carve_region,
    carving_mask,
};
use crate::structures::index::{MAX_STRUCTURE_DISTANCE, StartTile, StructureIndex};

#[derive(Clone, Copy)]
pub enum PlanCarving<'a> {
    None,
    Regions(&'a CarverBiomeTable),
    Windows(&'a CarverBiomeTable),
}

pub struct PlanInputs<'a> {
    pub router: &'a NoiseRouter,
    pub world_seed: i64,
    pub height: HeightContext,
    pub carving: PlanCarving<'a>,
    pub structures: Option<&'a StructureIndex>,
}

impl PlanInputs<'_> {
    fn structures(&self) -> Option<&StructureIndex> {
        self.structures
            .filter(|index| !index.tables().live.is_empty())
    }
}

#[derive(Clone, Default)]
pub enum ColumnCarving {
    #[default]
    None,
    Mask(CarvingMask),
    Window(SourceWindow),
}

#[derive(Clone, Default)]
pub struct ColumnPlan {
    pub carving: ColumnCarving,
    pub adapting_starts: Vec<(ColumnPos, Start)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlanKey {
    SourceTile(SourceTileKey),
    Region(RegionPos),
    StartTile(StartTile),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanTicket {
    epoch: u32,
    key: PlanKey,
}

enum PlanWork {
    SourceTile(SourceTileKey),
    Region(RegionPos, SourceWindow),
    StartTile(StartTile),
}

pub struct PlanJob {
    epoch: u32,
    work: PlanWork,
}

enum Planned {
    SourceTile(SourceTileKey, Box<SourceTile>),
    Region(RegionPos, Box<[CarvingMask]>),
    StartTile(StartTile, Box<[(ColumnPos, Start)]>),
}

pub struct PlanResult {
    epoch: u32,
    planned: Planned,
}

impl PlanJob {
    #[must_use]
    pub fn key(&self) -> PlanKey {
        match &self.work {
            PlanWork::SourceTile(key) => PlanKey::SourceTile(*key),
            PlanWork::Region(region, _) => PlanKey::Region(*region),
            PlanWork::StartTile(tile) => PlanKey::StartTile(*tile),
        }
    }

    #[must_use]
    pub fn ticket(&self) -> PlanTicket {
        PlanTicket {
            epoch: self.epoch,
            key: self.key(),
        }
    }

    pub fn run(self, inputs: &PlanInputs<'_>, ws: &mut Workspace) -> PlanResult {
        let planned = match self.work {
            PlanWork::SourceTile(key) => {
                let tile = match inputs.carving {
                    PlanCarving::Regions(table) | PlanCarving::Windows(table) => {
                        table.source_tile(inputs.router, ws, key)
                    }
                    PlanCarving::None => SourceTile::empty(),
                };
                Planned::SourceTile(key, Box::new(tile))
            }
            PlanWork::Region(region, window) => {
                let masks = match inputs.carving {
                    PlanCarving::Regions(table) | PlanCarving::Windows(table) => {
                        carve_region(region, inputs.world_seed, table, &window, inputs.height)
                    }
                    PlanCarving::None => Box::new([carving_mask(inputs.height)]),
                };
                Planned::Region(region, masks)
            }
            PlanWork::StartTile(tile) => {
                let starts = inputs
                    .structures
                    .map(|index| index.tile_starts(tile))
                    .unwrap_or_default();
                Planned::StartTile(tile, starts.into_boxed_slice())
            }
        };
        PlanResult {
            epoch: self.epoch,
            planned,
        }
    }
}

enum Entry<T> {
    Pending,
    Ready(T),
}

impl<T> Entry<T> {
    fn is_pending(&self) -> bool {
        matches!(self, Entry::Pending)
    }
}

enum Readiness {
    Ready,
    Waiting,
}

impl Readiness {
    fn and(self, other: Readiness) -> Readiness {
        match (self, other) {
            (Readiness::Ready, Readiness::Ready) => Readiness::Ready,
            _ => Readiness::Waiting,
        }
    }
}

const RETAIN_SLACK: usize = 64;

#[derive(Default)]
pub struct GenerationPlanner {
    epoch: u32,
    source_tiles: HashMap<SourceTileKey, Entry<SourceTile>>,
    regions: HashMap<RegionPos, Entry<Box<[CarvingMask]>>>,
    start_tiles: HashMap<StartTile, Entry<Box<[(ColumnPos, Start)]>>>,
    kept_after_retain: usize,
    keep_source_tiles: HashSet<SourceTileKey>,
    keep_regions: HashSet<RegionPos>,
    keep_start_tiles: HashSet<StartTile>,
}

fn request<K: Copy + Eq + Hash, T>(
    entries: &mut HashMap<K, Entry<T>>,
    key: K,
    epoch: u32,
    work: impl FnOnce() -> PlanWork,
    jobs: &mut Vec<PlanJob>,
) -> Readiness {
    match entries.get(&key) {
        Some(Entry::Ready(_)) => Readiness::Ready,
        Some(Entry::Pending) => Readiness::Waiting,
        None => {
            entries.insert(key, Entry::Pending);
            jobs.push(PlanJob {
                epoch,
                work: work(),
            });
            Readiness::Waiting
        }
    }
}

fn ready<'a, K: Eq + Hash, T>(entries: &'a HashMap<K, Entry<T>>, key: &K) -> Option<&'a T> {
    match entries.get(key)? {
        Entry::Ready(value) => Some(value),
        Entry::Pending => None,
    }
}

fn settle<K: Eq + Hash, T>(entries: &mut HashMap<K, Entry<T>>, key: K, value: T) {
    if let Some(entry @ Entry::Pending) = entries.get_mut(&key) {
        *entry = Entry::Ready(value);
    }
}

fn unsettle<K: Eq + Hash, T>(entries: &mut HashMap<K, Entry<T>>, key: &K) {
    if matches!(entries.get(key), Some(Entry::Pending)) {
        entries.remove(key);
    }
}

impl GenerationPlanner {
    pub fn reset(&mut self) {
        *self = GenerationPlanner {
            epoch: self.epoch.wrapping_add(1),
            ..GenerationPlanner::default()
        };
    }

    #[must_use]
    pub fn held(&self) -> usize {
        self.source_tiles.len() + self.regions.len() + self.start_tiles.len()
    }

    pub fn fill(
        &mut self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
        group: ColumnSpan,
        jobs: &mut Vec<PlanJob>,
    ) -> Option<ColumnPlan> {
        let carving = self.request_carving(inputs, group, jobs);
        let starts = self.request_starts(inputs, group, jobs);
        match carving.and(starts) {
            Readiness::Ready => Some(ColumnPlan {
                carving: self.carving_of(inputs, column)?,
                adapting_starts: self.reaching_where(
                    inputs,
                    column,
                    StructureIndex::adapts_terrain,
                )?,
            }),
            Readiness::Waiting => None,
        }
    }

    pub fn prefetch(
        &mut self,
        inputs: &PlanInputs<'_>,
        columns: ColumnSpan,
        jobs: &mut Vec<PlanJob>,
    ) {
        self.request_carving(inputs, columns, jobs);
        self.request_starts(inputs, columns, jobs);
    }

    pub fn starts(
        &mut self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
        steps: &Range<usize>,
        jobs: &mut Vec<PlanJob>,
    ) -> Option<Vec<(ColumnPos, Start)>> {
        match self.request_starts(inputs, ColumnSpan::around(column, 0), jobs) {
            Readiness::Ready => {
                self.reaching_where(inputs, column, |index, start| index.placed_in(start, steps))
            }
            Readiness::Waiting => None,
        }
    }

    #[must_use]
    pub fn reaching(
        &self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
    ) -> Option<Vec<(ColumnPos, Start)>> {
        self.reaching_where(inputs, column, |_, _| true)
    }

    fn reaching_where(
        &self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
        keep: impl Fn(&StructureIndex, &Start) -> bool,
    ) -> Option<Vec<(ColumnPos, Start)>> {
        let Some(index) = inputs.structures() else {
            return Some(Vec::new());
        };
        if StartTile::reaching(column)
            .iter()
            .any(|tile| ready(&self.start_tiles, tile).is_none())
        {
            return None;
        }
        Some(index.reaching_where(
            column,
            |tile| ready(&self.start_tiles, &tile).map_or(&[][..], |starts| &starts[..]),
            |start| keep(index, start),
        ))
    }

    #[must_use]
    pub fn fill_waits(&self, inputs: &PlanInputs<'_>, group: ColumnSpan) -> bool {
        self.starts_wait_over(inputs, group)
            || match inputs.carving {
                PlanCarving::None => false,
                PlanCarving::Windows(_) => Self::pending_tiles(&self.source_tiles, group),
                PlanCarving::Regions(table) => {
                    regions_covering(table, group).any(|region| match self.regions.get(&region) {
                        Some(Entry::Pending) => true,
                        Some(Entry::Ready(_)) => false,
                        None => {
                            Self::pending_tiles(&self.source_tiles, table.region_columns(region))
                        }
                    })
                }
            }
    }

    #[must_use]
    pub fn starts_wait(&self, inputs: &PlanInputs<'_>, column: ColumnPos) -> bool {
        self.starts_wait_over(inputs, ColumnSpan::around(column, 0))
    }

    fn starts_wait_over(&self, inputs: &PlanInputs<'_>, columns: ColumnSpan) -> bool {
        inputs.structures().is_some()
            && start_tiles_reaching(columns)
                .any(|tile| matches!(self.start_tiles.get(&tile), Some(Entry::Pending)))
    }

    fn pending_tiles(
        tiles: &HashMap<SourceTileKey, Entry<SourceTile>>,
        columns: ColumnSpan,
    ) -> bool {
        SourceTileKey::covering(columns.sources())
            .any(|key| matches!(tiles.get(&key), Some(Entry::Pending)))
    }

    pub fn accept(&mut self, result: PlanResult) {
        if result.epoch != self.epoch {
            return;
        }
        match result.planned {
            Planned::SourceTile(key, tile) => settle(&mut self.source_tiles, key, *tile),
            Planned::Region(region, masks) => settle(&mut self.regions, region, masks),
            Planned::StartTile(tile, starts) => settle(&mut self.start_tiles, tile, starts),
        }
    }

    pub fn abandon(&mut self, ticket: PlanTicket) {
        if ticket.epoch != self.epoch {
            return;
        }
        match ticket.key {
            PlanKey::SourceTile(key) => unsettle(&mut self.source_tiles, &key),
            PlanKey::Region(region) => unsettle(&mut self.regions, &region),
            PlanKey::StartTile(tile) => unsettle(&mut self.start_tiles, &tile),
        }
    }

    #[must_use]
    pub fn wants_retain(&self) -> bool {
        self.held() > self.kept_after_retain.saturating_mul(2) + RETAIN_SLACK
    }

    pub fn retain(
        &mut self,
        inputs: &PlanInputs<'_>,
        wanted: impl IntoIterator<Item = ColumnPos>,
        reach: i32,
    ) {
        self.keep_source_tiles.clear();
        self.keep_regions.clear();
        self.keep_start_tiles.clear();
        for column in wanted {
            let columns = ColumnSpan::around(column, reach);
            self.keep_start_tiles.extend(start_tiles_reaching(columns));
            let sources = match inputs.carving {
                PlanCarving::None => continue,
                PlanCarving::Windows(_) => columns,
                PlanCarving::Regions(table) => {
                    self.keep_regions.extend(regions_covering(table, columns));
                    let low = table.region_columns(
                        table
                            .region_of(ColumnPos::new(columns.min_x, columns.min_z))
                            .region,
                    );
                    let high = table.region_columns(
                        table
                            .region_of(ColumnPos::new(columns.max_x, columns.max_z))
                            .region,
                    );
                    ColumnSpan {
                        min_x: low.min_x,
                        min_z: low.min_z,
                        max_x: high.max_x,
                        max_z: high.max_z,
                    }
                }
            };
            self.keep_source_tiles
                .extend(SourceTileKey::covering(sources.sources()));
        }
        let (tiles, regions, starts) = (
            &self.keep_source_tiles,
            &self.keep_regions,
            &self.keep_start_tiles,
        );
        self.source_tiles
            .retain(|key, entry| entry.is_pending() || tiles.contains(key));
        self.regions
            .retain(|key, entry| entry.is_pending() || regions.contains(key));
        self.start_tiles
            .retain(|key, entry| entry.is_pending() || starts.contains(key));
        self.kept_after_retain = self.held();
    }

    pub fn plan_now(
        &mut self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
        ws: &mut Workspace,
    ) -> Option<ColumnPlan> {
        let mut jobs = Vec::new();
        let group = ColumnSpan::around(column, 0);
        for _ in 0..3 {
            if let Some(plan) = self.fill(inputs, column, group, &mut jobs) {
                return Some(plan);
            }
            self.run_now(inputs, &mut jobs, ws);
        }
        self.fill(inputs, column, group, &mut jobs)
    }

    pub fn starts_now(
        &mut self,
        inputs: &PlanInputs<'_>,
        column: ColumnPos,
        steps: &Range<usize>,
        ws: &mut Workspace,
    ) -> Option<Vec<(ColumnPos, Start)>> {
        let mut jobs = Vec::new();
        if let Some(starts) = self.starts(inputs, column, steps, &mut jobs) {
            return Some(starts);
        }
        self.run_now(inputs, &mut jobs, ws);
        self.starts(inputs, column, steps, &mut jobs)
    }

    fn run_now(&mut self, inputs: &PlanInputs<'_>, jobs: &mut Vec<PlanJob>, ws: &mut Workspace) {
        for job in jobs.drain(..) {
            let result = job.run(inputs, ws);
            self.accept(result);
        }
    }

    fn request_starts(
        &mut self,
        inputs: &PlanInputs<'_>,
        columns: ColumnSpan,
        jobs: &mut Vec<PlanJob>,
    ) -> Readiness {
        if inputs.structures().is_none() {
            return Readiness::Ready;
        }
        let mut readiness = Readiness::Ready;
        for tile in start_tiles_reaching(columns) {
            let tile_readiness = request(
                &mut self.start_tiles,
                tile,
                self.epoch,
                || PlanWork::StartTile(tile),
                jobs,
            );
            readiness = readiness.and(tile_readiness);
        }
        readiness
    }

    fn request_source_tiles(&mut self, columns: ColumnSpan, jobs: &mut Vec<PlanJob>) -> Readiness {
        let mut readiness = Readiness::Ready;
        for key in SourceTileKey::covering(columns.sources()) {
            let tile_readiness = request(
                &mut self.source_tiles,
                key,
                self.epoch,
                || PlanWork::SourceTile(key),
                jobs,
            );
            readiness = readiness.and(tile_readiness);
        }
        readiness
    }

    fn window(&self, columns: ColumnSpan) -> Option<SourceWindow> {
        let mut window = SourceWindow::default();
        for key in SourceTileKey::covering(columns.sources()) {
            window.push(key, ready(&self.source_tiles, &key)?.clone());
        }
        Some(window)
    }

    fn request_carving(
        &mut self,
        inputs: &PlanInputs<'_>,
        columns: ColumnSpan,
        jobs: &mut Vec<PlanJob>,
    ) -> Readiness {
        match inputs.carving {
            PlanCarving::None => Readiness::Ready,
            PlanCarving::Windows(_) => self.request_source_tiles(columns, jobs),
            PlanCarving::Regions(table) => {
                let mut readiness = Readiness::Ready;
                for region in regions_covering(table, columns) {
                    readiness = readiness.and(self.request_region(table, region, jobs));
                }
                readiness
            }
        }
    }

    fn request_region(
        &mut self,
        table: &CarverBiomeTable,
        region: RegionPos,
        jobs: &mut Vec<PlanJob>,
    ) -> Readiness {
        match self.regions.get(&region) {
            Some(Entry::Ready(_)) => return Readiness::Ready,
            Some(Entry::Pending) => return Readiness::Waiting,
            None => {}
        }
        let columns = table.region_columns(region);
        if let Readiness::Waiting = self.request_source_tiles(columns, jobs) {
            return Readiness::Waiting;
        }
        let Some(window) = self.window(columns) else {
            return Readiness::Waiting;
        };
        self.regions.insert(region, Entry::Pending);
        jobs.push(PlanJob {
            epoch: self.epoch,
            work: PlanWork::Region(region, window),
        });
        Readiness::Waiting
    }

    fn carving_of(&self, inputs: &PlanInputs<'_>, column: ColumnPos) -> Option<ColumnCarving> {
        match inputs.carving {
            PlanCarving::None => Some(ColumnCarving::None),
            PlanCarving::Windows(_) => self
                .window(ColumnSpan::around(column, 0))
                .map(ColumnCarving::Window),
            PlanCarving::Regions(table) => {
                let at = table.region_of(column);
                let masks = ready(&self.regions, &at.region)?;
                masks.get(at.slot).cloned().map(ColumnCarving::Mask)
            }
        }
    }
}

fn start_tiles_reaching(columns: ColumnSpan) -> impl Iterator<Item = StartTile> {
    let low = StartTile::containing(ColumnPos::new(
        columns.min_x - MAX_STRUCTURE_DISTANCE,
        columns.min_z - MAX_STRUCTURE_DISTANCE,
    ));
    let high = StartTile::containing(ColumnPos::new(
        columns.max_x - MAX_STRUCTURE_DISTANCE,
        columns.max_z - MAX_STRUCTURE_DISTANCE,
    ));
    (low.x..=high.x + 1).flat_map(move |x| (low.z..=high.z + 1).map(move |z| StartTile { x, z }))
}

fn regions_covering(
    table: &CarverBiomeTable,
    columns: ColumnSpan,
) -> impl Iterator<Item = RegionPos> {
    let low = table
        .region_of(ColumnPos::new(columns.min_x, columns.min_z))
        .region;
    let high = table
        .region_of(ColumnPos::new(columns.max_x, columns.max_z))
        .region;
    (low.x..=high.x).flat_map(move |x| (low.z..=high.z).map(move |z| RegionPos { x, z }))
}
