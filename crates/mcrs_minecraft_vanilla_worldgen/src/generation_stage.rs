use bevy_tasks::{Task, TaskPool, TaskPoolBuilder};
use mcrs_engine_link::{InFlight, Step, TaskOutcome};
use mcrs_minecraft_anvil::{ChunkStructures, StructureStart};
use mcrs_minecraft_engine_columns::{GenerationAnswer, GenerationOutcome, GenerationPin};
use mcrs_minecraft_engine_world::aoi::min_column_distance;
use mcrs_minecraft_engine_world::entity::player::chunk_view::ChunkTrackingView;
use mcrs_minecraft_engine_world::loading_rings::LOADING_RINGS;
use mcrs_minecraft_engine_world::palette::{ChunkBlocks, section_states};
use mcrs_minecraft_region_disk::stored_column::{StoredColumn, StoredSection};
use mcrs_minecraft_worldgen_generator::GenerationScratch;
use mcrs_minecraft_worldgen_generator::generation_planner::{
    GenerationPlanner, PlanResult, PlanTicket,
};
use mcrs_minecraft_worldgen_generator::stages::FillContext;
use mcrs_minecraft_worldgen_generator::staging::{
    ColumnDelta, FilledSnapshot, Stage, StagingStore,
};
use mcrs_minecraft_worldgen_generator::task::ColumnSource;
use mcrs_minecraft_worldgen_structure::piece::PieceContext;
use mcrs_voxel::ColumnPos;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeSet;
use std::mem;
use std::num::NonZeroUsize;
use std::ops::Range;
use std::sync::Arc;
use tracing::{error, trace, warn};

use crate::generated_ticks;
use crate::generation_dispatch::fill_group_span;
use crate::generation_input::GenerationInput;

#[derive(Ord, PartialOrd, Eq, PartialEq, Clone, Copy, Debug)]
pub(crate) struct ColumnKey {
    pub(crate) distance_sq: i32,
    pub(crate) col: ColumnPos,
}

pub(crate) enum InFlightStage {
    Column(ColumnPos),
    Plan(PlanTicket),
}

pub(crate) enum StageResult {
    Planned(PlanResult),
    Filled(Box<FilledSnapshot>),
    Ran(usize, Vec<(ColumnPos, ColumnDelta)>),
    Merged(usize, Box<FilledSnapshot>),
}

pub(crate) struct StageOutput {
    pub(crate) result: StageResult,
    pub(crate) scratch: Option<GenerationScratch>,
}

#[derive(Clone, Debug)]
pub(crate) struct SchedulerConfig {
    pub(crate) max_in_flight: usize,
    pub(crate) max_dispatch_per_pass: usize,
    pub(crate) num_threads: usize,
}

pub(crate) const IN_FLIGHT_PER_THREAD: usize = 8;

pub(crate) const GENERATION_ATTEMPTS: u8 = 3;

pub(crate) fn available_threads() -> NonZeroUsize {
    std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN.saturating_add(3))
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        let parallelism = available_threads().get();
        Self {
            max_in_flight: parallelism.saturating_mul(IN_FLIGHT_PER_THREAD),
            max_dispatch_per_pass: 256,
            num_threads: parallelism,
        }
    }
}

pub(crate) struct GenerationStage {
    pub(crate) ctx: Option<FillContext>,
    rows: Range<i32>,
    pub(crate) priority_index: FxHashMap<ColumnPos, ColumnKey>,
    pinned: FxHashSet<ColumnPos>,
    pub(crate) in_flight: InFlight<InFlightStage, Option<Task<()>>>,
    pub(crate) touched: Vec<ColumnPos>,
    pub(crate) fresh: BTreeSet<ColumnKey>,
    pub(crate) forgotten: Vec<ColumnPos>,
    pub(crate) climbed: Vec<ColumnPos>,
    unscreened: Vec<ColumnPos>,
    views: Vec<ChunkTrackingView>,
    players: Vec<ColumnPos>,
    abandoned: Vec<ColumnPos>,
    pub(crate) attempts: FxHashMap<ColumnPos, u8>,
    failed: Vec<ColumnPos>,
    pub(crate) store: StagingStore,
    pub(crate) config: SchedulerConfig,
    pub(crate) fill_scratches: Vec<GenerationScratch>,
    pub(crate) run_scratches: Vec<GenerationScratch>,
    pub(crate) planner: GenerationPlanner,
    pub(crate) parked: Vec<ColumnPos>,
    pub(crate) prefetch: Vec<ColumnKey>,
    pub(crate) pool: TaskPool,
}

impl mcrs_engine_link::Stage for GenerationStage {
    const NAME: &'static str = "ColumnGen";

    type Input = GenerationInput;
    type Output = GenerationAnswer;
    type TaskOutput = StageOutput;

    fn receive(&mut self, input: GenerationInput) {
        match input {
            GenerationInput::Context(ctx) => {
                self.ctx = Some(*ctx);
                self.planner.reset();
                self.wake_parked();
            }
            GenerationInput::Want { column, pin } => self.want(column, pin),
            GenerationInput::Views(views) => self.screen(views),
        }
    }

    fn finish(&mut self, outcome: TaskOutcome<StageOutput>) {
        self.finish_stage(outcome);
    }

    fn step(&mut self, step: &mut Step<'_, Self>) {
        for column in self.abandoned.drain(..) {
            step.emit(GenerationAnswer {
                column,
                outcome: GenerationOutcome::Missing,
            });
        }
        for column in self.failed.drain(..) {
            step.emit(GenerationAnswer {
                column,
                outcome: GenerationOutcome::Failed,
            });
        }
        self.dispatch(step);
        self.emit_generated(step);
        self.retain_plans();
        self.release_attempts();
    }

    fn has_work(&self) -> bool {
        let dispatchable = self.ctx.is_some()
            && self.occupied() < self.config.max_in_flight
            && !(self.forgotten.is_empty() && self.touched.is_empty() && self.fresh.is_empty());
        dispatchable
            || !self.abandoned.is_empty()
            || !self.failed.is_empty()
            || !self.climbed.is_empty()
    }

    fn is_idle(&self) -> bool {
        self.priority_index.is_empty()
            && self.in_flight.is_empty()
            && self.abandoned.is_empty()
            && self.failed.is_empty()
    }
}

impl GenerationStage {
    pub(crate) fn new(config: SchedulerConfig, rows: Range<i32>) -> Self {
        let pool = TaskPoolBuilder::new()
            .thread_name("ChunkGen".to_string())
            .num_threads(config.num_threads)
            .build();
        Self {
            ctx: None,
            rows,
            priority_index: FxHashMap::default(),
            pinned: FxHashSet::default(),
            in_flight: InFlight::default(),
            touched: Vec::new(),
            fresh: BTreeSet::new(),
            forgotten: Vec::new(),
            climbed: Vec::new(),
            unscreened: Vec::new(),
            views: Vec::new(),
            players: Vec::new(),
            abandoned: Vec::new(),
            attempts: FxHashMap::default(),
            failed: Vec::new(),
            store: StagingStore::default(),
            config,
            fill_scratches: Vec::new(),
            run_scratches: Vec::new(),
            planner: GenerationPlanner::default(),
            parked: Vec::new(),
            prefetch: Vec::new(),
            pool,
        }
    }

    pub(crate) fn occupied(&self) -> usize {
        self.in_flight.len().saturating_add(self.parked.len())
    }

    pub(crate) fn rungs(&self) -> usize {
        self.ctx.as_ref().map_or(1, FillContext::rungs)
    }

    #[cfg(test)]
    pub(crate) fn is_in_flight(&self, col: ColumnPos) -> bool {
        self.store.stage(col).is_some_and(Stage::in_flight)
    }

    #[cfg(test)]
    pub(crate) fn evict(&mut self, col: ColumnPos) {
        self.store.forget(col);
        self.forgotten.push(col);
    }

    fn want(&mut self, col: ColumnPos, pin: GenerationPin) {
        if pin == GenerationPin::Ticket {
            self.pinned.insert(col);
        }
        if self.priority_index.contains_key(&col) {
            return;
        }
        let key = ColumnKey {
            distance_sq: min_column_distance(&col, &self.players),
            col,
        };
        self.priority_index.insert(col, key);
        self.fresh.insert(key);
        self.prefetch.push(key);
        self.climbed.push(col);
        self.unscreened.push(col);
    }

    fn screen(&mut self, views: Vec<ChunkTrackingView>) {
        let views_moved = views != self.views;
        self.views = views;
        let unscreened = mem::take(&mut self.unscreened);
        if !self.views.is_empty() {
            let stale: Vec<ColumnKey> = if views_moved {
                self.priority_index.values().copied().collect()
            } else {
                unscreened
                    .iter()
                    .filter_map(|col| self.priority_index.get(col).copied())
                    .collect()
            };
            let mut abandoned = false;
            for key in stale {
                if !self.pinned.contains(&key.col) && !self.within_views(key.col, LOADING_RINGS) {
                    self.abandon(key);
                    abandoned = true;
                }
            }
            if views_moved || abandoned {
                self.evict_outside_halo();
            }
        }
        let players = self.views.iter().map(|view| ColumnPos::from(view.center));
        if !players.clone().eq(self.players.iter().copied()) {
            self.players = players.collect();
            if !self.players.is_empty() {
                self.reprioritize();
            }
        }
    }

    fn within_views(&self, col: ColumnPos, slack: i32) -> bool {
        self.views.iter().any(|view| view.reaches(col, slack))
    }

    fn abandon(&mut self, key: ColumnKey) {
        trace!("Canceling stale column {:?}", key);
        let col = key.col;
        self.fresh.remove(&key);
        if self.unwant(col).is_some() {
            self.abandoned.push(col);
        }
    }

    fn unwant(&mut self, col: ColumnPos) -> Option<ColumnKey> {
        self.pinned.remove(&col);
        self.priority_index.remove(&col)
    }

    fn halo_reach(&self) -> i32 {
        let halo = i32::try_from(self.rungs())
            .unwrap_or(i32::MAX)
            .saturating_mul(2);
        LOADING_RINGS.saturating_add(halo)
    }

    fn outside_halo(&self, col: ColumnPos) -> bool {
        !self.views.is_empty() && !self.within_views(col, self.halo_reach())
    }

    fn evict_outside_halo(&mut self) {
        let reach = self.halo_reach();
        let fill_reach = self.fill_reach();
        let views = &self.views;
        let pinned = &self.pinned;
        let side = usize::try_from(fill_reach.saturating_mul(2).saturating_add(1)).unwrap_or(0);
        let square_is_smaller = side.saturating_mul(side) < pinned.len();
        let feeds_a_pin = |col: ColumnPos| {
            if pinned.is_empty() {
                false
            } else if square_is_smaller {
                col.square(fill_reach).any(|near| pinned.contains(&near))
            } else {
                pinned
                    .iter()
                    .any(|&wanted| wanted.chebyshev_distance(col) <= fill_reach)
            }
        };
        self.store.retain(|col, stage| {
            stage.in_flight()
                || views.iter().any(|view| view.reaches(col, reach))
                || feeds_a_pin(col)
        });
    }

    fn reprioritize(&mut self) {
        let players = &self.players;
        let updates: Vec<KeyChange> = self
            .priority_index
            .iter()
            .filter_map(|(&col, &old)| {
                let distance_sq = min_column_distance(&col, players);
                (distance_sq != old.distance_sq).then_some(KeyChange {
                    old,
                    new: ColumnKey { distance_sq, col },
                })
            })
            .collect();
        for KeyChange { old, new } in updates {
            self.priority_index.insert(new.col, new);
            if self.fresh.remove(&old) {
                self.fresh.insert(new);
            }
        }
    }

    fn finish_stage(&mut self, mut outcome: TaskOutcome<StageOutput>) {
        if let TaskOutcome::Finished { output, .. } = &mut outcome
            && let Some(scratch) = output.scratch.take()
        {
            let pool = match output.result {
                StageResult::Filled(..) | StageResult::Planned(..) => &mut self.fill_scratches,
                StageResult::Ran(..) | StageResult::Merged(..) => &mut self.run_scratches,
            };
            if pool.len() < self.config.max_in_flight {
                pool.push(scratch);
            }
        }
        let col = match self.in_flight.retire(outcome.id()) {
            Some(InFlightStage::Column(col)) => col,
            Some(InFlightStage::Plan(ticket)) => {
                match outcome {
                    TaskOutcome::Finished {
                        output:
                            StageOutput {
                                result: StageResult::Planned(planned),
                                ..
                            },
                        ..
                    } => self.planner.accept(planned),
                    _ => self.planner.abandon(ticket),
                }
                self.wake_parked();
                return;
            }
            None => return,
        };
        let TaskOutcome::Finished {
            output: StageOutput { result, .. },
            ..
        } = outcome
        else {
            error!(?col, "the generation of a column ended without a result");
            self.fail(col);
            return;
        };
        if self.outside_halo(col) && !self.feeds_a_wanted_column(col) {
            self.store.forget(col);
            self.forgotten.push(col);
            return;
        }
        let ticket = match &result {
            StageResult::Planned(..) => return,
            StageResult::Filled(..) => Stage::Filling,
            StageResult::Ran(rung, _) => Stage::Running(*rung as u8),
            StageResult::Merged(rung, _) => Stage::Merging(*rung as u8),
        };
        if self.store.stage(col) != Some(ticket) {
            return;
        }
        self.touched.extend(col.square(1));
        self.climbed.push(col);
        match result {
            StageResult::Planned(..) => {}
            StageResult::Filled(snapshot) => {
                let source = snapshot.source;
                self.store.insert_filled(*snapshot);
                let stage = match source {
                    ColumnSource::Saved => {
                        let rungs = self.rungs();
                        self.store.insert_saved(col, rungs);
                        top_of_ladder(rungs)
                    }
                    ColumnSource::Generated => Stage::Filled,
                };
                self.store.set_stage(col, stage);
            }
            StageResult::Ran(rung, deltas) => {
                for (target, delta) in deltas {
                    self.store.push_delta(col, rung, target, delta);
                }
                self.store.set_stage(col, Stage::Ran(rung as u8));
            }
            StageResult::Merged(rung, merged) => {
                self.store.insert_staged(col, rung, Arc::new(*merged));
                self.store.set_stage(col, Stage::Merged(rung as u8));
            }
        }
    }

    pub(crate) fn fail(&mut self, col: ColumnPos) {
        self.store.forget(col);
        if !self.feeds_a_wanted_column(col) {
            self.attempts.remove(&col);
            return;
        }
        let attempts = self.attempts.entry(col).or_default();
        *attempts = attempts.saturating_add(1);
        if *attempts < GENERATION_ATTEMPTS {
            self.forgotten.push(col);
            return;
        }
        self.attempts.remove(&col);
        let done = top_of_ladder(self.rungs());
        for wanted in col.square(self.fill_reach()) {
            if self.store.stage(wanted).is_some_and(|at| at >= done) {
                continue;
            }
            if let Some(key) = self.unwant(wanted) {
                self.fresh.remove(&key);
                self.failed.push(wanted);
            }
        }
    }

    fn release_attempts(&mut self) {
        if self.attempts.is_empty() {
            return;
        }
        let reach = self.fill_reach();
        let wanted = &self.priority_index;
        self.attempts
            .retain(|col, _| col.square(reach).any(|u| wanted.contains_key(&u)));
    }

    pub(crate) fn wake_parked(&mut self) {
        let inputs = self.ctx.as_ref().and_then(FillContext::plan_inputs);
        let mut at = 0;
        while let Some(&col) = self.parked.get(at) {
            let stage = self.store.stage(col);
            let waits = inputs.as_ref().is_some_and(|inputs| match stage {
                Some(Stage::Planning) => self.planner.fill_waits(inputs, fill_group_span(col)),
                _ => self.planner.starts_wait(inputs, col),
            });
            if waits {
                at += 1;
                continue;
            }
            self.parked.swap_remove(at);
            if stage == Some(Stage::Planning) {
                self.store.forget(col);
                self.forgotten.push(col);
            } else {
                self.touched.push(col);
            }
        }
    }

    fn retain_plans(&mut self) {
        if !self.planner.wants_retain() {
            return;
        }
        let reach = self.fill_reach();
        if let Some(inputs) = self.ctx.as_ref().and_then(FillContext::plan_inputs) {
            self.planner
                .retain(&inputs, self.priority_index.keys().copied(), reach);
        }
        self.wake_parked();
    }

    fn emit_generated(&mut self, step: &mut Step<'_, Self>) {
        let done = top_of_ladder(self.rungs());
        let mut ready: Vec<ColumnKey> = self
            .climbed
            .drain(..)
            .filter_map(|col| {
                let key = self.priority_index.get(&col)?;
                self.store
                    .stage(col)
                    .is_some_and(|at| at >= done)
                    .then_some(*key)
            })
            .collect();
        ready.sort_unstable();
        ready.dedup();
        for key in ready {
            if let Some(answer) = self.take_generated(key) {
                step.emit(answer);
            }
        }
    }

    fn take_generated(&mut self, key: ColumnKey) -> Option<GenerationAnswer> {
        let ctx = self.ctx.as_ref()?;
        let col = key.col;
        if self.priority_index.get(&col) != Some(&key) {
            return None;
        }
        let states = ctx.blocks.state_count();
        let Some(merged) = self.store.merged(col) else {
            self.store.forget(col);
            self.forgotten.push(col);
            return None;
        };
        let bottom = merged.y_sections.first().copied().unwrap_or(0);
        let sections: Option<Vec<StoredSection>> = self
            .rows
            .clone()
            .map(|y| {
                let (blocks, biomes) = y
                    .checked_sub(bottom)
                    .and_then(|slot| usize::try_from(slot).ok())
                    .and_then(|slot| merged.sections.get(slot))
                    .and_then(Option::as_ref)?;
                Some(StoredSection {
                    blocks: ChunkBlocks::new(section_states(blocks, states)),
                    biomes: biomes.clone(),
                    block_light: None,
                    sky_light: None,
                })
            })
            .collect();
        let heightmaps = merged.maps.clone();
        let ticks = generated_ticks::column_ticks(&merged.ticks, &ctx.blocks);
        let structures = structures_for(ctx, &self.planner, col);

        self.unwant(col);
        self.fresh.remove(&key);
        self.store.set_stage(col, Stage::Delivered);
        self.store.take_entities(col);
        let block_entities = self.store.block_entities(col);
        let stored = match sections.zip(heightmaps) {
            Some((sections, heightmaps)) => Some(StoredColumn {
                status: mcrs_minecraft_region_disk::stored_column::ChunkStatus::Full,
                is_light_on: false,
                inhabited_time: 0,
                last_update: 0,
                min_section_y: self.rows.start,
                sections,
                block_entities,
                unknown_block_entities: Vec::new(),
                heightmaps,
                retrogen: None,
                structures,
                post_processing: Vec::new(),
                upgrade_data: Default::default(),
                blending_data: None,
                ticks,
            }),
            None => {
                warn!(
                    x = col.x,
                    z = col.z,
                    "a generated column lacks the blocks of a section or its heightmaps"
                );
                None
            }
        };
        Some(GenerationAnswer {
            column: col,
            outcome: stored.map_or(GenerationOutcome::Missing, |stored| {
                GenerationOutcome::Generated(Box::new(stored))
            }),
        })
    }
}

fn structures_for(
    ctx: &FillContext,
    planner: &GenerationPlanner,
    column: ColumnPos,
) -> ChunkStructures {
    let (Some(index), Some(inputs)) = (ctx.structures.as_deref(), ctx.plan_inputs()) else {
        return ChunkStructures::default();
    };
    let Some(starts) = planner.reaching(&inputs, column) else {
        error!(
            ?column,
            "the structure starts of a delivered column were not planned"
        );
        return ChunkStructures::default();
    };
    let frozen = &index.tables().frozen;
    let mut structures = ChunkStructures::default();
    for (start_column, start) in starts {
        let Some(structure) = frozen.structure(start.structure) else {
            continue;
        };
        let id = structure.id.clone();
        structures
            .references
            .entry(id.clone())
            .or_default()
            .insert(start_column);
        if start_column != column {
            continue;
        }
        let context = PieceContext {
            frozen,
            structure: start.structure,
        };
        let pieces = start
            .pieces
            .iter()
            .filter_map(|piece| match context.saved::<mcrs_minecraft_nbt::Error>(piece) {
                Ok(saved) => Some(saved),
                Err(error) => {
                    error!(structure = %id, %error, "a generated piece does not convert to NBT");
                    None
                }
            })
            .collect::<Vec<_>>();
        if !pieces.is_empty() {
            structures.starts.insert(
                id,
                StructureStart {
                    references: 0,
                    pieces,
                },
            );
        }
    }
    structures
}

struct KeyChange {
    old: ColumnKey,
    new: ColumnKey,
}

pub(crate) fn top_of_ladder(rungs: usize) -> Stage {
    match rungs.checked_sub(1) {
        Some(last) => Stage::Merged(last as u8),
        None => Stage::Filled,
    }
}
