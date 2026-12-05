use std::mem;
use std::vec;

use bevy_ecs::prelude::Resource;
use mcrs_engine_store::{ChunkVersion, VersionedChunk};
use mcrs_minecraft_engine_world::entity::player::chunk_view::ChunkTrackingView;
use mcrs_minecraft_engine_world::voxel_update::BlockChange;
use mcrs_minecraft_engine_world::world::dimension::DimensionTypeConfig;
use mcrs_minecraft_engine_world::world::lifecycle::column_loading::ColumnLoading;
use mcrs_minecraft_engine_world::world::storage::column::ColumnIndex;
use mcrs_voxel::{ColumnPos, SectionPos};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::cold_light_edit::ColdLightEdit;
use crate::column_asks::ColumnOrigin;
use crate::column_light::ColumnLight;
use crate::column_snapshot::ColumnSnapshots;
use crate::column_store::{ColumnStoreLink, Delivery, FetchedAnswer, ViewedColumn};
use crate::wanted_column::{Ask, Changed, Content, Source, Wanted};
use mcrs_minecraft_region_disk::stored_column::StoredColumn;

#[derive(Resource, Default)]
pub struct ColumnProduction {
    wanted: FxHashMap<ColumnPos, Wanted>,
    fetching: FxHashMap<ColumnPos, Source>,
    lit_world: FxHashSet<ColumnPos>,
    light_edits: Vec<ColdLightEdit>,
    light_awaits: Vec<ColumnPos>,
    lit: Vec<ColumnLight>,
    halo_changes: Vec<BlockChange>,
    views: Vec<ChunkTrackingView>,
    dropped: FxHashSet<ColumnPos>,
    failed: FxHashSet<ColumnPos>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lights {
    Yes,
    No,
}

impl ColumnProduction {
    pub fn take_light_edits(&mut self) -> vec::Drain<'_, ColdLightEdit> {
        self.light_edits.drain(..)
    }

    pub fn take_light_awaits(&mut self) -> vec::Drain<'_, ColumnPos> {
        self.light_awaits.drain(..)
    }

    #[must_use]
    pub fn has_light_work(&self) -> bool {
        !self.light_edits.is_empty() || !self.light_awaits.is_empty()
    }

    pub fn lit(&mut self, light: ColumnLight) {
        self.lit.push(light);
    }

    pub fn is_idle(&self) -> bool {
        self.wanted.is_empty()
            && self.fetching.is_empty()
            && self.lit_world.is_empty()
            && self.light_edits.is_empty()
            && self.light_awaits.is_empty()
            && self.lit.is_empty()
            && self.halo_changes.is_empty()
    }

    pub(crate) fn views_match(&self, views: impl Iterator<Item = ChunkTrackingView>) -> bool {
        self.views.iter().copied().eq(views)
    }

    pub(crate) fn take_halo_changes(&mut self) -> Vec<BlockChange> {
        mem::take(&mut self.halo_changes)
    }

    pub fn note_halo_changes(&mut self, changes: impl IntoIterator<Item = BlockChange>) {
        self.halo_changes.extend(changes);
    }

    pub(crate) fn want(&mut self, column: ColumnPos, store: &ColumnStoreLink) {
        self.failed.remove(&column);
        self.wanted
            .entry(column)
            .or_insert_with(|| Wanted::new(Delivery::Version, store.last_written(column)))
            .delivery = Delivery::Version;
    }

    fn relight(&mut self, column: ColumnPos, store: &ColumnStoreLink) {
        self.wanted
            .entry(column)
            .or_insert_with(|| Wanted::new(Delivery::Light, store.last_written(column)));
    }

    fn fetch(
        &mut self,
        column: ColumnPos,
        loading: Option<&ColumnLoading>,
        store: &mut ColumnStoreLink,
    ) {
        if self.fetching.contains_key(&column) {
            return;
        }
        if store.is_refused(column) {
            self.drop_wanted(column, store);
            return;
        }
        let source = if loading.is_some_and(|loading| loading.is_column_loaded(column)) {
            Source::Dimension
        } else if self.failed.contains(&column) {
            self.drop_wanted(column, store);
            return;
        } else if store.origin(column) != ColumnOrigin::Generation {
            store.fetch(column);
            Source::DataLayer(ChunkVersion::default())
        } else if store.generates() {
            store.fetch(column);
            Source::Generation
        } else {
            self.drop_wanted(column, store);
            return;
        };
        self.fetching.insert(column, source);
    }

    fn drop_wanted(&mut self, column: ColumnPos, store: &mut ColumnStoreLink) {
        if self.wanted.remove(&column).is_some() {
            self.dropped.insert(column);
            store.check_written(column);
        }
    }

    pub(crate) fn has_dropped(&self) -> bool {
        !self.dropped.is_empty()
    }

    pub(crate) fn release_dropped(&mut self, mut released: impl FnMut(ColumnPos) -> bool) {
        let wanted = &self.wanted;
        self.dropped
            .retain(|column| wanted.contains_key(column) || !released(*column));
    }

    fn arrive(&mut self, column: ColumnPos, stored: StoredColumn, source: Source, lights: Lights) {
        self.fetching.remove(&column);
        if lights == Lights::Yes && self.views.iter().any(|view| view.reaches(column, 1)) {
            for (y, section) in (stored.min_section_y..).zip(&stored.sections) {
                self.light_edits.push(ColdLightEdit::Load {
                    pos: SectionPos::new(column.x, y, column.z),
                    blocks: section.blocks.clone(),
                });
            }
            self.lit_world.insert(column);
        }
        if let Some(wanted) = self.wanted.get_mut(&column)
            && wanted.content.is_none()
        {
            wanted.content = Some(Content { stored, source });
        }
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn wants(&self, column: ColumnPos) -> bool {
        self.wanted.contains_key(&column)
    }

    pub(crate) fn holds(&self, column: ColumnPos) -> bool {
        self.wanted.contains_key(&column) || self.fetching.contains_key(&column)
    }

    pub(crate) fn is_viewed(&self, column: ColumnPos) -> bool {
        self.views.iter().any(|view| view.reaches(column, 1))
    }

    pub(crate) fn screen(
        &mut self,
        views: &mut Vec<ChunkTrackingView>,
        rows: Option<&DimensionTypeConfig>,
        store: &mut ColumnStoreLink,
    ) {
        if *views == self.views {
            views.clear();
            return;
        }
        mem::swap(&mut self.views, views);
        check_left_columns(views, &self.views, store);
        views.clear();
        let views = &self.views;
        self.wanted.retain(|column, _| {
            let kept = views.iter().any(|view| view.reaches(*column, 0));
            if !kept {
                store.check_written(*column);
            }
            kept
        });
        self.failed
            .retain(|column| views.iter().any(|view| view.reaches(*column, 1)));
        let Some(rows) = rows else {
            return;
        };
        let first = rows.min_y >> SectionPos::BITS;
        let count = i32::try_from(rows.section_count).unwrap_or(0);
        let light_edits = &mut self.light_edits;
        self.lit_world.retain(|column| {
            if views.iter().any(|view| view.reaches(*column, 1)) {
                return true;
            }
            for y in first..first.saturating_add(count) {
                light_edits.push(ColdLightEdit::Unload {
                    pos: SectionPos::new(column.x, y, column.z),
                });
            }
            false
        });
    }

    fn finish(
        &mut self,
        column: ColumnPos,
        light: Option<ColumnLight>,
        loading: Option<&ColumnLoading>,
        store: &mut ColumnStoreLink,
    ) {
        let Some(wanted) = self.wanted.get_mut(&column) else {
            return;
        };
        let Some(content) = &wanted.content else {
            return;
        };
        let loaded = loading.is_some_and(|loading| loading.is_column_loaded(column));
        let stale = wanted.changed == Changed::Yes
            || store.last_written(column) != wanted.written
            || (loaded && content.source != Source::Dimension);
        if stale {
            wanted.content = None;
            wanted.changed = Changed::No;
            wanted.ring_changed = Changed::No;
            wanted.written = store.last_written(column);
            wanted.light = Ask::NotAsked;
            return;
        }
        let Some(wanted) = self.wanted.remove(&column) else {
            return;
        };
        store.check_written(column);
        let Some(Content { mut stored, source }) = wanted.content else {
            return;
        };
        let relit = light.is_some();
        if let Some(light) = light {
            for section in light.sections {
                let Some(index) = section
                    .y
                    .checked_sub(stored.min_section_y)
                    .and_then(|index| usize::try_from(index).ok())
                else {
                    continue;
                };
                if let Some(held) = stored.sections.get_mut(index) {
                    held.block_light = Some(section.block_light);
                    held.sky_light = Some(section.sky_light);
                }
            }
        }
        match source {
            Source::Generation => store.settle(column, stored.clone()),
            Source::DataLayer(version) if relit => store.put_lit(
                column,
                VersionedChunk {
                    version,
                    chunk: stored.clone(),
                },
            ),
            Source::DataLayer(_) | Source::Dimension => {}
        }
        store.viewed.push(ViewedColumn {
            column,
            stored,
            delivery: wanted.delivery,
        });
    }

    pub(crate) fn note_block_changes(
        &mut self,
        changes: impl IntoIterator<Item = BlockChange>,
        lit_by_data_layer: impl Fn(ColumnPos) -> bool,
        store: &ColumnStoreLink,
        lights: Lights,
    ) {
        for BlockChange { pos, state } in changes {
            let column = ColumnPos::from(pos);
            if self.lit_world.contains(&column) {
                self.light_edits
                    .push(ColdLightEdit::SetBlock { pos, state });
            }
            if let Some(wanted) = self.wanted.get_mut(&column)
                && wanted
                    .content
                    .as_ref()
                    .is_some_and(|content| content.source == Source::Dimension)
            {
                wanted.changed = Changed::Yes;
            }
            if lights == Lights::No {
                continue;
            }
            for near in column.square(1) {
                match self.wanted.get_mut(&near) {
                    Some(wanted) if wanted.light == Ask::Asked => {
                        wanted.ring_changed = Changed::Yes;
                    }
                    Some(_) => {}
                    None => {
                        if lit_by_data_layer(near) {
                            self.relight(near, store);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn take_store_answers(&mut self, store: &mut ColumnStoreLink, lights: Lights) {
        while let Some(fetched) = store.next_fetched() {
            let column = fetched.column;
            if self
                .fetching
                .get(&column)
                .is_none_or(|source| *source == Source::Dimension)
            {
                continue;
            }
            match fetched.answer {
                FetchedAnswer::Stored(chunk) => {
                    self.arrive(
                        column,
                        chunk.chunk,
                        Source::DataLayer(chunk.version),
                        lights,
                    );
                }
                FetchedAnswer::Generated(chunk) => {
                    self.arrive(column, chunk, Source::Generation, lights);
                }
                FetchedAnswer::Unheld => {
                    self.fetching.remove(&column);
                    self.drop_wanted(column, store);
                    if self.is_viewed(column) {
                        self.failed.insert(column);
                    }
                    if self.lit_world.contains(&column) {
                        continue;
                    }
                    for near in column.square(1) {
                        if self
                            .wanted
                            .get(&near)
                            .is_some_and(|wanted| waits_for_ring(wanted, lights))
                        {
                            self.drop_wanted(near, store);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn take_snapshots(
        &mut self,
        dim_row: Option<(&ColumnLoading, &ColumnIndex, &DimensionTypeConfig)>,
        snapshots: &ColumnSnapshots,
        store: &mut ColumnStoreLink,
        lights: Lights,
        pending: &mut Vec<ColumnPos>,
    ) {
        pending.extend(
            self.fetching
                .iter()
                .filter(|(_, source)| **source == Source::Dimension)
                .map(|(column, _)| *column),
        );
        pending.sort_unstable();
        for column in pending.drain(..) {
            let Some((_, index, _)) = dim_row.filter(|(loading, ..)| {
                loading.is_column_loaded(column) && !store.is_refused(column)
            }) else {
                self.fetching.remove(&column);
                self.fetch(column, None, store);
                continue;
            };
            if let Some(stored) = index
                .get(&column)
                .and_then(|slot| snapshots.take_unlit(slot.entity))
            {
                self.arrive(column, stored, Source::Dimension, lights);
            }
        }
    }

    pub(crate) fn take_light(
        &mut self,
        loading: Option<&ColumnLoading>,
        store: &mut ColumnStoreLink,
    ) {
        for light in mem::take(&mut self.lit) {
            let column = light.column;
            let Some(wanted) = self
                .wanted
                .get_mut(&column)
                .filter(|wanted| wanted.light == Ask::Asked)
            else {
                continue;
            };
            if wanted.ring_changed == Changed::Yes {
                wanted.ring_changed = Changed::No;
                wanted.light = Ask::NotAsked;
                continue;
            }
            self.finish(column, Some(light), loading, store);
        }
    }

    pub(crate) fn move_wanted(
        &mut self,
        loading: Option<&ColumnLoading>,
        store: &mut ColumnStoreLink,
        lights: Lights,
        pending: &mut Vec<ColumnPos>,
    ) {
        pending.extend(self.wanted.keys().copied());
        pending.sort_unstable();
        for column in pending.drain(..) {
            let Some(wanted) = self.wanted.get(&column) else {
                continue;
            };
            if wanted.content.is_none() {
                self.fetch(column, loading, store);
                continue;
            }
            if wanted.light != Ask::NotAsked {
                continue;
            }
            if !waits_for_ring(wanted, lights) {
                self.finish(column, None, loading, store);
                continue;
            }
            let mut ring_held = true;
            for neighbour in column.square(1) {
                if !self.lit_world.contains(&neighbour) {
                    ring_held = false;
                    self.fetch(neighbour, loading, store);
                }
            }
            if ring_held && let Some(wanted) = self.wanted.get_mut(&column) {
                wanted.light = Ask::Asked;
                self.light_awaits.push(column);
            }
        }
    }
}

fn waits_for_ring(wanted: &Wanted, lights: Lights) -> bool {
    wanted.light == Ask::NotAsked
        && lights == Lights::Yes
        && wanted
            .content
            .as_ref()
            .is_some_and(|content| !content.stored.is_lit() || wanted.delivery != Delivery::Version)
}

fn check_left_columns(
    old: &[ChunkTrackingView],
    new: &[ChunkTrackingView],
    store: &mut ColumnStoreLink,
) {
    visit_left_columns(old, new, |column| store.check_interest(column));
}

struct Span {
    min: i32,
    max: i32,
}

impl Span {
    fn around(center: i32, reach: i32) -> Self {
        Self {
            min: center.saturating_sub(reach),
            max: center.saturating_add(reach),
        }
    }
}

fn visit_left_columns(
    old: &[ChunkTrackingView],
    new: &[ChunkTrackingView],
    mut visit: impl FnMut(ColumnPos),
) {
    for view in old {
        if new.contains(view) {
            continue;
        }
        let reach = i32::from(view.distance).saturating_add(1);
        let xs = Span::around(view.center.x, reach);
        let zs = Span::around(view.center.z, reach);
        let successor = new.iter().min_by_key(|candidate| {
            i64::from(candidate.center.x.abs_diff(view.center.x))
                + i64::from(candidate.center.z.abs_diff(view.center.z))
        });
        let kept = successor.and_then(|successor| {
            let reach = i32::from(successor.distance).saturating_add(1);
            let kept_xs = Span::around(successor.center.x, reach);
            let kept_zs = Span::around(successor.center.z, reach);
            let overlaps = kept_xs.min <= xs.max
                && kept_xs.max >= xs.min
                && kept_zs.min <= zs.max
                && kept_zs.max >= zs.min;
            overlaps.then_some((kept_xs, kept_zs))
        });
        let mut left = |x_min: i32, x_max: i32, z_min: i32, z_max: i32| {
            for x in x_min..=x_max {
                for z in z_min..=z_max {
                    let column = ColumnPos::new(x, z);
                    if !new.iter().any(|view| view.reaches(column, 1)) {
                        visit(column);
                    }
                }
            }
        };
        let Some((kept_xs, kept_zs)) = kept else {
            left(xs.min, xs.max, zs.min, zs.max);
            continue;
        };
        let inner_xs = Span {
            min: xs.min.max(kept_xs.min),
            max: xs.max.min(kept_xs.max),
        };
        let inner_zs = Span {
            min: zs.min.max(kept_zs.min),
            max: zs.max.min(kept_zs.max),
        };
        if inner_xs.min > xs.min {
            left(xs.min, inner_xs.min - 1, zs.min, zs.max);
        }
        if inner_xs.max < xs.max {
            left(inner_xs.max + 1, xs.max, zs.min, zs.max);
        }
        if inner_zs.min > zs.min {
            left(inner_xs.min, inner_xs.max, zs.min, inner_zs.min - 1);
        }
        if inner_zs.max < zs.max {
            left(inner_xs.min, inner_xs.max, inner_zs.max + 1, zs.max);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute_force(old: &[ChunkTrackingView], new: &[ChunkTrackingView]) -> Vec<ColumnPos> {
        let mut columns = Vec::new();
        for view in old {
            if new.contains(view) {
                continue;
            }
            let reach = i32::from(view.distance) + 1;
            for x in view.center.x - reach..=view.center.x + reach {
                for z in view.center.z - reach..=view.center.z + reach {
                    let column = ColumnPos::new(x, z);
                    if !new.iter().any(|view| view.reaches(column, 1)) {
                        columns.push(column);
                    }
                }
            }
        }
        columns.sort_unstable();
        columns
    }

    fn view(x: i32, z: i32, distance: u8) -> ChunkTrackingView {
        ChunkTrackingView::new(SectionPos::new(x, 0, z), distance, 2)
    }

    #[test]
    fn a_dimension_without_generation_drops_a_column_outside_its_loaded_area() {
        let column = ColumnPos::new(40, 0);
        let mut store = ColumnStoreLink::new(None);
        let mut production = ColumnProduction::default();
        let mut views = vec![view(40, 0, 2)];
        production.screen(&mut views, None, &mut store);
        production.want(column, &store);
        let mut pending = Vec::new();
        let loading = ColumnLoading::bounded(0..=0);
        production.move_wanted(Some(&loading), &mut store, Lights::No, &mut pending);

        assert!(
            production.is_idle(),
            "a column that nothing can produce leaves no production work"
        );
        assert!(store.is_idle(), "the store gets no read for it");
    }

    #[test]
    fn moved_views_visit_the_columns_the_brute_force_visits() {
        let cases: [(&[ChunkTrackingView], &[ChunkTrackingView]); 7] = [
            (&[view(0, 0, 6)], &[view(1, 0, 6)]),
            (&[view(0, 0, 6)], &[view(-3, 2, 6)]),
            (&[view(0, 0, 6)], &[view(100, 100, 6)]),
            (&[view(0, 0, 6)], &[view(0, 0, 3)]),
            (&[view(0, 0, 3)], &[view(2, 0, 6)]),
            (&[view(0, 0, 6)], &[]),
            (
                &[view(0, 0, 4), view(20, 0, 4)],
                &[view(1, 0, 4), view(5, 0, 4)],
            ),
        ];
        for (old, new) in cases {
            let mut visited = Vec::new();
            visit_left_columns(old, new, |column| visited.push(column));
            visited.sort_unstable();
            assert_eq!(visited, brute_force(old, new), "old {old:?} new {new:?}");
        }
    }
}
