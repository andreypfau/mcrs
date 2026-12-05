use std::collections::BTreeMap;
use std::mem;
use std::pin::pin;

use bevy_app::{App, Last, MainScheduleOrder, Plugin, SubApp};
use bevy_ecs::change_detection::DetectChanges;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::world::World;
use bevy_math::DVec3;
use bevy_platform::cell::SyncCell;
use bevy_tasks::AsyncComputeTaskPool;
use bevy_tasks::block_on;
use bevy_tasks::futures::check_ready;
use mcrs_engine_cell::{BoxPartition, CellId, CellIndex, Cells, Placement, Tick};
use mcrs_engine_store::{
    BatchRecord, DiskRead, DiskStore, EncodeEnd, Encoding, ForceOutcome, MemoryDisk,
    RecordDecision, RecordSize, VersionedChunk,
};
use mcrs_engine_store::{SharedStore, StoreInput};
use mcrs_minecraft_core::{RegionPos, Versioned};
use mcrs_minecraft_engine_registries::RegistrySnapshot;
use mcrs_minecraft_engine_world::owned_columns::{HALO, column_key};
use mcrs_minecraft_engine_world::session::PlayerSession;
use mcrs_minecraft_environment::WorldClocks;
use mcrs_minecraft_region_disk::stored_column::StoredColumn;
use mcrs_minecraft_region_disk::{RegionDisk, RegionDiskError};
use mcrs_voxel::ColumnPos;
use rustc_hash::FxHashMap;

use crate::autosave::AutosaveCadence;
use crate::cell_mail::CellMail;
use crate::channel_types::ToDim;
use crate::command_handoff::CommandHandoff;
use crate::dim_tick;
use crate::dim_tick::{DimInput, DimOutput, DimWorld, TickDimensions, TickDimensionsSet};
use crate::entity_id_ranges::EntityIdRanges;
use crate::player_roster::RosterRow;
use crate::roster::PlayerRoster;
use crate::to_coordinator::RoutedInput;
use crate::to_muxer::{DimClosed, DimDelivered, DimOpened};
use mcrs_minecraft_engine_block::BlockMail;
use mcrs_minecraft_engine_columns::{
    ColumnStoreInput, ColumnStoreMail, ColumnStoreOutput, GenerationAnswer, GenerationAsk,
    SaveRequest,
};
use mcrs_minecraft_engine_player::PersistedSnapshotExt;
use mcrs_minecraft_engine_player::PlayerTransfer;
use mcrs_minecraft_engine_shared::{
    BanList, ColumnRequest, GameTime, OpList, PlayerView, RunningDimensions, Whitelist,
};
use mcrs_minecraft_engine_world::birth_clock::BirthClock;
use mcrs_minecraft_engine_world::entity_ids::EntityIdRange;
use mcrs_minecraft_engine_world::game_pause::GamePause;
use mcrs_minecraft_engine_world::game_rules::GameRules;
use mcrs_minecraft_engine_world::tick_pace::TickPace;

pub struct DimCellsPlugin;

impl Plugin for DimCellsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DimCells>();
        app.init_resource::<EntityIdRanges>();
        app.init_resource::<PlayerRoster>();
        app.init_resource::<RunningDimensions>();
        app.add_message::<DimOpened>();
        app.add_message::<DimClosed>();
        app.add_message::<DimDelivered>();
        app.add_message::<RoutedInput>();
        if let Some(mut order) = app.world_mut().get_resource_mut::<MainScheduleOrder>() {
            order.insert_after(Last, TickDimensions);
        }
        app.configure_sets(
            TickDimensions,
            (TickDimensionsSet::Route, TickDimensionsSet::Tick).chain(),
        );
        app.add_systems(
            TickDimensions,
            tick_dimensions.in_set(TickDimensionsSet::Tick),
        );
    }
}

#[derive(Resource)]
pub struct DimCells {
    worlds: SyncCell<Worlds>,
    dims: BTreeMap<Entity, Dim>,
    retiring: BTreeMap<Entity, Retiring>,
    closing: Vec<ClosingStore>,
    cells: BTreeMap<CellId, Cell>,
    sessions: FxHashMap<PlayerSession, CellId>,
    tick: Tick,
    outputs: Vec<DimTicked>,
    save: SavePhase,
    save_failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SavePhase {
    Idle,
    Requested,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportedView {
    pub label: Entity,
    pub view: PlayerView,
}

struct ClosingStore {
    label: Entity,
    store: SharedStore<ColumnDisk, CellId>,
    pending: Option<PendingDisk>,
}

impl ClosingStore {
    fn install_pending(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.store = pending.into_store();
            self.store.request_flush();
        }
    }
}

impl PendingDisk {
    fn into_store(self) -> SharedStore<ColumnDisk, CellId> {
        let mut store = SharedStore::new(self.disk, Placement::Thread);
        for HeldInput { from, input } in self.held {
            store.send(from, input);
        }
        store
    }
}

struct Retiring {
    dim: Dim,
    stage: RetireStage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetireStage {
    Marked,
    Saved,
}

struct Dim {
    cells: Vec<CellId>,
    partition: Option<BoxPartition>,
    store: SharedStore<ColumnDisk, CellId>,
    pending: Option<PendingDisk>,
}

struct PendingDisk {
    disk: ColumnDisk,
    held: Vec<HeldInput>,
}

struct HeldInput {
    from: CellId,
    input: ColumnStoreInput,
}

pub(crate) enum ColumnDisk {
    Memory(MemoryDisk<ColumnPos, StoredColumn, RegionDiskError>),
    Region(Box<RegionDisk>),
}

pub(crate) enum ColumnRecord {
    Memory(Box<StoredColumn>),
    Region(<RegionDisk as DiskStore>::Encoded),
}

impl DiskStore for ColumnDisk {
    type Key = ColumnPos;
    type Chunk = StoredColumn;
    type Encoded = ColumnRecord;
    type Error = RegionDiskError;
    type Region = RegionPos;

    fn region_of(key: ColumnPos) -> RegionPos {
        RegionPos::from(key)
    }

    fn read(&mut self, key: ColumnPos) -> Result<DiskRead<StoredColumn>, RegionDiskError> {
        match self {
            Self::Memory(disk) => disk.read(key),
            Self::Region(disk) => disk.read(key),
        }
    }

    fn record_decision(
        &self,
        key: ColumnPos,
        chunk: &VersionedChunk<StoredColumn>,
    ) -> RecordDecision {
        match self {
            Self::Memory(disk) => disk.record_decision(key, chunk),
            Self::Region(disk) => disk.record_decision(key, chunk),
        }
    }

    fn encode(
        &mut self,
        key: ColumnPos,
        chunk: &StoredColumn,
        begin: impl FnOnce() -> EncodeEnd<ColumnRecord, RegionDiskError>,
    ) -> Encoding<ColumnRecord, RegionDiskError> {
        match self {
            Self::Memory(_) => Encoding::Done(Ok(ColumnRecord::Memory(Box::new(chunk.clone())))),
            Self::Region(disk) => {
                let encoder = disk.encoder();
                let Some(pool) = AsyncComputeTaskPool::try_get() else {
                    return Encoding::Done(encoder.encode(key, chunk).map(ColumnRecord::Region));
                };
                let chunk = chunk.clone();
                let end = begin();
                pool.spawn(async move {
                    end.finish(encoder.encode(key, &chunk).map(ColumnRecord::Region));
                })
                .detach();
                Encoding::Started
            }
        }
    }

    fn record_size(&self, encoded: &ColumnRecord) -> RecordSize {
        match (self, encoded) {
            (Self::Memory(disk), ColumnRecord::Memory(chunk)) => disk.record_size(chunk),
            (Self::Region(disk), ColumnRecord::Region(payload)) => disk.record_size(payload),
            (Self::Memory(_), ColumnRecord::Region(_))
            | (Self::Region(_), ColumnRecord::Memory(_)) => RecordSize::Alone,
        }
    }

    fn write_batch<'a>(
        &mut self,
        records: impl IntoIterator<Item = BatchRecord<'a, ColumnPos, ColumnRecord>, IntoIter: Clone>,
    ) -> Result<(), RegionDiskError> {
        let records = records.into_iter();
        let total = records.clone().count();
        match self {
            Self::Memory(disk) => {
                let memory = records.filter_map(|record| match record.encoded {
                    ColumnRecord::Memory(chunk) => Some(BatchRecord {
                        key: record.key,
                        version: record.version,
                        encoded: &**chunk,
                    }),
                    ColumnRecord::Region(_) => None,
                });
                if memory.clone().count() != total {
                    return Err(RegionDiskError::OtherDisk);
                }
                disk.write_batch(memory)
            }
            Self::Region(disk) => {
                let region = records.filter_map(|record| match record.encoded {
                    ColumnRecord::Region(payload) => Some(BatchRecord {
                        key: record.key,
                        version: record.version,
                        encoded: payload,
                    }),
                    ColumnRecord::Memory(_) => None,
                });
                if region.clone().count() != total {
                    return Err(RegionDiskError::OtherDisk);
                }
                disk.write_batch(region)
            }
        }
    }

    fn force_next(&mut self) -> ForceOutcome<RegionDiskError> {
        match self {
            Self::Memory(disk) => disk.force_next(),
            Self::Region(disk) => disk.force_next(),
        }
    }
}

struct Cell {
    label: Entity,
    index: CellIndex,
    inbox: CellMail,
    store_answers: Vec<ColumnStoreOutput>,
    generated: Vec<ColumnStoreOutput>,
}

impl Default for DimCells {
    fn default() -> Self {
        Self {
            worlds: SyncCell::new(Worlds::default()),
            dims: BTreeMap::new(),
            retiring: BTreeMap::new(),
            closing: Vec::new(),
            cells: BTreeMap::new(),
            sessions: FxHashMap::default(),
            tick: Tick::default(),
            outputs: Vec::new(),
            save: SavePhase::Idle,
            save_failed: false,
        }
    }
}

impl Dim {
    fn new() -> Self {
        Self {
            cells: Vec::new(),
            partition: None,
            store: SharedStore::new(ColumnDisk::Memory(MemoryDisk::new()), Placement::Thread),
            pending: None,
        }
    }

    fn send(&mut self, from: CellId, input: ColumnStoreInput) {
        match &mut self.pending {
            Some(pending) => pending.held.push(HeldInput { from, input }),
            None => self.store.send(from, input),
        }
    }

    fn install_pending(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.store = pending.into_store();
        }
    }

    fn cell_at(&self, index: CellIndex) -> Option<CellId> {
        let position = usize::try_from(index.0).ok()?;
        self.cells.get(position).copied()
    }

    fn owner(&self, column: ColumnPos) -> Option<CellId> {
        match self.partition {
            Some(partition) => self.cell_at(partition.owner(column_key(column))),
            None => self.cells.first().copied(),
        }
    }

    fn reads(&self, index: CellIndex, column: ColumnPos) -> bool {
        self.partition
            .is_some_and(|partition| partition.reaches(index, column_key(column), HALO))
    }
}

#[derive(Default)]
struct Worlds {
    cells: Cells<DimWorld>,
    #[cfg(feature = "world-access")]
    lent: BTreeMap<CellId, mcrs_engine_cell::Lent<DimWorld>>,
}

pub(crate) struct DimTicked {
    pub(crate) label: Entity,
    pub(crate) cell: CellId,
    pub(crate) output: DimOutput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellMove {
    pub(crate) session: PlayerSession,
    pub(crate) from: CellId,
    pub(crate) to: CellId,
}

impl DimCells {
    pub(crate) fn add(
        &mut self,
        label: Entity,
        index: CellIndex,
        sub_app: SubApp,
        placement: Placement,
    ) -> CellId {
        let cell = self
            .worlds
            .get()
            .cells
            .add(dim_tick::dim_world(sub_app), placement);
        self.cells.insert(
            cell,
            Cell {
                label,
                index,
                inbox: CellMail::default(),
                store_answers: Vec::new(),
                generated: Vec::new(),
            },
        );
        self.dims
            .entry(label)
            .or_insert_with(Dim::new)
            .cells
            .push(cell);
        cell
    }

    pub(crate) fn divide(&mut self, label: Entity, partition: BoxPartition) {
        self.dims.entry(label).or_insert_with(Dim::new).partition = Some(partition);
    }

    pub(crate) fn set_disk(&mut self, label: Entity, disk: ColumnDisk) {
        if let Some(dim) = self.dims.get_mut(&label) {
            dim.pending = Some(PendingDisk {
                disk,
                held: Vec::new(),
            });
        }
    }

    pub(crate) fn remove(&mut self, label: Entity) -> bool {
        let Some(dim) = self.dims.remove(&label) else {
            return false;
        };
        self.sessions.retain(|_, cell| !dim.cells.contains(cell));
        self.retiring.insert(
            label,
            Retiring {
                dim,
                stage: RetireStage::Marked,
            },
        );
        true
    }

    fn retire_saved(&mut self) {
        let saved = self
            .retiring
            .extract_if(.., |_, retiring| retiring.stage == RetireStage::Saved);
        let worlds = self.worlds.get();
        for (label, retiring) in saved {
            let Dim {
                cells,
                mut store,
                pending,
                ..
            } = retiring.dim;
            for cell in cells {
                self.cells.remove(&cell);
                #[cfg(feature = "world-access")]
                worlds.lent.remove(&cell);
                block_on(worlds.cells.remove(cell));
            }
            store.request_flush();
            self.closing.push(ClosingStore {
                label,
                store,
                pending,
            });
        }
    }

    fn settle_closing(&mut self) {
        let mut earlier_waits = false;
        self.closing.retain_mut(|closing| {
            if !earlier_waits {
                closing.install_pending();
            }
            let waits = closing.pending.is_some()
                || match check_ready(&mut pin!(closing.store.flushed())) {
                    None => true,
                    Some(written) => {
                        if !written {
                            tracing::error!(
                                label = ?closing.label,
                                "the columns of a closed dimension were not all written"
                            );
                        }
                        false
                    }
                };
            earlier_waits |= waits;
            waits
        });
        if self.closing.is_empty() && self.retiring.is_empty() {
            for dim in self.dims.values_mut() {
                dim.install_pending();
            }
        }
    }

    #[cfg(feature = "world-access")]
    #[must_use]
    pub fn len(&self) -> usize {
        self.dims.len()
    }

    #[cfg(feature = "world-access")]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.dims.is_empty()
    }

    #[must_use]
    pub fn contains(&self, label: Entity) -> bool {
        self.dims.contains_key(&label)
    }

    #[must_use]
    pub fn store_in_flight(&self, label: Entity) -> Option<u64> {
        self.dims.get(&label).map(|dim| dim.store.in_flight())
    }

    #[cfg(feature = "world-access")]
    pub fn labels(&self) -> impl Iterator<Item = Entity> + '_ {
        self.dims.keys().copied()
    }

    #[cfg(feature = "world-access")]
    #[must_use]
    pub fn cell_count(&self, label: Entity) -> usize {
        self.dims.get(&label).map_or(0, |dim| dim.cells.len())
    }

    #[cfg(feature = "world-access")]
    pub fn cell_sub_apps_mut(&mut self, label: Entity) -> impl Iterator<Item = &mut SubApp> {
        let cells: Vec<CellId> = self.cells_of(label).collect();
        let worlds = self.worlds.get();
        for &cell in &cells {
            lend(worlds, cell);
        }
        worlds
            .lent
            .iter_mut()
            .filter(move |(cell, _)| cells.contains(cell))
            .map(|(_, lent)| lent.world_mut().sub_app_mut())
    }

    #[cfg(feature = "world-access")]
    pub fn sub_apps_mut(&mut self) -> impl Iterator<Item = &mut SubApp> {
        let worlds = self.worlds.get();
        for &cell in self.cells.keys() {
            lend(worlds, cell);
        }
        worlds
            .lent
            .values_mut()
            .map(|lent| lent.world_mut().sub_app_mut())
    }

    #[cfg(feature = "world-access")]
    pub async fn stores_answered(&mut self) {
        for dim in self.dims.values_mut() {
            dim.store.answered().await;
        }
    }

    pub fn request_save_all(&mut self) {
        self.save = SavePhase::Requested;
        self.save_failed = false;
    }

    #[must_use]
    pub fn save_complete(&self) -> bool {
        matches!(self.save, SavePhase::Idle | SavePhase::Complete) && self.retiring.is_empty()
    }

    #[must_use]
    pub fn save_failed(&self) -> bool {
        self.save_failed
    }

    pub fn take_generation_asks(&mut self) -> Vec<GenerationAsk> {
        let mut asks = Vec::new();
        for ticked in &mut self.outputs {
            asks.extend(
                ticked
                    .output
                    .generation_asks
                    .drain(..)
                    .map(|want| GenerationAsk {
                        label: ticked.label,
                        cell: ticked.cell,
                        column: want.column,
                        pin: want.pin,
                    }),
            );
        }
        asks
    }

    pub fn reported_views(&self) -> impl Iterator<Item = ReportedView> + '_ {
        self.outputs.iter().flat_map(|ticked| {
            ticked
                .output
                .client
                .views
                .iter()
                .map(move |view| ReportedView {
                    label: ticked.label,
                    view: *view,
                })
        })
    }

    pub fn deliver_generated(&mut self, cell: CellId, answer: GenerationAnswer) {
        if let Some(cell) = self.cells.get_mut(&cell) {
            cell.generated.push(answer.into());
        }
    }

    pub(crate) fn take_outputs(&mut self) -> Vec<DimTicked> {
        self.retire_saved();
        let mut outputs = mem::take(&mut self.outputs);
        let cells = &self.cells;
        outputs.retain(|ticked| cells.contains_key(&ticked.cell));
        outputs
    }

    pub(crate) fn cells_of(&self, label: Entity) -> impl Iterator<Item = CellId> + '_ {
        self.dims
            .get(&label)
            .into_iter()
            .flat_map(|dim| dim.cells.iter().copied())
    }

    fn owner(&self, label: Entity, column: ColumnPos) -> Option<CellId> {
        self.dims.get(&label)?.owner(column)
    }

    fn holder(&self, label: Entity, session: PlayerSession) -> Option<CellId> {
        self.sessions
            .get(&session)
            .copied()
            .filter(|cell| {
                self.cells
                    .get(cell)
                    .is_some_and(|place| place.label == label)
            })
            .or_else(|| self.cells_of(label).next())
    }

    fn split_handoff(
        &self,
        split: &mut BTreeMap<CellId, RoutedInput>,
        label: Entity,
        mut handoff: CommandHandoff,
    ) {
        let sources = mem::take(&mut handoff.sources);
        if sources.is_empty() {
            if let Some(cell) = self.holder(label, handoff.output) {
                let message = ToDim::Command(Box::new(handoff));
                part(split, label, cell).control.push(message);
            }
            return;
        }
        let mut parts: BTreeMap<CellId, CommandHandoff> = BTreeMap::new();
        for source in sources {
            if let Some(cell) = self.owner(label, ColumnPos::from(source.position)) {
                parts
                    .entry(cell)
                    .or_insert_with(|| handoff.clone())
                    .sources
                    .push(source);
            }
        }
        for (cell, handoff) in parts {
            let message = ToDim::Command(Box::new(handoff));
            part(split, label, cell).control.push(message);
        }
    }

    fn split(&mut self, routed: RoutedInput) -> BTreeMap<CellId, RoutedInput> {
        let label = routed.dim;
        let mut split: BTreeMap<CellId, RoutedInput> = BTreeMap::new();
        let dim = self.dims.get(&label);
        for message in routed.control {
            let message = match message {
                ToDim::Command(handoff) => {
                    self.split_handoff(&mut split, label, *handoff);
                    continue;
                }
                message => message,
            };
            let cell = match &message {
                ToDim::Spawn(spawn) => dim.and_then(|dim| {
                    place(
                        dim,
                        &mut self.sessions,
                        spawn.session,
                        spawn
                            .snapshot
                            .transform()
                            .map_or(bevy_math::DVec3::ZERO, |transform| transform.translation),
                    )
                }),
                ToDim::Transfer(transfer) => {
                    let (session, position) = match &**transfer {
                        PlayerTransfer::Arrive(departure) => {
                            (departure.session, departure.arrival.transform.translation)
                        }
                        PlayerTransfer::Return(departure) => {
                            (departure.session, departure.carried.transform().translation)
                        }
                    };
                    dim.and_then(|dim| place(dim, &mut self.sessions, session, position))
                }
                ToDim::Despawn(despawn) => self.holder(label, despawn.session),
                ToDim::Order(order) => self.holder(label, order.session),
                ToDim::Command(_) => None,
            };
            if let Some(cell) = cell {
                part(&mut split, label, cell).control.push(message);
            }
        }
        for packet in routed.serverbound {
            if let Some(cell) = self.holder(label, packet.session) {
                part(&mut split, label, cell).serverbound.push(packet);
            }
        }
        for request in routed.column_requests {
            let column = match request {
                ColumnRequest::Want(column) | ColumnRequest::Drop(column) => column,
            };
            if let Some(cell) = self.owner(label, column) {
                part(&mut split, label, cell).column_requests.push(request);
            }
        }
        split
    }

    pub(crate) fn post(&mut self, from: CellId, mail: CellMail) -> Vec<CellMove> {
        let Self {
            dims,
            cells,
            sessions,
            ..
        } = self;
        let Some(dim) = cells.get(&from).and_then(|cell| dims.get(&cell.label)) else {
            return Vec::new();
        };
        let CellMail {
            tickets,
            halo,
            crossings,
            views,
            blocks:
                BlockMail {
                    writes,
                    messages,
                    ledgers,
                },
            store:
                ColumnStoreMail {
                    holds,
                    asks,
                    answers,
                },
        } = mail;
        for &to in &dim.cells {
            if to == from {
                continue;
            }
            let Some(cell) = cells.get_mut(&to) else {
                continue;
            };
            let inbox = &mut cell.inbox;
            inbox.tickets.extend_from_slice(&tickets);
            inbox.blocks.ledgers.extend_from_slice(&ledgers);
            let index = cell.index;
            inbox.halo.extend(
                halo.iter()
                    .filter(|write| dim.reads(index, ColumnPos::from(write.pos))),
            );
            inbox.views.extend_from_slice(&views);
            inbox.store.holds.extend_from_slice(&holds);
        }
        for ask in asks {
            if let Some(inbox) = inbox(cells, dim.owner(ask.column)) {
                inbox.store.asks.push(ask);
            }
        }
        for answer in answers {
            if let Some(inbox) = inbox(cells, dim.cell_at(answer.to)) {
                inbox.store.answers.push(answer);
            }
        }
        for write in writes {
            if let Some(inbox) = inbox(cells, dim.owner(ColumnPos::from(write.pos))) {
                inbox.blocks.writes.push(write);
            }
        }
        for message in messages {
            if let Some(inbox) = inbox(cells, dim.owner(ColumnPos::from(message.section()))) {
                inbox.blocks.messages.push(message);
            }
        }
        let mut moves = Vec::new();
        for crossing in crossings {
            let session = crossing.session;
            let Some(to) = place(
                dim,
                sessions,
                session,
                crossing.carried.transform().translation,
            ) else {
                continue;
            };
            moves.push(CellMove { session, from, to });
            if let Some(inbox) = inbox(cells, Some(to)) {
                inbox.crossings.push(crossing);
            }
        }
        moves
    }

    pub(crate) fn forget_session(&mut self, session: PlayerSession) {
        self.sessions.remove(&session);
    }

    fn tick(
        &mut self,
        autosave: bool,
        mut input: impl FnMut(CellId, Option<SaveRequest>) -> DimInput,
    ) {
        self.settle_closing();
        let save_all = self.save == SavePhase::Requested;
        let request = if save_all {
            Some(SaveRequest::All)
        } else {
            autosave.then_some(SaveRequest::Dirty)
        };
        let retiring = self.retiring.values_mut().map(|retiring| &mut retiring.dim);
        for dim in self.dims.values_mut().chain(retiring) {
            for answer in dim.store.answers() {
                if let Some(cell) = self.cells.get_mut(&answer.to) {
                    cell.store_answers.push(answer.output);
                }
            }
        }
        let worlds = self.worlds.get();
        #[cfg(feature = "world-access")]
        for (_, lent) in mem::take(&mut worlds.lent) {
            worlds.cells.give_back(lent);
        }
        let cells = &mut self.cells;
        let retiring = &self.retiring;
        let ticked = block_on(worlds.cells.tick(self.tick, |cell| {
            let closing = cells
                .get(&cell)
                .is_some_and(|place| retiring.contains_key(&place.label));
            let save = if closing {
                Some(SaveRequest::All)
            } else {
                request
            };
            let mut input = input(cell, save);
            if let Some(cell) = cells.get_mut(&cell) {
                input.cell_mail = mem::take(&mut cell.inbox);
                input.store_answers = mem::take(&mut cell.store_answers);
                input.generated_answers = mem::take(&mut cell.generated);
            }
            input
        }));
        self.tick = Tick(self.tick.0.wrapping_add(1));
        let outputs = match ticked {
            Ok(outputs) => outputs,
            Err(error) => {
                tracing::error!(%error, "the dimensions did not tick");
                return;
            }
        };
        for retiring in self.retiring.values_mut() {
            retiring.stage = RetireStage::Saved;
        }
        for ticked in outputs {
            let Some(cell) = self.cells.get(&ticked.cell) else {
                continue;
            };
            self.outputs.push(DimTicked {
                label: cell.label,
                cell: ticked.cell,
                output: ticked.output,
            });
        }
        self.save_failed |= self
            .outputs
            .iter()
            .any(|ticked| ticked.output.player_save_failed);
        self.send_to_stores();
        if save_all {
            self.flush_stores_and_wait();
        }
    }

    fn flush_stores_and_wait(&mut self) {
        let mut ok = true;
        for closing in &mut self.closing {
            closing.install_pending();
            ok &= block_on(closing.store.flushed());
        }
        for retiring in self.retiring.values_mut() {
            retiring.dim.install_pending();
            retiring.dim.store.request_flush();
            ok &= block_on(retiring.dim.store.flushed());
        }
        self.closing.clear();
        for dim in self.dims.values_mut() {
            dim.install_pending();
            dim.store.request_flush();
        }
        for dim in self.dims.values_mut() {
            ok &= block_on(dim.store.flushed());
        }
        self.save = SavePhase::Complete;
        self.save_failed |= !ok;
    }

    fn send_to_stores(&mut self) {
        for ticked in &mut self.outputs {
            let Some(dim) = dim_mut(&mut self.dims, &mut self.retiring, ticked.label) else {
                continue;
            };
            let puts = ticked.output.store_inputs.extract_if(.., |input| {
                matches!(
                    input,
                    StoreInput::Put { .. } | StoreInput::PutProvisional { .. }
                )
            });
            for input in puts {
                if let StoreInput::Put { key, .. } = &input
                    && dim.owner(*key) != Some(ticked.cell)
                {
                    tracing::error!(
                        cell = ?ticked.cell,
                        column = ?key,
                        "a cell wrote a column that it does not own, the store refused the write"
                    );
                    continue;
                }
                dim.send(ticked.cell, input);
            }
        }
        for ticked in &mut self.outputs {
            let Some(dim) = dim_mut(&mut self.dims, &mut self.retiring, ticked.label) else {
                continue;
            };
            for input in mem::take(&mut ticked.output.store_inputs) {
                dim.send(ticked.cell, input);
            }
        }
    }
}

fn dim_mut<'a>(
    dims: &'a mut BTreeMap<Entity, Dim>,
    retiring: &'a mut BTreeMap<Entity, Retiring>,
    label: Entity,
) -> Option<&'a mut Dim> {
    match dims.get_mut(&label) {
        Some(dim) => Some(dim),
        None => retiring.get_mut(&label).map(|retiring| &mut retiring.dim),
    }
}

fn place(
    dim: &Dim,
    sessions: &mut FxHashMap<PlayerSession, CellId>,
    session: PlayerSession,
    position: DVec3,
) -> Option<CellId> {
    let cell = dim.owner(ColumnPos::from(position))?;
    if dim.partition.is_some() {
        sessions.insert(session, cell);
    }
    Some(cell)
}

fn inbox(cells: &mut BTreeMap<CellId, Cell>, cell: Option<CellId>) -> Option<&mut CellMail> {
    cells.get_mut(&cell?).map(|cell| &mut cell.inbox)
}

fn part(
    split: &mut BTreeMap<CellId, RoutedInput>,
    label: Entity,
    cell: CellId,
) -> &mut RoutedInput {
    split.entry(cell).or_insert_with(|| RoutedInput::new(label))
}

#[cfg(feature = "world-access")]
fn lend(worlds: &mut Worlds, cell: CellId) {
    if worlds.lent.contains_key(&cell) {
        return;
    }
    if let Some(lent) = block_on(worlds.cells.lend(cell)) {
        worlds.lent.insert(cell, lent);
    }
}

struct Globals {
    game_time: GameTime,
    pause: GamePause,
    birth_clock: BirthClock,
    clocks: Option<WorldClocks>,
    ops: Option<OpList>,
    whitelist: Option<Whitelist>,
    bans: Option<BanList>,
    game_rules: Option<GameRules>,
    tick_pace: Option<TickPace>,
    registries: Option<Versioned<RegistrySnapshot>>,
    dimensions: Option<RunningDimensions>,
}

impl Globals {
    fn read(host: &World) -> Self {
        Self {
            game_time: host.get_resource::<GameTime>().copied().unwrap_or_default(),
            pause: host
                .get_resource::<GamePause>()
                .copied()
                .unwrap_or_default(),
            birth_clock: host
                .get_resource::<BirthClock>()
                .copied()
                .unwrap_or_default(),
            clocks: changed(host),
            ops: changed(host),
            whitelist: changed(host),
            bans: changed(host),
            game_rules: changed(host),
            tick_pace: changed(host),
            registries: changed(host),
            dimensions: changed(host),
        }
    }

    fn input(
        &self,
        routed: Option<RoutedInput>,
        players: Option<Vec<RosterRow>>,
        entity_id_grant: Option<EntityIdRange>,
        save: Option<SaveRequest>,
    ) -> DimInput {
        let (control, serverbound, column_requests) = match routed {
            Some(RoutedInput {
                control,
                serverbound,
                column_requests,
                ..
            }) => (control, serverbound, column_requests),
            None => Default::default(),
        };
        DimInput {
            save,
            game_time: self.game_time,
            pause: self.pause,
            birth_clock: self.birth_clock,
            clocks: self.clocks.clone(),
            ops: self.ops.clone(),
            whitelist: self.whitelist.clone(),
            bans: self.bans.clone(),
            game_rules: self.game_rules.clone(),
            tick_pace: self.tick_pace.clone(),
            registries: self.registries.clone(),
            dimensions: self.dimensions.clone(),
            players,
            control,
            serverbound,
            entity_id_grant,
            column_requests,
            cell_mail: CellMail::default(),
            store_answers: Vec::new(),
            generated_answers: Vec::new(),
        }
    }
}

fn changed<R: Resource + Clone>(host: &World) -> Option<R> {
    host.get_resource_ref::<R>()
        .filter(|resource| resource.is_changed())
        .map(|resource| R::clone(&*resource))
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::exclusive_system,
        reason = "drives the dimension sub-apps, which need the whole host world"
    )
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::ungated_system,
        reason = "ticks every dimension cell once per host tick"
    )
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::blocking_in_system,
        reason = "the cells tick in parallel on the task pool, and the host tick ends only after every cell has ticked"
    )
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "the routed input of the tick is split per cell and moves into the input of each cell"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(13))]
pub fn tick_dimensions(world: &mut World) {
    let globals = Globals::read(world);
    let routed: Vec<RoutedInput> = world
        .get_resource_mut::<Messages<RoutedInput>>()
        .map(|mut messages| messages.drain().collect())
        .unwrap_or_default();
    let mut granted = world
        .get_resource_mut::<EntityIdRanges>()
        .map(|mut ranges| ranges.take_granted())
        .unwrap_or_default();
    let Some(mut cells) = world.get_resource_mut::<DimCells>() else {
        return;
    };
    let mut split: BTreeMap<CellId, RoutedInput> = BTreeMap::new();
    for routed in routed {
        split.append(&mut cells.split(routed));
    }
    let mut players: FxHashMap<CellId, Vec<RosterRow>> = world
        .get_resource::<PlayerRoster>()
        .map(|roster| {
            split
                .iter()
                .filter(|(_, routed)| routed.carries_commands())
                .map(|(&cell, _)| (cell, roster.others(cell)))
                .collect()
        })
        .unwrap_or_default();
    let autosave = world
        .get_resource::<AutosaveCadence>()
        .is_some_and(AutosaveCadence::is_due);
    if let Some(mut cells) = world.get_resource_mut::<DimCells>() {
        cells.tick(autosave, |cell, save| {
            globals.input(
                split.remove(&cell),
                players.remove(&cell),
                granted.remove(&cell),
                save,
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_engine_store::{ChunkVersion, StoreOutput};
    use mcrs_minecraft_command::CommandLevel;
    use mcrs_minecraft_core::LookAnchor;
    use mcrs_minecraft_engine_world::owned_columns::region_partition;
    use mcrs_minecraft_heightmap::ColumnHeightmapSet;
    use mcrs_minecraft_region_disk::column_ticks::ColumnTicks;
    use mcrs_minecraft_region_disk::stored_column::ChunkStatus;
    use std::num::NonZeroU32;

    use crate::command_handoff::SourceState;

    fn handoff(label: Entity, position: DVec3) -> ToDim {
        let source = SourceState {
            level: CommandLevel::All,
            player: None,
            mob: None,
            dimension: label,
            position,
            yaw: 0.0,
            pitch: 0.0,
            anchor: LookAnchor::Feet,
        };
        ToDim::Command(Box::new(CommandHandoff::single(
            label,
            PlayerSession(1),
            "execute if block ~ ~ ~ stone".into(),
            source,
            1,
        )))
    }

    #[test]
    fn a_new_disk_set_before_a_close_in_the_same_frame_waits_for_that_close() {
        let mut labels = World::new();
        let closed = labels.spawn_empty().id();
        let opened = labels.spawn_empty().id();
        let mut cells = DimCells::default();
        cells.add(closed, CellIndex(0), SubApp::new(), Placement::Inline);
        cells.add(opened, CellIndex(0), SubApp::new(), Placement::Inline);

        cells.set_disk(opened, ColumnDisk::Memory(MemoryDisk::new()));
        assert!(cells.remove(closed), "the closed dimension had an entry");
        cells.settle_closing();
        assert!(
            cells.dims[&opened].pending.is_some(),
            "the new disk was installed before the closed dimension saved its columns"
        );
    }

    #[test]
    fn a_new_disk_waits_for_the_flush_of_a_closed_store_without_blocking() {
        let mut labels = World::new();
        let closed = labels.spawn_empty().id();
        let opened = labels.spawn_empty().id();
        let mut cells = DimCells::default();
        cells.add(opened, CellIndex(0), SubApp::new(), Placement::Inline);
        let mut store = SharedStore::new(ColumnDisk::Memory(MemoryDisk::new()), Placement::Inline);
        store.request_flush();
        cells.closing.push(ClosingStore {
            label: closed,
            store,
            pending: None,
        });

        cells.set_disk(opened, ColumnDisk::Memory(MemoryDisk::new()));
        assert_eq!(cells.closing.len(), 1, "set_disk waited for the flush");
        assert!(
            cells.dims[&opened].pending.is_some(),
            "the new disk was installed before the old store flushed"
        );

        cells.settle_closing();
        assert!(cells.closing.is_empty(), "the old store flushed");
        assert!(
            cells.dims[&opened].pending.is_none(),
            "the new disk was not installed after the old store flushed"
        );
    }

    #[test]
    fn a_dimension_that_closes_before_its_disk_is_installed_keeps_its_writes() {
        let mut labels = World::new();
        let closed = labels.spawn_empty().id();
        let mut cells = DimCells::default();
        let cell = cells.add(closed, CellIndex(0), SubApp::new(), Placement::Inline);
        cells.set_disk(closed, ColumnDisk::Memory(MemoryDisk::new()));
        let key = ColumnPos::new(1, 0);
        let Some(dim) = cells.dims.get_mut(&closed) else {
            panic!("the closed dimension has no entry");
        };
        dim.send(
            cell,
            StoreInput::Put {
                key,
                chunk: VersionedChunk {
                    version: ChunkVersion(1),
                    chunk: column(7),
                },
            },
        );

        assert!(cells.remove(closed), "the closed dimension had an entry");
        for retiring in cells.retiring.values_mut() {
            retiring.stage = RetireStage::Saved;
        }
        cells.retire_saved();
        let [closing] = cells.closing.as_mut_slice() else {
            panic!("the closed dimension has no closing store");
        };
        closing.install_pending();
        closing.store.send(cell, StoreInput::Get { key });
        block_on(closing.store.answered());
        let kept: Vec<i64> = closing
            .store
            .answers()
            .filter_map(|answer| match answer.output {
                StoreOutput::Found { chunk, .. } => Some(chunk.chunk.inhabited_time),
                _ => None,
            })
            .collect();
        assert_eq!(kept, [7], "the write held for the pending disk was lost");
    }

    #[test]
    fn a_save_of_all_columns_writes_the_held_inputs_of_a_closing_dimension() {
        let mut labels = World::new();
        let closed = labels.spawn_empty().id();
        let mut cells = DimCells::default();
        let cell = cells.add(closed, CellIndex(0), SubApp::new(), Placement::Inline);
        cells.set_disk(closed, ColumnDisk::Memory(MemoryDisk::new()));
        let key = ColumnPos::new(1, 0);
        let Some(dim) = cells.dims.get_mut(&closed) else {
            panic!("the closed dimension has no entry");
        };
        dim.send(
            cell,
            StoreInput::Put {
                key,
                chunk: VersionedChunk {
                    version: ChunkVersion(1),
                    chunk: column(7),
                },
            },
        );
        assert!(cells.remove(closed), "the closed dimension had an entry");

        cells.flush_stores_and_wait();
        assert!(!cells.save_failed(), "the save of all columns failed");
        let Some(retiring) = cells.retiring.get_mut(&closed) else {
            panic!("the closed dimension is no longer retiring");
        };
        retiring.dim.store.send(cell, StoreInput::Get { key });
        block_on(retiring.dim.store.answered());
        let kept: Vec<i64> = retiring
            .dim
            .store
            .answers()
            .filter_map(|answer| match answer.output {
                StoreOutput::Found { chunk, .. } => Some(chunk.chunk.inhabited_time),
                _ => None,
            })
            .collect();
        assert_eq!(kept, [7], "the save of all columns lost the held write");
    }

    #[test]
    fn store_inputs_sent_while_a_disk_is_pending_reach_the_new_store_in_order() {
        let mut labels = World::new();
        let closed = labels.spawn_empty().id();
        let opened = labels.spawn_empty().id();
        let mut cells = DimCells::default();
        let first = cells.add(opened, CellIndex(0), SubApp::new(), Placement::Inline);
        let second = cells.add(opened, CellIndex(1), SubApp::new(), Placement::Inline);
        let mut store = SharedStore::new(ColumnDisk::Memory(MemoryDisk::new()), Placement::Inline);
        store.request_flush();
        cells.closing.push(ClosingStore {
            label: closed,
            store,
            pending: None,
        });
        cells.set_disk(opened, ColumnDisk::Memory(MemoryDisk::new()));

        let asked = [
            (second, ColumnPos::new(1, 0)),
            (first, ColumnPos::new(2, 0)),
            (second, ColumnPos::new(3, 0)),
        ];
        let Some(dim) = cells.dims.get_mut(&opened) else {
            panic!("the opened dimension has no entry");
        };
        for (from, key) in asked {
            dim.send(from, StoreInput::Get { key });
        }
        block_on(dim.store.answered());
        assert_eq!(
            dim.store.answers().count(),
            0,
            "an input reached a store before the pending disk was installed"
        );

        cells.settle_closing();
        let Some(dim) = cells.dims.get_mut(&opened) else {
            panic!("the opened dimension has no entry");
        };
        block_on(dim.store.answered());
        let answered: Vec<(CellId, ColumnPos)> = dim
            .store
            .answers()
            .filter_map(|answer| match answer.output {
                StoreOutput::Missing { key } => Some((answer.to, key)),
                _ => None,
            })
            .collect();
        assert_eq!(
            answered, asked,
            "the held inputs were not replayed in order to the new store"
        );
    }

    #[test]
    fn a_handoff_goes_to_the_cells_that_own_the_columns_of_its_sources() {
        let label = Entity::PLACEHOLDER;
        let mut cells = DimCells::default();
        let first = cells.add(label, CellIndex(0), SubApp::new(), Placement::Inline);
        let second = cells.add(label, CellIndex(1), SubApp::new(), Placement::Inline);
        let partition = region_partition(NonZeroU32::MIN.saturating_add(1));
        cells.divide(label, partition);
        let cell_of = |position: DVec3| match partition.owner(column_key(ColumnPos::from(position)))
        {
            CellIndex(0) => first,
            _ => second,
        };
        let west = DVec3::new(-8.0, 64.0, 8.0);
        let east = DVec3::new(8.0, 64.0, 8.0);
        assert_ne!(cell_of(west), cell_of(east), "x = 0 is a region boundary");

        for position in [west, east] {
            let split = cells.split(RoutedInput {
                dim: label,
                control: vec![handoff(label, position)],
                serverbound: Vec::new(),
                column_requests: Vec::new(),
            });
            let receivers: Vec<CellId> = split.keys().copied().collect();
            assert_eq!(
                receivers,
                [cell_of(position)],
                "the handoff at {position:?}"
            );
        }

        let ToDim::Command(mut both) = handoff(label, west) else {
            panic!("a command handoff");
        };
        both.sources.push(SourceState {
            position: east,
            ..both.origin.clone()
        });
        let split = cells.split(RoutedInput {
            dim: label,
            control: vec![ToDim::Command(both)],
            serverbound: Vec::new(),
            column_requests: Vec::new(),
        });
        for position in [west, east] {
            let sources: Vec<DVec3> = split
                .get(&cell_of(position))
                .into_iter()
                .flat_map(|input| &input.control)
                .filter_map(|message| match message {
                    ToDim::Command(handoff) => Some(handoff),
                    _ => None,
                })
                .flat_map(|handoff| handoff.sources.iter().map(|source| source.position))
                .collect();
            assert_eq!(sources, [position], "the owner of {position:?}");
        }
    }

    fn column(inhabited_time: i64) -> StoredColumn {
        StoredColumn {
            status: ChunkStatus::Full,
            is_light_on: false,
            inhabited_time,
            last_update: 0,
            min_section_y: 0,
            sections: Vec::new(),
            block_entities: Vec::new(),
            unknown_block_entities: Vec::new(),
            heightmaps: ColumnHeightmapSet::new(0, 0),
            retrogen: None,
            structures: Default::default(),
            post_processing: Vec::new(),
            upgrade_data: Default::default(),
            blending_data: None,
            ticks: ColumnTicks::default(),
        }
    }

    #[test]
    fn the_store_keeps_the_write_of_the_owner_and_refuses_a_write_of_another_cell() {
        let label = Entity::PLACEHOLDER;
        let mut cells = DimCells::default();
        let first = cells.add(label, CellIndex(0), SubApp::new(), Placement::Inline);
        let second = cells.add(label, CellIndex(1), SubApp::new(), Placement::Inline);
        let partition = region_partition(NonZeroU32::MIN.saturating_add(1));
        cells.divide(label, partition);
        let key = ColumnPos::new(0, 0);
        let (owner, other) = match partition.owner(column_key(key)) {
            CellIndex(0) => (first, second),
            _ => (second, first),
        };

        for (cell, version) in [(owner, 1), (other, 2)] {
            let mut output = DimOutput::default();
            output.store_inputs.push(StoreInput::Put {
                key,
                chunk: VersionedChunk {
                    version: ChunkVersion(version),
                    chunk: column(i64::try_from(version).unwrap_or_default()),
                },
            });
            cells.outputs.push(DimTicked {
                label,
                cell,
                output,
            });
        }
        cells.send_to_stores();

        let Some(dim) = cells.dims.get_mut(&label) else {
            panic!("the dimension has no entry");
        };
        dim.send(owner, StoreInput::Get { key });
        block_on(dim.store.answered());
        let kept: Vec<(ChunkVersion, i64)> = dim
            .store
            .answers()
            .filter_map(|answer| match answer.output {
                StoreOutput::Found { chunk, .. } => {
                    Some((chunk.version, chunk.chunk.inhabited_time))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            kept,
            [(ChunkVersion(1), 1)],
            "the store kept a write from a cell that does not own the column"
        );
    }
}
