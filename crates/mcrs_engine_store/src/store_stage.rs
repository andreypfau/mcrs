use std::collections::VecDeque;
use std::mem;

use mcrs_engine_link::{Stage, Step, TaskId, TaskOutcome};
use rustc_hash::FxHashMap;
use tracing::error;

use crate::disk_read::DiskRead;
use crate::disk_store::DiskStore;
use crate::encode_end::EncodeEnd;
use crate::encoding::Encoding;
use crate::force_outcome::ForceOutcome;
use crate::record_decision::RecordDecision;
use crate::store_input::StoreInput;
use crate::store_output::StoreOutput;
use crate::versioned_chunk::VersionedChunk;

const ENCODES_AHEAD: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StageOutput<K, C> {
    Answer(StoreOutput<K, C>),
    Flushed { ok: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct WritePlace(u64);

struct Dirty<C, E> {
    chunk: VersionedChunk<C>,
    place: WritePlace,
    encode: EncodeState<E>,
}

enum EncodeState<E> {
    Due,
    Running(TaskId),
    Ready(E),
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

struct PendingFlush {
    before: WritePlace,
    ok: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepWork {
    Force,
    RecordWrite,
}

type EncodeResult<D> = Result<<D as DiskStore>::Encoded, <D as DiskStore>::Error>;

pub(crate) struct StoreStage<D: DiskStore> {
    disk: D,
    inputs: VecDeque<StoreInput<D::Key, D::Chunk>>,
    dirty: FxHashMap<D::Key, Dirty<D::Chunk, D::Encoded>>,
    held: FxHashMap<D::Region, Vec<D::Key>>,
    spare_keys: Vec<Vec<D::Key>>,
    order: WriteOrder<D::Key>,
    flushes: VecDeque<PendingFlush>,
    encoding: FxHashMap<TaskId, D::Key>,
    work_left: bool,
}

impl<D: DiskStore> StoreStage<D> {
    pub(crate) fn new(disk: D) -> Self {
        Self {
            disk,
            inputs: VecDeque::new(),
            dirty: FxHashMap::default(),
            held: FxHashMap::default(),
            spare_keys: Vec::new(),
            order: WriteOrder {
                queue: VecDeque::new(),
                next_place: WritePlace(0),
            },
            flushes: VecDeque::new(),
            encoding: FxHashMap::default(),
            work_left: false,
        }
    }

    fn put(&mut self, key: D::Key, chunk: VersionedChunk<D::Chunk>) {
        if let Some(keys) = self.held.remove(&D::region_of(key)) {
            self.requeue(keys);
        }
        if let Some(dirty) = self.dirty.get_mut(&key) {
            if dirty.chunk.version <= chunk.version {
                dirty.chunk = chunk;
                dirty.encode = EncodeState::Due;
            }
            return;
        }
        let place = self.order.push(key);
        self.dirty.insert(
            key,
            Dirty {
                chunk,
                place,
                encode: EncodeState::Due,
            },
        );
    }

    fn requeue(&mut self, mut keys: Vec<D::Key>) {
        for key in keys.drain(..) {
            if let Some(dirty) = self.dirty.get_mut(&key) {
                dirty.place = self.order.push(key);
                dirty.encode = EncodeState::Due;
            }
        }
        self.spare_keys.push(keys);
    }

    fn request_flush(&mut self) {
        let held = mem::take(&mut self.held);
        for (_, keys) in held {
            self.requeue(keys);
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
            Ok(DiskRead::Found(chunk)) => StoreOutput::Found { key, chunk },
            Ok(DiskRead::Recovered(chunk)) => {
                let place = self.order.push(key);
                self.dirty.insert(
                    key,
                    Dirty {
                        chunk: chunk.clone(),
                        place,
                        encode: EncodeState::Due,
                    },
                );
                StoreOutput::Found { key, chunk }
            }
            Ok(DiskRead::Missing) => StoreOutput::Missing { key },
            Err(err) => {
                error!(%err, "the disk store did not read a chunk");
                StoreOutput::Unreadable { key }
            }
        }
    }

    fn current(&self, queued: &Queued<D::Key>) -> Option<&Dirty<D::Chunk, D::Encoded>> {
        self.dirty
            .get(&queued.key)
            .filter(|dirty| dirty.place == queued.place)
    }

    fn start_encodes(&mut self, step: &mut Step<'_, Self>) {
        let mut ahead = 0;
        let mut index = 0;
        while ahead < ENCODES_AHEAD && self.encoding.len() < ENCODES_AHEAD {
            let Some(queued) = self.order.queue.get(index) else {
                return;
            };
            index += 1;
            let key = queued.key;
            let Some(dirty) = self.current(queued) else {
                continue;
            };
            if !matches!(dirty.encode, EncodeState::Due) {
                ahead += 1;
                continue;
            }
            if self.disk.record_decision(key, &dirty.chunk) == RecordDecision::Skip {
                self.dirty.remove(&key);
                continue;
            }
            ahead += 1;
            self.start_encode(key, step);
        }
    }

    fn start_encode(&mut self, key: D::Key, step: &mut Step<'_, Self>) {
        let Some(dirty) = self.dirty.get_mut(&key) else {
            return;
        };
        let mut started = None;
        let encoding = self.disk.encode(key, &dirty.chunk.chunk, || {
            let end = step.begin_task();
            started = Some(end.id());
            EncodeEnd::new(end)
        });
        match (encoding, started) {
            (Encoding::Done(result), _) => self.encoded(key, result),
            (Encoding::Started, Some(id)) => {
                dirty.encode = EncodeState::Running(id);
                self.encoding.insert(id, key);
            }
            (Encoding::Started, None) => {
                error!(
                    "the disk store started no encode, its chunk stays unwritten until a flush or a new write in its region"
                );
                self.hold(key);
            }
        }
    }

    fn encoded(&mut self, key: D::Key, result: EncodeResult<D>) {
        let Some(dirty) = self.dirty.get_mut(&key) else {
            return;
        };
        match result {
            Ok(encoded) => dirty.encode = EncodeState::Ready(encoded),
            Err(err) => {
                error!(%err, "an encode failed, its chunk stays unwritten until a flush or a new write in its region");
                dirty.encode = EncodeState::Due;
                self.hold(key);
            }
        }
    }

    fn write_next_record(&mut self) {
        self.drop_stale_from_order();
        let Some(key) = self.first_ready() else {
            return;
        };
        let Some(Dirty {
            chunk,
            encode: EncodeState::Ready(encoded),
            ..
        }) = self.dirty.get(&key)
        else {
            return;
        };
        match self.disk.write_record(key, chunk.version, encoded) {
            Ok(()) => {
                self.dirty.remove(&key);
            }
            Err(err) => {
                error!(%err, "a record write failed, its chunk stays unwritten until a flush or a new write in its region");
                self.hold(key);
            }
        }
        self.drop_stale_from_order();
    }

    fn hold(&mut self, key: D::Key) {
        let Some(dirty) = self.dirty.get_mut(&key) else {
            return;
        };
        for flush in &mut self.flushes {
            if dirty.place < flush.before {
                flush.ok = false;
            }
        }
        dirty.place = self.order.take_place();
        let spare_keys = &mut self.spare_keys;
        self.held
            .entry(D::region_of(key))
            .or_insert_with(|| spare_keys.pop().unwrap_or_default())
            .push(key);
    }

    fn drop_stale_from_order(&mut self) {
        while let Some(queued) = self.order.queue.front() {
            if self.current(queued).is_some() {
                return;
            }
            self.order.queue.pop_front();
        }
    }

    fn finish_flushes(&mut self, step: &mut Step<'_, Self>) -> StepWork {
        self.drop_stale_from_order();
        let oldest = self.order.queue.front().map(|queued| queued.place);
        while let Some(flush) = self.flushes.front_mut() {
            if oldest.is_some_and(|oldest| oldest < flush.before) {
                return StepWork::RecordWrite;
            }
            match self.disk.force_next() {
                ForceOutcome::Forced => return StepWork::Force,
                ForceOutcome::Failed(err) => {
                    error!(%err, "a force at the end of a flush failed");
                    flush.ok = false;
                    return StepWork::Force;
                }
                ForceOutcome::NothingLeft => {
                    step.emit(StageOutput::Flushed { ok: flush.ok });
                    self.flushes.pop_front();
                }
            }
        }
        StepWork::RecordWrite
    }

    fn window(&self) -> impl Iterator<Item = (D::Key, &Dirty<D::Chunk, D::Encoded>)> {
        self.order
            .queue
            .iter()
            .filter_map(|queued| Some((queued.key, self.current(queued)?)))
            .take(ENCODES_AHEAD)
    }

    fn first_ready(&self) -> Option<D::Key> {
        self.window()
            .find(|(_, dirty)| matches!(dirty.encode, EncodeState::Ready(_)))
            .map(|(key, _)| key)
    }

    fn has_step_work(&self) -> bool {
        for (_, dirty) in self.window() {
            match dirty.encode {
                EncodeState::Ready(_) => return true,
                EncodeState::Due => return self.encoding.len() < ENCODES_AHEAD,
                EncodeState::Running(_) => {}
            }
        }
        let oldest = self.order.queue.front().map(|queued| queued.place);
        self.flushes
            .front()
            .is_some_and(|flush| oldest.is_none_or(|oldest| oldest >= flush.before))
    }
}

impl<D: DiskStore> Stage for StoreStage<D> {
    const NAME: &'static str = "ChunkStore";

    type Input = StoreInput<D::Key, D::Chunk>;
    type Output = StageOutput<D::Key, D::Chunk>;
    type TaskOutput = EncodeResult<D>;

    fn receive(&mut self, input: Self::Input) {
        self.inputs.push_back(input);
    }

    fn finish(&mut self, outcome: TaskOutcome<Self::TaskOutput>) {
        let id = outcome.id();
        let Some(key) = self.encoding.remove(&id) else {
            return;
        };
        self.work_left = true;
        if !self.dirty.get(&key).is_some_and(
            |dirty| matches!(dirty.encode, EncodeState::Running(running) if running == id),
        ) {
            return;
        }
        match outcome {
            TaskOutcome::Finished { output, .. } => self.encoded(key, output),
            TaskOutcome::Dropped { .. } => {
                error!(
                    "an encode ended without its record, its chunk stays unwritten until a flush or a new write in its region"
                );
                if let Some(dirty) = self.dirty.get_mut(&key) {
                    dirty.encode = EncodeState::Due;
                }
                self.hold(key);
            }
        }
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
        self.start_encodes(step);
        if self.finish_flushes(step) == StepWork::RecordWrite {
            self.write_next_record();
        }
        self.work_left = self.has_step_work();
    }

    fn has_work(&self) -> bool {
        !self.inputs.is_empty() || self.work_left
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
        failing_force: bool,
        skipped: Option<u32>,
        recovered: Option<u32>,
        encodes: EncodeMode,
        started: Vec<Started>,
        encoded: Vec<u32>,
        reads: usize,
        record_writes: Vec<u32>,
        unforced: Vec<u32>,
        forced: Vec<u32>,
    }

    #[derive(Default)]
    enum EncodeMode {
        #[default]
        Inline,
        Deferred,
    }

    struct Started {
        chunk: &'static str,
        end: EncodeEnd<&'static str, Failure>,
    }

    #[derive(Debug)]
    struct Failure;

    impl std::fmt::Display for Failure {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("disk failure")
        }
    }

    impl DiskStore for MapDisk {
        type Key = u32;
        type Chunk = &'static str;
        type Encoded = &'static str;
        type Error = Failure;
        type Region = u32;

        fn region_of(key: u32) -> u32 {
            key / 32
        }

        fn read(&mut self, key: u32) -> Result<DiskRead<&'static str>, Failure> {
            self.reads += 1;
            let Some(chunk) = self.chunks.get(&key).cloned() else {
                return Ok(DiskRead::Missing);
            };
            if self.recovered == Some(key) {
                return Ok(DiskRead::Recovered(chunk));
            }
            Ok(DiskRead::Found(chunk))
        }

        fn record_decision(&self, key: u32, _: &VersionedChunk<&'static str>) -> RecordDecision {
            if self.skipped == Some(key) {
                RecordDecision::Skip
            } else {
                RecordDecision::Write
            }
        }

        fn encode(
            &mut self,
            key: u32,
            chunk: &&'static str,
            begin: impl FnOnce() -> EncodeEnd<&'static str, Failure>,
        ) -> Encoding<&'static str, Failure> {
            self.encoded.push(key);
            match self.encodes {
                EncodeMode::Inline => Encoding::Done(Ok(chunk)),
                EncodeMode::Deferred => {
                    self.started.push(Started {
                        chunk,
                        end: begin(),
                    });
                    Encoding::Started
                }
            }
        }

        fn write_record(
            &mut self,
            key: u32,
            version: ChunkVersion,
            encoded: &&'static str,
        ) -> Result<(), Failure> {
            self.record_writes.push(key);
            if self.failing_region == Some(Self::region_of(key)) {
                return Err(Failure);
            }
            keep_latest(
                &mut self.chunks,
                key,
                VersionedChunk {
                    version,
                    chunk: encoded,
                },
            );
            if !self.unforced.contains(&Self::region_of(key)) {
                self.unforced.push(Self::region_of(key));
            }
            Ok(())
        }

        fn force_next(&mut self) -> ForceOutcome<Failure> {
            let Some(region) = self.unforced.pop() else {
                return ForceOutcome::NothingLeft;
            };
            if mem::take(&mut self.failing_force) {
                return ForceOutcome::Failed(Failure);
            }
            self.forced.push(region);
            ForceOutcome::Forced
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
    fn a_recovered_chunk_is_answered_and_written_again_with_no_put() {
        let mut disk = MapDisk::default();
        disk.chunks.insert(7, version(3, "recovered"));
        disk.recovered = Some(7);
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(StoreInput::Get { key: 7 });
        assert_eq!(settle(&mut end), [found(7, 3, "recovered")]);
        assert_eq!(end.stage().disk.record_writes, [7]);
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
    fn a_step_answers_every_waiting_get_and_then_writes_one_record() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        for key in 0..10 {
            end.receive(put(key, 1, "cold"));
        }
        end.receive(put(40, 1, "other region"));
        end.receive(StoreInput::Get { key: 1 });
        let batch: Vec<_> = end.step().collect();
        assert_eq!(batch, [found(1, 1, "cold")]);
        assert_eq!(end.stage().disk.reads, 0);
        assert_eq!(end.stage().disk.record_writes, [0]);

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
        assert_eq!(end.stage().disk.record_writes, [0, 1]);
    }

    #[test]
    fn an_inline_link_writes_every_dirty_column_with_no_flush() {
        let mut link = Link::new(StoreStage::new(MapDisk::default()), Placement::Inline);
        link.send(put(1, 1, "a"));
        link.send(put(40, 1, "b"));
        bevy_tasks::block_on(link.answered());
        let disk = &link.inline_stage().expect("the stage runs inline").disk;
        assert_eq!(disk.chunks.get(&1), Some(&version(1, "a")));
        assert_eq!(disk.chunks.get(&40), Some(&version(1, "b")));
    }

    #[test]
    fn the_oldest_dirty_column_is_written_first_with_its_latest_chunk() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(40, 1, "first"));
        end.receive(put(1, 1, "a"));
        end.receive(put(40, 2, "second"));
        end.receive(put(2, 1, "b"));
        assert!(settle(&mut end).is_empty());
        let disk = &end.stage().disk;
        assert_eq!(disk.record_writes, [40, 1, 2]);
        assert_eq!(disk.chunks.get(&40), Some(&version(2, "second")));
    }

    #[test]
    fn a_flush_forces_one_file_per_step_after_its_record_writes_and_then_answers() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(4, 1, "cold"));
        end.receive(put(40, 1, "cold"));
        end.receive(StoreInput::Flush);
        end.receive(put(70, 1, "after the flush"));

        let mut steps = Vec::new();
        for _ in 0..5 {
            let outputs: Vec<_> = end.step().collect();
            let disk = &end.stage().disk;
            steps.push((outputs, disk.record_writes.clone(), disk.forced.clone()));
        }
        let flushed = || vec![StageOutput::Flushed { ok: true }];
        assert_eq!(
            steps,
            [
                (vec![], vec![4], vec![]),
                (vec![], vec![4, 40], vec![]),
                (vec![], vec![4, 40], vec![1]),
                (vec![], vec![4, 40], vec![1, 0]),
                (flushed(), vec![4, 40, 70], vec![1, 0]),
            ]
        );

        end.stage_mut().disk.failing_force = true;
        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: false }]);
    }

    #[test]
    fn a_failed_column_is_retried_only_on_a_flush_or_a_put_in_its_region() {
        let disk = MapDisk {
            failing_region: Some(0),
            ..MapDisk::default()
        };
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(put(1, 1, "damaged region"));
        end.receive(put(40, 1, "healthy region"));
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.record_writes, [1, 40]);

        end.receive(StoreInput::Get { key: 1 });
        end.receive(put(41, 1, "another healthy column"));
        assert_eq!(settle(&mut end), [found(1, 1, "damaged region")]);
        assert_eq!(end.stage().disk.record_writes, [1, 40, 41]);

        end.receive(put(2, 1, "same damaged region"));
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.record_writes, [1, 40, 41, 1, 2]);

        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: false }]);
        assert_eq!(end.stage().disk.record_writes, [1, 40, 41, 1, 2, 1, 2]);
        assert_eq!(end.stage().disk.encoded, [1, 40, 41, 1, 2, 1, 2]);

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

    #[test]
    fn an_encode_of_a_replaced_chunk_is_never_written_even_when_it_ends_last() {
        let disk = MapDisk {
            encodes: EncodeMode::Deferred,
            ..MapDisk::default()
        };
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(put(1, 1, "first"));
        assert!(settle(&mut end).is_empty());
        end.receive(put(1, 1, "same revision"));
        end.receive(StoreInput::Flush);
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.encoded, [1, 1]);

        let started = mem::take(&mut end.stage_mut().disk.started);
        for started in started.into_iter().rev() {
            started.end.finish(Ok(started.chunk));
        }
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: true }]);
        let disk = &end.stage().disk;
        assert_eq!(disk.record_writes, [1]);
        assert_eq!(disk.chunks.get(&1), Some(&version(1, "same revision")));
    }

    #[test]
    fn a_skipped_column_is_never_encoded_or_written_and_completes_a_flush() {
        let disk = MapDisk {
            skipped: Some(1),
            ..MapDisk::default()
        };
        let mut end = InlineEnd::new(StoreStage::new(disk));
        end.receive(put(1, 1, "skipped"));
        end.receive(put(2, 1, "written"));
        end.receive(StoreInput::Flush);
        assert_eq!(settle(&mut end), [StageOutput::Flushed { ok: true }]);
        end.receive(StoreInput::Get { key: 1 });
        assert_eq!(
            settle(&mut end),
            [StageOutput::Answer(StoreOutput::Missing { key: 1 })]
        );
        let disk = &end.stage().disk;
        assert_eq!(disk.encoded, [2]);
        assert_eq!(disk.record_writes, [2]);
    }
}
