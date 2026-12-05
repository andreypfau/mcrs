use std::collections::VecDeque;
use std::vec;

use bevy_app::{App, FixedUpdate, Last, Plugin};
use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::Resource;
use bevy_ecs::prelude::{on_message, resource_exists};
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};
use mcrs_engine_store::{ChunkVersion, StoreInput, StoreOutput, VersionedChunk};
use mcrs_minecraft_engine_world::block_update::BlockPlaced;
use mcrs_minecraft_engine_world::owned_columns::{self, OwnedColumns};
use mcrs_minecraft_engine_world::tick::TickSet;
use mcrs_minecraft_engine_world::world::lifecycle::ticket::{ColumnCoolSet, SectionEntitySet};
use mcrs_minecraft_engine_world::world::light_gate::ColumnLightSettled;
use mcrs_minecraft_engine_world::world::storage::chunk_spawn_set::ChunkSpawnSet;
use mcrs_minecraft_engine_world::world::storage::column::ColumnLifecycleSet;
use mcrs_minecraft_engine_world::world::storage::section_stage::SectionStageChanged;
use mcrs_voxel::ColumnPos;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::advance_production::{advance_production, production_has_work};
use crate::cold_columns::{
    SaveRequest, ask_cold_column_ticks, ask_saved_column_ticks, columns_cooling,
    mark_changed_block_entities, mark_changed_sections, mark_final_light, save_all_loaded_columns,
    save_dirty_loaded_columns, write_cold_columns,
};
use crate::column_asks::{
    ColumnAnswer, ColumnAsk, ColumnHold, ColumnOrigin, Hold, OtherColumns, OwnerReply,
    answer_column_asks, column_asks_pending,
};
use crate::column_generation::{GenerationAnswer, GenerationOutcome, GenerationWant, Pin};
use crate::column_light::ColdStageLandSet;
use crate::column_production::ColumnProduction;
use crate::column_store_mail::ColumnStoreMail;
use crate::column_streams::{ColumnStreamSet, land_viewed_columns, report_player_views};
use crate::column_ticks_answer::ColumnTicksAnswer;
use crate::column_ticks_ask::ColumnTicksAsk;
use crate::column_ticks_exchange::ColumnTicksExchange;
use crate::heightmap::update_column_heightmaps;
use crate::hot_ticket::{
    hot_tickets_stale, raise_hot_ticket, release_hot_ticket, track_hot_tickets,
};
use crate::stored_columns_landing::{
    PendingColumnFacts, attach_column_facts, column_facts_pending, fetch_loading_columns,
    land_stored_columns,
};
use mcrs_minecraft_region_disk::stored_column::StoredColumn;

pub type ColumnStoreInput = StoreInput<ColumnPos, StoredColumn>;

pub type ColumnStoreOutput = StoreOutput<ColumnPos, StoredColumn>;

impl From<GenerationAnswer> for ColumnStoreOutput {
    fn from(answer: GenerationAnswer) -> Self {
        let key = answer.column;
        match answer.outcome {
            GenerationOutcome::Generated(chunk) => StoreOutput::Found {
                key,
                chunk: VersionedChunk {
                    version: ChunkVersion::default(),
                    chunk: *chunk,
                },
            },
            GenerationOutcome::Missing => StoreOutput::Missing { key },
            GenerationOutcome::Failed => StoreOutput::Failed { key },
        }
    }
}

pub struct ColumnStorePlugin {
    owned: Option<OwnedColumns>,
}

impl ColumnStorePlugin {
    #[must_use]
    pub fn new(owned: Option<OwnedColumns>) -> Self {
        Self { owned }
    }
}

#[derive(Resource, Default)]
pub struct ColumnStoreLink {
    owned: Option<OwnedColumns>,
    sent: Vec<ColumnStoreInput>,
    answers: Vec<ColumnStoreOutput>,
    written: ChunkVersion,
    pub(crate) reads: FxHashMap<ColumnPos, ColumnRead>,
    pub(crate) viewed: Vec<ViewedColumn>,
    pub(crate) fetched: VecDeque<FetchedColumn>,
    written_columns: FxHashMap<ColumnPos, ChunkVersion>,
    others: OtherColumns,
    asked: Vec<ColumnAsk>,
    out_asks: Vec<ColumnAsk>,
    out_answers: Vec<ColumnAnswer>,
    out_holds: Vec<ColumnHold>,
    generation: Generation,
    generation_asks: Vec<GenerationWant>,
    provisional: FxHashSet<ColumnPos>,
    interest_checks: Vec<ColumnPos>,
    refused: FxHashMap<ColumnPos, Vec<Entity>>,
    written_checks: Vec<ColumnPos>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Generation {
    #[default]
    Off,
    World,
}

pub(crate) struct ColumnRead {
    pub(crate) sections: Vec<Entity>,
    pub(crate) produced: Produced,
    pub(crate) at_least: ChunkVersion,
    pub(crate) from: ReadFrom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadFrom {
    Store,
    Generation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Produced {
    No,
    Yes,
}

pub(crate) struct ViewedColumn {
    pub(crate) column: ColumnPos,
    pub(crate) stored: StoredColumn,
    pub(crate) delivery: Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Version,
    Light,
}

pub(crate) struct FetchedColumn {
    pub(crate) column: ColumnPos,
    pub(crate) answer: FetchedAnswer,
}

pub(crate) enum FetchedAnswer {
    Stored(VersionedChunk<StoredColumn>),
    Generated(StoredColumn),
    Unheld,
}

impl ColumnStoreLink {
    #[must_use]
    pub fn new(owned: Option<OwnedColumns>) -> Self {
        Self {
            owned,
            ..Self::default()
        }
    }

    pub fn generate_through_world(&mut self) {
        self.generation = Generation::World;
    }

    #[must_use]
    pub fn generates(&self) -> bool {
        self.generation == Generation::World
    }

    pub fn take_generation_asks(&mut self, out: &mut Vec<GenerationWant>) {
        out.append(&mut self.generation_asks);
    }

    pub(crate) fn read_generated(&mut self, column: ColumnPos) -> bool {
        if !self.generates() {
            return false;
        }
        let Some(read) = self.reads.get_mut(&column) else {
            return false;
        };
        read.from = ReadFrom::Generation;
        let pin = if read.sections.is_empty() {
            Pin::View
        } else {
            Pin::Ticket
        };
        self.generation_asks.push(GenerationWant { column, pin });
        true
    }

    pub(crate) fn origin(&self, column: ColumnPos) -> ColumnOrigin {
        if !owned_columns::owns(self.owned.as_ref(), column) {
            return self.others.origin(column);
        }
        if self.written_columns.contains_key(&column) {
            ColumnOrigin::DataLayer
        } else {
            ColumnOrigin::Generation
        }
    }

    pub fn is_idle(&self) -> bool {
        self.sent.is_empty()
            && self.answers.is_empty()
            && self.reads.is_empty()
            && self.viewed.is_empty()
            && self.fetched.is_empty()
            && self.asked.is_empty()
            && self.out_asks.is_empty()
            && self.out_answers.is_empty()
            && self.out_holds.is_empty()
            && self.generation_asks.is_empty()
            && self.interest_checks.is_empty()
            && self.written_checks.is_empty()
    }

    pub(crate) fn report(&mut self, hold: ColumnHold) {
        if self
            .owned
            .is_some_and(|owned| owned.is_read_by_others(hold.column))
        {
            self.out_holds.push(hold);
        }
    }

    pub fn note_hold(&mut self, hold: ColumnHold) {
        self.others.note(hold);
    }

    pub fn receive_ask(&mut self, ask: ColumnAsk) {
        self.asked.push(ask);
    }

    pub(crate) fn has_asks(&self) -> bool {
        !self.asked.is_empty()
    }

    pub(crate) fn answer_asks(&mut self, mut reply: impl FnMut(ColumnPos) -> Option<OwnerReply>) {
        let out = &mut self.out_answers;
        self.asked.retain(|ask| match reply(ask.column) {
            Some(reply) => {
                out.push(ColumnAnswer {
                    to: ask.from,
                    column: ask.column,
                    reply,
                });
                false
            }
            None => true,
        });
    }

    pub fn receive_answer(&mut self, answer: ColumnAnswer) {
        let key = answer.column;
        match answer.reply {
            OwnerReply::Snapshot(chunk) => self.answers.push(StoreOutput::Found {
                key,
                chunk: VersionedChunk {
                    version: ChunkVersion::default(),
                    chunk: *chunk,
                },
            }),
            OwnerReply::NotHeld => self.sent.push(StoreInput::Get { key }),
        }
    }

    pub fn take_mail(&mut self, mail: &mut ColumnStoreMail) {
        mail.asks.append(&mut self.out_asks);
        mail.answers.append(&mut self.out_answers);
        mail.holds.append(&mut self.out_holds);
    }

    pub(crate) fn last_written(&self, column: ColumnPos) -> Option<ChunkVersion> {
        self.written_columns.get(&column).copied()
    }

    pub fn take_sent(&mut self, out: &mut Vec<ColumnStoreInput>) {
        out.append(&mut self.sent);
    }

    pub fn receive(&mut self, answers: Vec<ColumnStoreOutput>) {
        self.answers.extend(answers);
    }

    pub(crate) fn put(&mut self, column: ColumnPos, chunk: StoredColumn) {
        self.written = self.written.next();
        self.written_columns.insert(column, self.written);
        if self.generates() {
            self.written_checks.push(column);
        }
        self.report(ColumnHold {
            column,
            hold: Hold::Written,
        });
        self.sent.push(StoreInput::Put {
            key: column,
            chunk: VersionedChunk {
                version: self.written,
                chunk,
            },
        });
        if let Some(read) = self.reads.get_mut(&column) {
            read.at_least = self.written;
            read.from = ReadFrom::Store;
            self.sent.push(StoreInput::Get { key: column });
        }
    }

    pub(crate) fn keep_provisional(&mut self, column: ColumnPos, chunk: StoredColumn) {
        self.sent
            .push(StoreInput::PutProvisional { key: column, chunk });
        self.hold_provisional(column);
    }

    pub(crate) fn hold_provisional(&mut self, column: ColumnPos) {
        if !self.provisional.insert(column) {
            self.sent.push(StoreInput::Release { key: column });
        }
        self.interest_checks.push(column);
    }

    pub(crate) fn check_interest(&mut self, column: ColumnPos) {
        if self.provisional.contains(&column) {
            self.interest_checks.push(column);
        }
        self.check_written(column);
    }

    pub(crate) fn check_written(&mut self, column: ColumnPos) {
        if self.generates() && self.written_columns.contains_key(&column) {
            self.written_checks.push(column);
        }
    }

    pub(crate) fn release_provisional(&mut self, in_interest: impl Fn(ColumnPos) -> bool) {
        for column in self.interest_checks.drain(..) {
            if !self.reads.contains_key(&column)
                && !in_interest(column)
                && self.provisional.remove(&column)
            {
                self.sent.push(StoreInput::Release { key: column });
            }
        }
    }

    pub(crate) fn release_written(&mut self, in_use: impl Fn(ColumnPos) -> bool) {
        for column in self.written_checks.drain(..) {
            if !self.reads.contains_key(&column) && !in_use(column) {
                self.written_columns.remove(&column);
            }
        }
    }

    pub(crate) fn put_lit(&mut self, column: ColumnPos, chunk: VersionedChunk<StoredColumn>) {
        self.sent.push(StoreInput::Put { key: column, chunk });
    }

    pub(crate) fn settle(&mut self, column: ColumnPos, chunk: StoredColumn) {
        self.sent.push(StoreInput::Settle { key: column, chunk });
    }

    pub(crate) fn refuse(&mut self, column: ColumnPos, sections: Vec<Entity>) {
        if !sections.is_empty() {
            self.refused.insert(column, sections);
        }
    }

    pub(crate) fn refuses(&mut self, column: ColumnPos, section: Entity) -> bool {
        let Some(held) = self.refused.get_mut(&column) else {
            return false;
        };
        if !held.contains(&section) {
            held.push(section);
        }
        true
    }

    pub(crate) fn is_refused(&self, column: ColumnPos) -> bool {
        self.refused.contains_key(&column)
    }

    pub(crate) fn release_refused(&mut self, column: ColumnPos, section: Entity) {
        let Some(held) = self.refused.get_mut(&column) else {
            return;
        };
        held.retain(|&kept| kept != section);
        if held.is_empty() {
            self.refused.remove(&column);
        }
    }

    fn read(&mut self, column: ColumnPos) -> &mut ColumnRead {
        let origin = self.origin(column);
        self.reads.entry(column).or_insert_with(|| {
            let from = match (self.owned, origin, self.generation) {
                (Some(owned), ColumnOrigin::Owner, _) => {
                    self.out_asks.push(ColumnAsk {
                        from: owned.index(),
                        column,
                    });
                    ReadFrom::Store
                }
                _ => {
                    self.sent.push(StoreInput::Get { key: column });
                    ReadFrom::Store
                }
            };
            ColumnRead {
                sections: Vec::new(),
                produced: Produced::No,
                at_least: ChunkVersion::default(),
                from,
            }
        })
    }

    pub(crate) fn take(&mut self, column: ColumnPos, section: Entity) {
        let read = self.read(column);
        let pins = read.from == ReadFrom::Generation && read.sections.is_empty();
        read.sections.push(section);
        if pins {
            self.generation_asks.push(GenerationWant {
                column,
                pin: Pin::Ticket,
            });
        }
    }

    pub(crate) fn fetch(&mut self, column: ColumnPos) {
        self.read(column).produced = Produced::Yes;
    }

    pub(crate) fn outputs(&mut self) -> vec::Drain<'_, ColumnStoreOutput> {
        self.answers.drain(..)
    }

    pub(crate) fn take_viewed(&mut self) -> vec::Drain<'_, ViewedColumn> {
        self.viewed.drain(..)
    }

    pub(crate) fn next_fetched(&mut self) -> Option<FetchedColumn> {
        self.fetched.pop_front()
    }

    pub(crate) fn read_of(&self, column: ColumnPos) -> Option<&ColumnRead> {
        self.reads.get(&column)
    }

    pub(crate) fn take_read(&mut self, column: ColumnPos) -> Option<ColumnRead> {
        self.reads.remove(&column)
    }

    pub(crate) fn push_fetched(&mut self, column: ColumnPos, answer: FetchedAnswer) {
        self.fetched.push_back(FetchedColumn { column, answer });
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StoredColumnLandSet;

impl Plugin for ColumnStorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ColumnStoreLink::new(self.owned));
        app.init_resource::<ColumnProduction>();
        app.init_resource::<PendingColumnFacts>();
        app.add_message::<ColumnTicksAsk>();
        app.add_message::<ColumnTicksAnswer>();
        app.configure_sets(
            FixedUpdate,
            (
                ColumnTicksExchange::Ask,
                ColumnTicksExchange::Answer,
                ColumnTicksExchange::Use,
            )
                .chain()
                .in_set(ColumnCoolSet),
        );
        app.configure_sets(
            Last,
            (
                ColumnTicksExchange::Ask,
                ColumnTicksExchange::Answer,
                ColumnTicksExchange::Use,
            )
                .chain()
                .after(update_column_heightmaps),
        );
        app.configure_sets(
            FixedUpdate,
            ColdStageLandSet
                .in_set(TickSet::DomainInput)
                .after(StoredColumnLandSet),
        );
        app.add_observer(raise_hot_ticket);
        app.add_observer(release_hot_ticket);
        app.add_systems(
            FixedUpdate,
            (
                land_stored_columns
                    .in_set(TickSet::DomainInput)
                    .in_set(StoredColumnLandSet),
                (
                    mark_changed_sections.run_if(on_message::<BlockPlaced>),
                    mark_changed_block_entities,
                    ask_cold_column_ticks
                        .run_if(columns_cooling)
                        .in_set(ColumnTicksExchange::Ask),
                    write_cold_columns
                        .run_if(columns_cooling)
                        .in_set(ColumnTicksExchange::Use),
                )
                    .chain()
                    .in_set(ColumnCoolSet),
                fetch_loading_columns
                    .run_if(on_message::<SectionStageChanged>)
                    .in_set(ChunkSpawnSet)
                    .after(SectionEntitySet),
                attach_column_facts
                    .run_if(column_facts_pending)
                    .in_set(TickSet::Project)
                    .after(ColumnLifecycleSet)
                    .before(ColumnCoolSet)
                    .before(ColumnStreamSet),
                mark_final_light
                    .run_if(on_message::<ColumnLightSettled>)
                    .in_set(TickSet::Project)
                    .after(ColumnLifecycleSet)
                    .before(ColumnCoolSet),
                track_hot_tickets
                    .run_if(hot_tickets_stale)
                    .in_set(TickSet::Project)
                    .after(ColumnLifecycleSet)
                    .before(ColumnStreamSet),
                advance_production
                    .run_if(production_has_work)
                    .in_set(ColumnStreamSet)
                    .after(report_player_views)
                    .before(land_viewed_columns),
            ),
        );
        if self.owned.is_some() {
            app.add_systems(
                Last,
                answer_column_asks
                    .run_if(column_asks_pending)
                    .after(update_column_heightmaps),
            );
        }
        app.add_systems(
            Last,
            (
                ask_saved_column_ticks
                    .run_if(resource_exists::<SaveRequest>)
                    .in_set(ColumnTicksExchange::Ask),
                (
                    save_dirty_loaded_columns.run_if(resource_exists::<SaveRequest>),
                    save_all_loaded_columns.run_if(resource_exists::<SaveRequest>),
                )
                    .chain()
                    .in_set(ColumnTicksExchange::Use),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::entity::Entity;
    use mcrs_engine_cell::CellIndex;
    use mcrs_minecraft_engine_world::entity::player::chunk_view::ChunkTrackingView;
    use mcrs_voxel::SectionPos;

    #[test]
    fn a_column_never_written_here_asks_the_disk_before_the_world_generator() {
        let mut link = ColumnStoreLink::new(None);
        link.generate_through_world();
        let column = ColumnPos::new(3, 4);
        link.take(column, Entity::PLACEHOLDER);

        let mut asks = Vec::new();
        link.take_generation_asks(&mut asks);
        assert!(asks.is_empty(), "the generator waits for a missing answer");
        assert!(
            matches!(link.sent.first(), Some(StoreInput::Get { key }) if *key == column),
            "the data layer is asked first"
        );

        link.sent.clear();
        link.receive_answer(ColumnAnswer {
            to: CellIndex(0),
            column,
            reply: OwnerReply::NotHeld,
        });
        link.take_generation_asks(&mut asks);
        assert!(
            asks.is_empty(),
            "an owner that lets the column go does not send it to the generator"
        );
        assert!(
            matches!(link.sent.as_slice(), [StoreInput::Get { key }] if *key == column),
            "an owner that lets the column go sends the read to the data layer"
        );
    }

    fn releases(link: &mut ColumnStoreLink) -> Vec<ColumnPos> {
        let mut sent = Vec::new();
        link.take_sent(&mut sent);
        sent.into_iter()
            .filter_map(|input| match input {
                StoreInput::Release { key } => Some(key),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_cell_holds_a_provisional_column_once_and_releases_it_when_its_interest_ends() {
        let column = ColumnPos::new(3, 4);
        let far = ColumnPos::new(9, 9);
        let mut link = ColumnStoreLink::new(None);
        link.hold_provisional(column);
        link.hold_provisional(far);
        assert!(releases(&mut link).is_empty());
        link.hold_provisional(column);
        assert_eq!(releases(&mut link), [column], "a second hold is given back");

        link.release_provisional(|_| true);
        assert!(releases(&mut link).is_empty());
        assert!(link.is_idle());

        link.take(far, Entity::PLACEHOLDER);
        link.check_interest(column);
        link.check_interest(far);
        link.release_provisional(|_| false);
        assert_eq!(
            releases(&mut link),
            [column],
            "a waiting read keeps its column"
        );

        link.reads.clear();
        link.check_interest(far);
        link.release_provisional(|_| false);
        assert_eq!(releases(&mut link), [far]);
        link.check_interest(far);
        link.release_provisional(|_| false);
        assert!(releases(&mut link).is_empty(), "a column is released once");
    }

    #[test]
    fn a_view_that_moves_releases_the_provisional_columns_that_it_left() {
        let left = ColumnPos::new(3, 0);
        let reached = ColumnPos::new(8, 0);
        let mut link = ColumnStoreLink::new(None);
        link.hold_provisional(left);
        link.hold_provisional(reached);
        link.release_provisional(|_| true);
        let mut production = ColumnProduction::default();
        for x in [0, 10] {
            let mut views = vec![ChunkTrackingView::new(SectionPos::new(x, 0, 0), 2, 2)];
            production.screen(&mut views, None, &mut link);
        }

        link.release_provisional(|column| production.is_viewed(column));
        assert_eq!(releases(&mut link), [left]);
    }

    #[test]
    fn a_section_that_joins_a_view_read_in_generation_pins_the_column_by_its_ticket() {
        let column = ColumnPos::new(3, 4);
        let mut link = ColumnStoreLink::new(None);
        link.generate_through_world();
        link.fetch(column);
        assert!(
            link.read_generated(column),
            "the view read goes to generation"
        );
        let mut asks = Vec::new();
        link.take_generation_asks(&mut asks);
        assert_eq!(
            asks,
            [GenerationWant {
                column,
                pin: Pin::View
            }]
        );

        asks.clear();
        link.take(column, Entity::PLACEHOLDER);
        link.take(column, Entity::PLACEHOLDER);
        link.take_generation_asks(&mut asks);
        assert_eq!(
            asks,
            [GenerationWant {
                column,
                pin: Pin::Ticket
            }],
            "the first section raises the pin once"
        );
    }
}
