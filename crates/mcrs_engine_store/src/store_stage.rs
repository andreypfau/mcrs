use std::collections::VecDeque;
use std::hash::Hash;
use std::mem;

use mcrs_engine_link::{Stage, Step};
use rustc_hash::FxHashMap;
use tracing::error;

use crate::disk_store::DiskStore;
use crate::store_input::StoreInput;
use crate::store_output::StoreOutput;
use crate::versioned_chunk::VersionedChunk;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StageOutput<K, C> {
    Answer(StoreOutput<K, C>),
    Flushed { ok: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct WritePlace(u64);

struct Dirty<C> {
    chunk: VersionedChunk<C>,
    place: WritePlace,
}

struct Queued<K> {
    key: K,
    place: WritePlace,
}

struct WriteOrder<K> {
    queue: VecDeque<Queued<K>>,
    next_place: WritePlace,
}

impl<K> WriteOrder<K> {
    fn take_place(&mut self) -> WritePlace {
        let place = self.next_place;
        self.next_place = WritePlace(place.0.saturating_add(1));
        place
    }

    fn push(&mut self, key: K) -> WritePlace {
        let place = self.take_place();
        self.queue.push_back(Queued { key, place });
        place
    }
}

struct RegionColumns<K> {
    keys: Vec<K>,
    held: bool,
}

struct PendingFlush {
    before: WritePlace,
    ok: bool,
}

pub(crate) struct StoreStage<D: DiskStore> {
    disk: D,
    inputs: VecDeque<StoreInput<D::Key, D::Chunk>>,
    dirty: FxHashMap<D::Key, Dirty<D::Chunk>>,
    regions: FxHashMap<D::Region, RegionColumns<D::Key>>,
    spare_keys: Vec<Vec<D::Key>>,
    order: WriteOrder<D::Key>,
    flushes: VecDeque<PendingFlush>,
}

impl<D: DiskStore> StoreStage<D> {
    pub(crate) fn new(disk: D) -> Self {
        Self {
            disk,
            inputs: VecDeque::new(),
            dirty: FxHashMap::default(),
            regions: FxHashMap::default(),
            spare_keys: Vec::new(),
            order: WriteOrder {
                queue: VecDeque::new(),
                next_place: WritePlace(0),
            },
            flushes: VecDeque::new(),
        }
    }

    fn put(&mut self, key: D::Key, chunk: VersionedChunk<D::Chunk>) {
        let region = D::region_of(key);
        if let Some(columns) = self.regions.get_mut(&region)
            && mem::take(&mut columns.held)
        {
            requeue(&columns.keys, &mut self.dirty, &mut self.order);
        }
        if let Some(dirty) = self.dirty.get_mut(&key) {
            if dirty.chunk.version <= chunk.version {
                dirty.chunk = chunk;
            }
            return;
        }
        let place = self.order.push(key);
        self.dirty.insert(key, Dirty { chunk, place });
        let spare_keys = &mut self.spare_keys;
        self.regions
            .entry(region)
            .or_insert_with(|| RegionColumns {
                keys: spare_keys.pop().unwrap_or_default(),
                held: false,
            })
            .keys
            .push(key);
    }

    fn request_flush(&mut self) {
        for columns in self.regions.values_mut() {
            if mem::take(&mut columns.held) {
                requeue(&columns.keys, &mut self.dirty, &mut self.order);
            }
        }
        self.flushes.push_back(PendingFlush {
            before: self.order.next_place,
            ok: true,
        });
    }

    fn answer(&mut self, key: D::Key) -> StoreOutput<D::Key, D::Chunk> {
        if let Some(dirty) = self.dirty.get(&key) {
            return StoreOutput::Found {
                key,
                chunk: dirty.chunk.clone(),
            };
        }
        match self.disk.read(key) {
            Ok(Some(chunk)) => StoreOutput::Found { key, chunk },
            Ok(None) => StoreOutput::Missing { key },
            Err(err) => {
                error!(%err, "the disk store did not read a chunk");
                StoreOutput::Unreadable { key }
            }
        }
    }

    fn write_next_region(&mut self) {
        let Some(first) = self.order.queue.front() else {
            return;
        };
        let region = D::region_of(first.key);
        let Some(columns) = self.regions.get(&region) else {
            self.order.queue.pop_front();
            return;
        };
        let dirty = &self.dirty;
        let written = self.disk.write_region(
            region,
            columns
                .keys
                .iter()
                .filter_map(|key| Some((*key, &dirty.get(key)?.chunk))),
        );
        match written {
            Ok(()) => {
                if let Some(mut columns) = self.regions.remove(&region) {
                    for key in columns.keys.drain(..) {
                        self.dirty.remove(&key);
                    }
                    self.spare_keys.push(columns.keys);
                }
            }
            Err(err) => {
                error!(%err, "a region write failed, its chunks stay unwritten until a flush or a new write in the region");
                self.hold(region);
            }
        }
        self.drop_stale_from_order();
    }

    fn hold(&mut self, region: D::Region) {
        let Some(columns) = self.regions.get_mut(&region) else {
            return;
        };
        columns.held = true;
        for key in &columns.keys {
            let Some(dirty) = self.dirty.get_mut(key) else {
                continue;
            };
            for flush in &mut self.flushes {
                if dirty.place < flush.before {
                    flush.ok = false;
                }
            }
            dirty.place = self.order.take_place();
        }
    }

    fn drop_stale_from_order(&mut self) {
        while let Some(queued) = self.order.queue.front() {
            if self
                .dirty
                .get(&queued.key)
                .is_some_and(|dirty| dirty.place == queued.place)
            {
                return;
            }
            self.order.queue.pop_front();
        }
    }

    fn answer_flushes(&mut self, step: &mut Step<'_, Self>) {
        let oldest = self.order.queue.front().map(|queued| queued.place);
        while let Some(flush) = self.flushes.front() {
            if oldest.is_some_and(|oldest| oldest < flush.before) {
                return;
            }
            step.emit(StageOutput::Flushed { ok: flush.ok });
            self.flushes.pop_front();
        }
    }
}

fn requeue<K: Copy + Eq + Hash, C>(
    keys: &[K],
    dirty: &mut FxHashMap<K, Dirty<C>>,
    order: &mut WriteOrder<K>,
) {
    for key in keys {
        if let Some(dirty) = dirty.get_mut(key) {
            dirty.place = order.push(*key);
        }
    }
}

impl<D: DiskStore> Stage for StoreStage<D> {
    const NAME: &'static str = "ChunkStore";

    type Input = StoreInput<D::Key, D::Chunk>;
    type Output = StageOutput<D::Key, D::Chunk>;
    type TaskOutput = ();

    fn receive(&mut self, input: Self::Input) {
        self.inputs.push_back(input);
    }

    fn step(&mut self, step: &mut Step<'_, Self>) {
        while let Some(input) = self.inputs.pop_front() {
            match input {
                StoreInput::Put { key, chunk } => self.put(key, chunk),
                StoreInput::Get { key } => {
                    let output = self.answer(key);
                    step.emit(StageOutput::Answer(output));
                }
                StoreInput::Flush => self.request_flush(),
            }
        }
        self.write_next_region();
        self.answer_flushes(step);
    }

    fn has_work(&self) -> bool {
        !self.inputs.is_empty() || !self.order.queue.is_empty()
    }

    fn is_idle(&self) -> bool {
        self.inputs.is_empty() && self.flushes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk_version::ChunkVersion;
    use crate::versioned_chunk::keep_latest;
    use mcrs_engine_link::{InlineEnd, Link, Placement};
    use rustc_hash::FxHashMap;

    #[derive(Default)]
    struct MapDisk {
        chunks: FxHashMap<u32, VersionedChunk<&'static str>>,
        failing_region: Option<u32>,
        reads: usize,
        region_writes: Vec<Vec<u32>>,
    }

    #[derive(Debug)]
    struct Failure;

    impl std::fmt::Display for Failure {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("region write")
        }
    }

    impl DiskStore for MapDisk {
        type Key = u32;
        type Chunk = &'static str;
        type Error = Failure;
        type Region = u32;

        fn region_of(key: u32) -> u32 {
            key / 32
        }

        fn read(&mut self, key: u32) -> Result<Option<VersionedChunk<&'static str>>, Failure> {
            self.reads += 1;
            Ok(self.chunks.get(&key).cloned())
        }

        fn write_region<'a>(
            &mut self,
            region: u32,
            columns: impl Iterator<Item = (u32, &'a VersionedChunk<&'static str>)>,
        ) -> Result<(), Failure> {
            let columns: Vec<(u32, VersionedChunk<&'static str>)> =
                columns.map(|(key, chunk)| (key, chunk.clone())).collect();
            let mut keys: Vec<u32> = columns.iter().map(|(key, _)| *key).collect();
            keys.sort_unstable();
            self.region_writes.push(keys);
            if self.failing_region == Some(region) {
                return Err(Failure);
            }
            for (key, chunk) in columns {
                keep_latest(&mut self.chunks, key, chunk);
            }
            Ok(())
        }
    }

    fn version(number: u64, chunk: &'static str) -> VersionedChunk<&'static str> {
        VersionedChunk {
            version: ChunkVersion(number),
            chunk,
        }
    }

    fn put(key: u32, number: u64, chunk: &'static str) -> StoreInput<u32, &'static str> {
        StoreInput::Put {
            key,
            chunk: version(number, chunk),
        }
    }

    fn found(key: u32, number: u64, chunk: &'static str) -> StageOutput<u32, &'static str> {
        StageOutput::Answer(StoreOutput::Found {
            key,
            chunk: version(number, chunk),
        })
    }

    fn settle<D: DiskStore>(
        end: &mut InlineEnd<StoreStage<D>>,
    ) -> Vec<StageOutput<D::Key, D::Chunk>> {
        let mut outputs = Vec::new();
        loop {
            outputs.extend(end.step());
            if !end.stage().has_work() {
                return outputs;
            }
        }
    }

    fn answers(
        placement: Placement,
        disk: MapDisk,
        inputs: Vec<StoreInput<u32, &'static str>>,
    ) -> Vec<StageOutput<u32, &'static str>> {
        let mut link = Link::new(StoreStage::new(disk), placement);
        for input in inputs {
            link.send(input);
        }
        bevy_tasks::block_on(link.answered());
        link.outputs().collect()
    }

    #[test]
    fn a_get_sees_the_latest_put_before_it_and_never_an_older_one() {
        for placement in [Placement::Inline, Placement::Thread] {
            let outputs = answers(
                placement,
                MapDisk::default(),
                vec![
                    StoreInput::Get { key: 1 },
                    put(1, 2, "second"),
                    put(1, 1, "first, late"),
                    StoreInput::Get { key: 1 },
                ],
            );
            assert_eq!(
                outputs,
                [
                    StageOutput::Answer(StoreOutput::Missing { key: 1 }),
                    found(1, 2, "second"),
                ],
                "{placement:?}"
            );
        }
    }

    #[test]
    fn a_chunk_that_only_the_disk_holds_is_read_from_it() {
        let mut disk = MapDisk::default();
        disk.chunks.insert(7, version(3, "saved"));
        let outputs = answers(Placement::Inline, disk, vec![StoreInput::Get { key: 7 }]);
        assert_eq!(outputs, [found(7, 3, "saved")]);
    }

    #[test]
    fn a_get_does_not_keep_a_chunk_that_only_the_disk_holds() {
        let mut disk = MapDisk::default();
        disk.chunks.insert(7, version(3, "first"));
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(StoreInput::Get { key: 7 });
        let first: Vec<_> = end.step().collect();
        end.stage_mut().disk.chunks.insert(7, version(4, "second"));
        end.receive(StoreInput::Get { key: 7 });
        let second: Vec<_> = end.step().collect();
        assert_eq!(first, [found(7, 3, "first")]);
        assert_eq!(second, [found(7, 4, "second")]);
    }

    #[test]
    fn a_step_answers_every_waiting_get_and_then_writes_one_region() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(1, 1, "cold"));
        end.receive(put(40, 1, "other region"));
        end.receive(StoreInput::Get { key: 1 });
        let batch: Vec<_> = end.step().collect();
        assert_eq!(batch, [found(1, 1, "cold")]);
        assert_eq!(end.stage().disk.reads, 0);
        assert_eq!(end.stage().disk.region_writes, [vec![1]]);

        end.receive(StoreInput::Get { key: 70 });
        end.receive(StoreInput::Get { key: 71 });
        let late: Vec<_> = end.step().collect();
        assert_eq!(
            late,
            [
                StageOutput::Answer(StoreOutput::Missing { key: 70 }),
                StageOutput::Answer(StoreOutput::Missing { key: 71 }),
            ]
        );
        assert_eq!(end.stage().disk.region_writes, [vec![1], vec![40]]);
    }

    #[test]
    fn an_inline_link_writes_every_dirty_region_with_no_flush() {
        let mut link = Link::new(StoreStage::new(MapDisk::default()), Placement::Inline);
        link.send(put(1, 1, "a"));
        link.send(put(40, 1, "b"));
        bevy_tasks::block_on(link.answered());
        let disk = &link.inline_stage().expect("the stage runs inline").disk;
        assert_eq!(disk.chunks.get(&1), Some(&version(1, "a")));
        assert_eq!(disk.chunks.get(&40), Some(&version(1, "b")));
    }

    #[test]
    fn the_oldest_region_is_written_first_with_the_latest_chunk_of_each_key() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(40, 1, "first"));
        end.receive(put(1, 1, "a"));
        end.receive(put(40, 2, "second"));
        end.receive(put(2, 1, "b"));
        assert!(settle(&mut end).is_empty());
        let disk = &end.stage().disk;
        assert_eq!(disk.region_writes, [vec![40], vec![1, 2]]);
        assert_eq!(disk.chunks.get(&40), Some(&version(2, "second")));
    }

    #[test]
    fn a_flush_is_answered_once_the_chunks_before_it_are_written() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(4, 1, "cold"));
        end.receive(StoreInput::Flush);
        end.receive(put(40, 1, "after the flush"));
        let flushed: Vec<_> = end.step().collect();
        assert_eq!(flushed, [StageOutput::Flushed { ok: true }]);
        assert_eq!(end.stage().disk.chunks.get(&4), Some(&version(1, "cold")));
        assert!(!end.stage().disk.chunks.contains_key(&40));
    }

    #[test]
    fn a_failed_region_is_retried_only_on_a_flush_or_a_put_in_it() {
        let disk = MapDisk {
            failing_region: Some(0),
            ..MapDisk::default()
        };
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(put(1, 1, "damaged region"));
        end.receive(put(40, 1, "healthy region"));
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.region_writes, [vec![1], vec![40]]);

        end.receive(StoreInput::Get { key: 1 });
        end.receive(put(41, 1, "another healthy column"));
        assert_eq!(settle(&mut end), [found(1, 1, "damaged region")]);
        assert_eq!(
            end.stage().disk.region_writes,
            [vec![1], vec![40], vec![41]]
        );

        end.receive(put(2, 1, "same damaged region"));
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.region_writes.len(), 4);
        assert_eq!(end.stage().disk.region_writes[3], [1, 2]);

        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: false }]);
        assert_eq!(end.stage().disk.region_writes.len(), 5);

        end.stage_mut().disk.failing_region = None;
        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: true }]);
        assert_eq!(
            end.stage().disk.chunks.get(&1),
            Some(&version(1, "damaged region"))
        );
    }

    #[test]
    fn a_memory_disk_keeps_its_chunks_through_a_flush() {
        let mut end = InlineEnd::new(StoreStage::new(crate::MemoryDisk::<
            u32,
            &'static str,
            Failure,
        >::new()));
        end.receive(put(4, 1, "edit"));
        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: true }]);
        end.receive(StoreInput::Get { key: 4 });
        assert_eq!(settle(&mut end), [found(4, 1, "edit")]);
    }
}
