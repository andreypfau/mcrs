use std::collections::BinaryHeap;

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::tasks::{Task, futures::check_ready};
use mcrs_minecraft_client_world::column::Column;
use mcrs_minecraft_client_world::column_change::ColumnChange;
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_client_world::columns::Columns;
use mcrs_minecraft_client_world::extent::Extent;
#[cfg(feature = "dev")]
use mcrs_minecraft_engine_world::world::lifecycle::trace::{ColumnStage, TraceEvent};
use mcrs_minecraft_mesh::SECTION_SIZE;
use mcrs_voxel::{BlockPos, ColumnPos, LocalPos, SectionPos};

use crate::block_catalog::BlockCatalog;
use crate::cave::NO_SLOT;
use crate::column_tints::ColumnTints;
use crate::section_drawn::SectionDrawn;
use crate::sections::{Resident, Sections, Work};
use crate::stream_focus::StreamFocus;
use mcrs_minecraft_mesh::arena::{Arena, Block};
use mcrs_minecraft_mesh::pack::QUAD_WORDS;
use mcrs_minecraft_mesh::{Draw, DrawKind, Group, QuadFormat, Scratch, SectionMesh};
use mcrs_minecraft_render::{Budget, FACE_BYTES, Placement, SectionDesc, Upload, Uploads};

const HYSTERESIS: f32 = (16 * SECTION_SIZE) as f32;

type MeshingSection = ([i32; 3], u32, Task<(SectionMesh, Scratch)>);
type FarthestResidents = ([i32; 3], BinaryHeap<(u32, [i32; 3])>);

#[derive(Resource)]
pub struct Loader {
    columns: usize,
    sections_total: usize,
    sections: Sections,
    stale: HashSet<[i32; 3]>,
    geometry: Vec<Placement>,
    replaced: Vec<Resident>,
    retired_blocks: Vec<Block>,
    meshing: Vec<MeshingSection>,
    landed: Vec<Landed>,
    scratches: Vec<Scratch>,
    buckets: [DrawBucket; DrawKind::COUNT],
    owners: Vec<[i32; 3]>,
    slots: usize,
    free_slots: Vec<u32>,
    slots_used: u32,
    dirty: bool,
    anchor: Vec3,
    evicted: usize,
    farthest: Option<FarthestResidents>,
    quads: Arena,
    models: Arena,
    faces: Arena,
    groups: Arena,
    #[cfg(feature = "dev")]
    trace: Vec<TraceEvent>,
}

struct DrawBucket {
    groups: Vec<Group>,
    block: Block,
    quads_end: u32,
    dead: usize,
    touched: Vec<(u32, u32)>,
    rebuild: bool,
    starved: bool,
}

impl Loader {
    pub fn new(budget: &Budget) -> Self {
        Self {
            columns: 0,
            sections_total: 0,
            sections: Sections::default(),
            stale: HashSet::new(),
            geometry: Vec::new(),
            replaced: Vec::new(),
            retired_blocks: Vec::new(),
            meshing: Vec::new(),
            landed: Vec::new(),
            scratches: Vec::new(),
            buckets: std::array::from_fn(|_| DrawBucket::new()),
            owners: vec![[0; 3]; budget.sections],
            slots: budget.sections,
            free_slots: Vec::new(),
            slots_used: 0,
            dirty: false,
            anchor: Vec3::splat(f32::MAX),
            evicted: 0,
            farthest: None,
            quads: Arena::new(budget.quads),
            models: Arena::new(budget.models),
            faces: Arena::new(budget.faces),
            groups: Arena::new(budget.groups),
            #[cfg(feature = "dev")]
            trace: Vec::new(),
        }
    }

    #[cfg(feature = "dev")]
    pub(crate) fn drain_traces(&mut self) -> impl Iterator<Item = TraceEvent> + '_ {
        self.trace.drain(..)
    }

    #[cfg(feature = "dev")]
    pub(crate) fn has_traces(&self) -> bool {
        !self.trace.is_empty()
    }

    #[cfg(feature = "dev")]
    pub(crate) fn clear_traces(&mut self) {
        self.trace.clear();
    }

    pub(crate) fn status(&self, uploads_waiting: usize) -> Status {
        Status {
            columns: self.columns,
            sections: self.sections.resident_count(),
            sections_total: self.sections_total,
            evicted: self.evicted,
            quads: self.quads.held() as f32 / self.quads.capacity() as f32,
            models: self.models.held() as f32 / self.models.capacity() as f32,
            faces: self.faces.held() as f32 / self.faces.capacity() as f32,
            groups: self.groups.held() as f32 / self.groups.capacity() as f32,
            queued: self.sections.queued(),
            meshing: self.meshing.len(),
            uploads_waiting,
        }
    }

    #[must_use]
    pub(crate) fn idle(&self) -> bool {
        self.meshing.is_empty() && !self.dirty && self.sections.queued() == 0
    }

    pub(crate) fn reanchor(&mut self, eye: Vec3, focus: &StreamFocus) {
        if eye.distance(self.anchor) > HYSTERESIS {
            self.anchor = eye;
            self.requeue_deferred(focus);
        }
    }

    pub(crate) fn mark_all_stale(&mut self) {
        let drawn = self.sections.residents().map(|(at, _)| at);
        let meshing = self.meshing.iter().map(|(at, _, _)| *at);
        self.stale.extend(drawn.chain(meshing));
    }

    pub(crate) fn place_ready(
        &mut self,
        store: &ColumnStore,
        focus: &StreamFocus,
        drawn: &mut Messages<SectionDrawn>,
    ) {
        let mut landed = std::mem::take(&mut self.landed);
        self.meshing
            .retain_mut(|(at, slot, task)| match check_ready(task) {
                Some(done) => {
                    landed.push((*at, *slot, done));
                    false
                }
                None => true,
            });
        for (at, slot, (mesh, scratch)) in landed.drain(..) {
            self.scratches.push(scratch);
            if self.discard_orphan(at, slot, store, focus) {
                continue;
            }
            self.land(mesh, slot, focus, drawn);
        }
        self.landed = landed;
        self.remesh_stale(store, focus, drawn);
    }

    #[must_use]
    pub(crate) fn meshing_room(&self, in_flight: usize) -> usize {
        in_flight.saturating_sub(self.meshing.len())
    }

    pub(crate) fn start_meshing(
        &mut self,
        at: [i32; 3],
        slot: u32,
        spawn: impl FnOnce(Scratch) -> Task<(SectionMesh, Scratch)>,
    ) {
        let scratch = self.scratches.pop().unwrap_or_default();
        self.sections.start_meshing(at);
        self.meshing.push((at, slot, spawn(scratch)));
    }

    fn surrounded(&self, pos: ColumnPos, store: &ColumnStore) -> bool {
        (-1..=1).all(|dz| (-1..=1).all(|dx| store.holds(ColumnPos::new(pos.x + dx, pos.z + dz))))
    }

    fn meshable(&self, at: [i32; 3], store: &ColumnStore) -> bool {
        !self.sections.is_meshing(at)
            && store
                .stored_section(SectionPos::new(at[0], at[1], at[2]))
                .is_some()
            && self.surrounded(ColumnPos::new(at[0], at[2]), store)
    }

    #[cfg(any(test, all(feature = "control", unix)))]
    pub(crate) fn meshed_around(
        &self,
        store: &ColumnStore,
        center: ColumnPos,
        radius: i32,
    ) -> bool {
        let Some(extent) = store.extent() else {
            return false;
        };
        let sections = i32::try_from(extent.sections).unwrap_or(i32::MAX);
        let heights = extent.min_section_y..extent.min_section_y.saturating_add(sections);
        center.square(radius).all(|column| {
            store.holds(column)
                && heights.clone().all(|y| {
                    let at = [column.x, y, column.z];
                    self.sections.work(at) == Work::Idle
                        && (self.sections.resident(at).is_some()
                            || store
                                .stored_section(SectionPos::new(at[0], at[1], at[2]))
                                .is_none())
                })
        })
    }

    pub(crate) fn camera_section_drawable(&self, store: &ColumnStore, focus: &StreamFocus) -> bool {
        let at = focus.section();
        let Some(extent) = store.extent() else {
            return false;
        };
        let sections = i32::try_from(extent.sections).unwrap_or(i32::MAX);
        if !(extent.min_section_y..extent.min_section_y.saturating_add(sections)).contains(&at[1]) {
            return true;
        }
        if !self.surrounded(ColumnPos::new(at[0], at[2]), store) {
            return false;
        }
        self.sections.resident(at).is_some()
            || (self.sections.work(at) == Work::Idle
                && store
                    .stored_section(SectionPos::new(at[0], at[1], at[2]))
                    .is_none())
    }

    pub(crate) fn rebuild_blended(&mut self) {
        for (index, bucket) in self.buckets.iter_mut().enumerate() {
            if blended(index) && bucket.live() != 0 {
                bucket.rebuild = true;
                self.dirty = true;
            }
        }
    }

    pub(crate) fn enqueue(&mut self, at: [i32; 3], focus: &StreamFocus) {
        self.sections.enqueue(at, focus.section());
    }

    fn enqueue_around(
        &mut self,
        pos: ColumnPos,
        extent: Extent,
        store: &ColumnStore,
        focus: &StreamFocus,
    ) {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let column = ColumnPos::new(pos.x + dx, pos.z + dz);
                if !self.surrounded(column, store) {
                    continue;
                }
                for step in 0..extent.sections {
                    let at = [column.x, extent.min_section_y + step as i32, column.z];
                    if self.sections.resident(at).is_none() && self.meshable(at, store) {
                        self.enqueue(at, focus);
                    }
                }
            }
        }
    }

    fn mark_stale_around(&mut self, at: BlockPos) {
        let section = SectionPos::from(at);
        let local = LocalPos::from(at);
        let reach = |coordinate: u8| {
            let low = if coordinate == 0 { -1 } else { 0 };
            let high = if usize::from(coordinate) == SectionPos::MASK {
                1
            } else {
                0
            };
            low..=high
        };
        for dy in reach(local.y()) {
            for dz in reach(local.z()) {
                for dx in reach(local.x()) {
                    self.stale
                        .insert([section.x + dx, section.y + dy, section.z + dz]);
                }
            }
        }
    }

    fn remesh_stale(
        &mut self,
        store: &ColumnStore,
        focus: &StreamFocus,
        drawn: &mut Messages<SectionDrawn>,
    ) {
        for at in std::mem::take(&mut self.stale) {
            if self.sections.is_meshing(at) {
                self.stale.insert(at);
            } else if self.meshable(at, store) {
                self.enqueue(at, focus);
            } else {
                self.evict(at, drawn);
            }
        }
    }

    fn discard_orphan(
        &mut self,
        at: [i32; 3],
        slot: u32,
        store: &ColumnStore,
        focus: &StreamFocus,
    ) -> bool {
        if self.sections.finish_meshing(at) != Some(true) {
            return false;
        }
        self.free_slots.push(slot);
        if self.meshable(at, store) {
            self.enqueue(at, focus);
        }
        true
    }

    fn requeue_deferred(&mut self, focus: &StreamFocus) {
        self.sections.requeue_deferred(focus.section());
    }

    pub(crate) fn take_wanted(
        &mut self,
        want: usize,
        store: &ColumnStore,
        focus: &StreamFocus,
    ) -> Vec<[i32; 3]> {
        if want == 0 || self.sections.queued() == 0 {
            return Vec::new();
        }
        let camera = focus.section();
        let mut taken = Vec::with_capacity(want);
        while taken.len() < want {
            let Some(at) = self.sections.pop_nearest(camera) else {
                break;
            };
            if self.meshable(at, store) {
                taken.push(at);
            }
        }
        taken
    }

    fn victim(&mut self, candidate: f32, focus: &StreamFocus) -> Option<[i32; 3]> {
        let camera = focus.section();
        if self
            .farthest
            .as_ref()
            .is_none_or(|(built, _)| *built != camera)
        {
            let heap = self
                .sections
                .residents()
                .map(|(at, _)| (heap_key(camera, at), at))
                .collect();
            self.farthest = Some((camera, heap));
        }
        let eye = focus.eye();
        let (_, heap) = self.farthest.as_mut()?;
        while let Some(&(_, at)) = heap.peek() {
            if self.sections.resident(at).is_none() {
                heap.pop();
                continue;
            }
            return worth_evicting(distance_from(eye, at), candidate).then(|| {
                heap.pop();
                at
            });
        }
        None
    }

    fn placed(&mut self, at: [i32; 3]) {
        if let Some((camera, heap)) = &mut self.farthest {
            heap.push((heap_key(*camera, at), at));
        }
    }

    pub(crate) fn take_slot(&mut self) -> Option<u32> {
        if let Some(slot) = self.free_slots.pop() {
            return Some(slot);
        }
        ((self.slots_used as usize) < self.slots).then(|| {
            self.slots_used += 1;
            self.slots_used - 1
        })
    }

    fn evict(&mut self, section: [i32; 3], drawn: &mut Messages<SectionDrawn>) {
        if let Some(held) = self.sections.take_resident(section) {
            self.release(section, held, drawn);
        }
    }

    fn release(&mut self, section: [i32; 3], held: Resident, drawn: &mut Messages<SectionDrawn>) {
        if held.slot != NO_SLOT {
            self.doom(&held);
            for (bucket, &(first, count)) in self.buckets.iter_mut().zip(&held.groups) {
                kill(bucket, first, count);
                bucket.touched.push((first, first + count));
            }
            self.free_slots.push(held.slot);
        }
        self.free_room(&held);
        drawn.write(SectionDrawn::Forgotten { section });
        self.evicted += 1;
    }

    fn doom(&mut self, held: &Resident) {
        for (bucket, &(_, count)) in self.buckets.iter_mut().zip(&held.groups) {
            bucket.dead += count as usize;
            if count != 0 && bucket.dead * 2 >= bucket.groups.len() {
                bucket.rebuild = true;
            }
        }
        self.dirty = true;
    }

    fn free_room(&mut self, held: &Resident) {
        self.quads.free(held.quads);
        self.models.free(held.models);
        self.faces.free(held.faces);
    }

    pub(crate) fn adopt<'a>(
        &mut self,
        changes: impl IntoIterator<Item = &'a ColumnChange>,
        store: &ColumnStore,
        catalog: &mut BlockCatalog,
        tints: &mut ColumnTints,
        focus: &StreamFocus,
        drawn: &mut Messages<SectionDrawn>,
    ) {
        let extent = store.extent();
        for change in changes {
            match change {
                &ColumnChange::Departed(pos, ref column) => {
                    #[cfg(feature = "dev")]
                    self.trace.push(TraceEvent::Forget(pos));
                    self.columns -= 1;
                    tints.forget(pos);
                    self.depart_column(pos, column, drawn);
                }
                &ColumnChange::Arrived(pos, ref column) => {
                    #[cfg(feature = "dev")]
                    self.trace
                        .push(TraceEvent::mark(pos, ColumnStage::Received));
                    self.columns += 1;
                    tints.owe(pos);
                    self.count_sections(column, catalog);
                    if let Some(extent) = extent {
                        self.enqueue_around(pos, extent, store, focus);
                    }
                }
                ColumnChange::Filled(_) => self.sections_total += 1,
                ColumnChange::Signed(_) => {}
                &ColumnChange::Reblocked(at, state) => {
                    catalog.owe(state.number());
                    self.mark_stale_around(at);
                }
                &ColumnChange::Relit(pos, ref rows) => self.stale_lit_rows(pos, rows),
            }
        }
    }

    fn depart_column(
        &mut self,
        pos: ColumnPos,
        column: &Column,
        drawn: &mut Messages<SectionDrawn>,
    ) {
        for (sy, section) in column.sections() {
            if section.is_some() {
                self.sections_total -= 1;
            }
            let at = [pos.x, sy, pos.z];
            self.sections.depart(at);
            self.evict(at, drawn);
        }
    }

    fn count_sections(&mut self, column: &Column, catalog: &mut BlockCatalog) {
        for (_, section) in column.sections() {
            let Some(section) = section else { continue };
            self.sections_total += 1;
            for &state in &section.states {
                catalog.owe(state.number());
            }
        }
    }

    fn stale_lit_rows(&mut self, pos: ColumnPos, rows: &[i32]) {
        for &sy in rows {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        self.stale.insert([pos.x + dx, sy + dy, pos.z + dz]);
                    }
                }
            }
        }
    }

    fn reserve(&mut self, mesh: &SectionMesh) -> Option<[Block; 3]> {
        let quads = self.quads.alloc(mesh.greedy.len());
        let models = self.models.alloc(mesh.model_quads());
        let faces = self.faces.alloc(mesh.faces.len());
        match (quads, models, faces) {
            (Some(quads), Some(models), Some(faces)) => Some([quads, models, faces]),
            (quads, models, faces) => {
                if let Some(quads) = quads {
                    self.quads.free(quads);
                }
                if let Some(models) = models {
                    self.models.free(models);
                }
                if let Some(faces) = faces {
                    self.faces.free(faces);
                }
                None
            }
        }
    }

    fn place(
        &mut self,
        mesh: SectionMesh,
        slot: u32,
        drawn: &mut Messages<SectionDrawn>,
    ) -> Result<(), Box<SectionMesh>> {
        let mut first = 0usize;
        let mut ends = [0u32; DrawKind::COUNT];
        for ((bucket, draw), end) in self.buckets.iter().zip(&mesh.draws).zip(&mut ends) {
            let run = draw.group_count as usize;
            let Some(groups) = mesh.groups.get(first..first + run) else {
                return Err(Box::new(mesh));
            };
            *end = bucket.quads_end;
            for group in groups {
                let Some(next) = end.checked_add(group.quad_count) else {
                    return Err(Box::new(mesh));
                };
                *end = next;
            }
            first += run;
        }

        let Some([quads, models, faces]) = self.reserve(&mesh) else {
            return Err(Box::new(mesh));
        };

        let mut placed = mesh.groups;
        let mut first = 0usize;
        let mut ranges = [(0u32, 0u32); DrawKind::COUNT];
        for (((index, bucket), kind), end) in self
            .buckets
            .iter_mut()
            .enumerate()
            .zip(DrawKind::ALL)
            .zip(ends)
        {
            let run = mesh.draws[index].group_count as usize;
            let base = match kind.format {
                QuadFormat::Greedy => quads.offset,
                QuadFormat::Model => models.offset,
            } as u32;
            bucket.quads_end = end;
            for group in &mut placed[first..first + run] {
                group.quad_base += base;
            }
            if run != 0 {
                let at = bucket.groups.len() as u32;
                bucket.groups.extend_from_slice(&placed[first..first + run]);
                ranges[index] = (at, run as u32);
                bucket.touched.push((at, at + run as u32));
                if kind.translucent() || bucket.groups.len() > bucket.block.capacity() {
                    bucket.rebuild = true;
                }
            }
            first += run;
        }

        let section = mesh.section;
        let slot = if placed.is_empty() {
            self.free_slots.push(slot);
            NO_SLOT
        } else {
            self.dirty = true;
            self.owners[slot as usize] = section;
            self.geometry.push(Placement {
                quads: ((quads.offset * QUAD_WORDS * 4) as u64, mesh.greedy),
                vertices: ((models.offset * 4 * 3 * 4) as u64, mesh.models),
                faces: ((faces.offset * FACE_BYTES) as u64, mesh.faces),
                sections: (
                    (slot as usize * size_of::<SectionDesc>()) as u64,
                    vec![SectionDesc {
                        section,
                        scale: 1,
                        face_base: faces.offset as u32,
                    }],
                ),
                ..Placement::default()
            });
            slot
        };
        drawn.write(SectionDrawn::Laid {
            section,
            slot,
            connectivity: mesh.connectivity,
        });
        #[cfg(feature = "dev")]
        self.trace.push(TraceEvent::mark(
            ColumnPos::new(section[0], section[2]),
            ColumnStage::Meshed,
        ));
        self.settle(
            section,
            Resident {
                quads,
                models,
                faces,
                slot,
                groups: ranges,
            },
        );
        Ok(())
    }

    fn settle(&mut self, section: [i32; 3], held: Resident) {
        let Some(replaced) = self.sections.settle(section, held) else {
            return;
        };
        if replaced.slot == NO_SLOT {
            self.free_room(&replaced);
        } else {
            self.doom(&replaced);
            self.replaced.push(replaced);
        }
    }

    fn touched_runs(&mut self) -> Vec<(u64, Vec<Group>)> {
        let mut runs = Vec::new();
        for bucket in &mut self.buckets {
            let capacity = bucket.block.capacity() as u32;
            let mut ranges = std::mem::take(&mut bucket.touched);
            ranges.sort_unstable();
            let mut merged: Vec<(u32, u32)> = Vec::new();
            for (first, end) in ranges.drain(..) {
                let end = end.min(capacity);
                if first >= end {
                    continue;
                }
                match merged.last_mut() {
                    Some(last) if first <= last.1 + RUN_GAP => last.1 = last.1.max(end),
                    _ => merged.push((first, end)),
                }
            }
            for (first, end) in merged {
                bucket.write(first, end, &mut runs);
            }
            bucket.touched = ranges;
        }
        runs
    }

    fn draws(&self) -> Vec<Draw> {
        self.buckets
            .iter()
            .zip(DrawKind::ALL)
            .map(|(bucket, kind)| Draw {
                kind,
                first_group: bucket.block.offset as u32,
                group_count: bucket.groups.len().min(bucket.block.capacity()) as u32,
                quad_count: bucket.quads_end,
            })
            .collect()
    }

    pub(crate) fn flush_to(&mut self, uploads: &Uploads, focus: &StreamFocus) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let touched = self.touched_runs();
        if !touched.is_empty() {
            uploads.push(Upload::Geometry(Placement {
                groups: touched,
                ..Placement::default()
            }));
        }
        for placement in self.geometry.drain(..) {
            uploads.push(Upload::Geometry(placement));
        }
        self.rebuild_blocks(focus);
        uploads.push(Upload::Geometry(Placement {
            groups: self.touched_runs(),
            draws: Some(self.draws()),
            ..Placement::default()
        }));
        let mut replaced = std::mem::take(&mut self.replaced);
        for held in replaced.drain(..) {
            for (bucket, &(first, count)) in self.buckets.iter_mut().zip(&held.groups) {
                kill(bucket, first, count);
                bucket.touched.push((first, first + count));
            }
            self.free_room(&held);
            self.free_slots.push(held.slot);
        }
        self.replaced = replaced;
        let kills = self.touched_runs();
        if !kills.is_empty() {
            uploads.push(Upload::Geometry(Placement {
                groups: kills,
                ..Placement::default()
            }));
        }
        for block in self.retired_blocks.drain(..) {
            self.groups.free(block);
        }
    }

    fn land(
        &mut self,
        mesh: SectionMesh,
        slot: u32,
        focus: &StreamFocus,
        drawn: &mut Messages<SectionDrawn>,
    ) {
        let at = mesh.section;
        let here = distance_from(focus.eye(), at);
        let mut pending = mesh;
        loop {
            let back = match self.place(pending, slot, drawn) {
                Ok(()) => {
                    self.placed(at);
                    return;
                }
                Err(back) => back,
            };
            pending = *back;
            if let Some(victim) = self.victim(here, focus) {
                self.evict(victim, drawn);
                self.sections.defer(victim);
            } else if let Some(own) = self.sections.take_resident(at) {
                self.release(at, own, drawn);
            } else {
                self.sections.defer(at);
                self.free_slots.push(slot);
                return;
            }
        }
    }

    fn rebuild_blocks(&mut self, focus: &StreamFocus) {
        for index in 0..DrawKind::COUNT {
            let bucket = &mut self.buckets[index];
            if !bucket.rebuild {
                continue;
            }
            let Some(block) = self.groups.alloc(bucket.live().max(MIN_BLOCK)) else {
                if !bucket.starved {
                    bucket.starved = true;
                    warn!(
                        draw = index,
                        live = bucket.live(),
                        held = self.groups.held(),
                        capacity = self.groups.capacity(),
                        "the group arena has no room to rebuild this draw bucket; it draws only what \
                         its block holds and the rest of its sections stay off the screen"
                    );
                }
                continue;
            };
            bucket.starved = false;
            self.retired_blocks
                .push(std::mem::replace(&mut bucket.block, block));
            for held in &mut self.replaced {
                let (first, count) = std::mem::take(&mut held.groups[index]);
                kill(bucket, first, count);
            }
            self.pack_bucket(index, focus);
        }
    }

    fn pack_bucket(&mut self, index: usize, focus: &StreamFocus) {
        let camera = IVec3::from_array(focus.section());
        let Self {
            buckets,
            owners,
            sections,
            ..
        } = self;
        let bucket = &mut buckets[index];
        let live = bucket.live();
        let mut packed: Vec<Group> = std::mem::take(&mut bucket.groups)
            .into_iter()
            .filter(|group| group.quad_count != 0)
            .collect();
        if blended(index) {
            packed.sort_by_key(|group| {
                let at = IVec3::from_array(owners[group.section as usize]);
                let distance = (at - camera).as_i64vec3().length_squared();
                (std::cmp::Reverse(distance), at.to_array())
            });
        }
        let mut quads = 0u32;
        let mut last_slot = NO_SLOT;
        for (at, group) in packed.iter_mut().enumerate() {
            if let Some(resident) = sections.resident_mut(owners[group.section as usize]) {
                if group.section != last_slot {
                    resident.groups[index] = (at as u32, 0);
                }
                resident.groups[index].1 += 1;
            }
            last_slot = group.section;
            quads = quads.saturating_add(group.quad_count);
        }
        bucket.groups = packed;
        bucket.quads_end = quads;
        bucket.dead = 0;
        bucket.touched.clear();
        bucket.touched.push((0, live as u32));
        bucket.rebuild = false;
    }
}

impl DrawBucket {
    fn new() -> Self {
        Self {
            groups: Vec::new(),
            block: Block::EMPTY,
            quads_end: 0,
            dead: 0,
            touched: Vec::new(),
            rebuild: false,
            starved: false,
        }
    }

    fn live(&self) -> usize {
        self.groups.len() - self.dead
    }

    fn write(&self, first: u32, end: u32, runs: &mut Vec<(u64, Vec<Group>)>) {
        let Some(records) = self.groups.get(first as usize..end as usize) else {
            return;
        };
        let offset = (self.block.offset + first as usize) * size_of::<Group>();
        runs.push((offset as u64, records.to_vec()));
    }
}

fn kill(bucket: &mut DrawBucket, first: u32, count: u32) {
    if let Some(groups) = bucket
        .groups
        .get_mut(first as usize..first as usize + count as usize)
    {
        for group in groups {
            group.quad_count = 0;
        }
    }
}

const RUN_GAP: u32 = 64;
const MIN_BLOCK: usize = 256;

fn blended(index: usize) -> bool {
    DrawKind::from_index(index).is_some_and(DrawKind::translucent)
}

fn worth_evicting(resident: f32, candidate: f32) -> bool {
    resident > candidate + HYSTERESIS
}

fn heap_key(camera_section: [i32; 3], section: [i32; 3]) -> u32 {
    let middle = (Vec3::from_array(camera_section.map(|n| n as f32)) + 0.5) * SECTION_SIZE as f32;
    distance_from(middle, section).to_bits()
}

fn distance_from(camera: Vec3, section: [i32; 3]) -> f32 {
    let min = Vec3::from_array(section.map(|n| (n * SECTION_SIZE as i32) as f32));
    let max = min + Vec3::splat(SECTION_SIZE as f32);
    (camera.clamp(min, max) - camera).length()
}

type Landed = ([i32; 3], u32, (SectionMesh, Scratch));

#[cfg(test)]
#[path = "loader_tests.rs"]
mod tests;

pub struct Status {
    pub columns: usize,
    pub sections: usize,
    pub sections_total: usize,
    pub evicted: usize,
    pub quads: f32,
    pub models: f32,
    pub faces: f32,
    pub groups: f32,
    pub queued: usize,
    pub meshing: usize,
    pub uploads_waiting: usize,
}
