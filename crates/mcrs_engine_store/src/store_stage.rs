use std::collections::VecDeque;
use std::mem;

use mcrs_engine_link::{Stage, Step, TaskId, TaskOutcome};
use rustc_hash::{FxHashMap, FxHashSet};
use tracing::error;

use crate::BatchRecord;
use crate::chunk_version::ChunkVersion;
use crate::store_input::StoreInput;
use crate::store_output::StoreOutput;
use crate::versioned_chunk::VersionedChunk;
use crate::write::{Attempt, Dirty, EncodeState};
use crate::write::{WriteOrder, WritePlace};
use crate::{DiskRead, DiskStore, EncodeEnd, Encoding, ForceOutcome, RecordDecision, RecordSize};

const ENCODES_AHEAD: usize = 32;
const BATCH_RECORDS: usize = 32;
const SCAN_ENTRIES: usize = 256;
const BATCH_BYTES: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StageOutput<K, C> {
    Answer(StoreOutput<K, C>),
    Flushed { ok: bool },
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

struct Provisional<C> {
    chunk: C,
    holders: u32,
}

type EncodeResult<D> = Result<<D as DiskStore>::Encoded, <D as DiskStore>::Error>;

pub(crate) struct StoreStage<D: DiskStore> {
    disk: D,
    inputs: VecDeque<StoreInput<D::Key, D::Chunk>>,
    dirty: FxHashMap<D::Key, Dirty<D::Chunk, D::Encoded>>,
    provisional: FxHashMap<D::Key, Provisional<D::Chunk>>,
    written: FxHashSet<D::Key>,
    unreadable: FxHashSet<D::Key>,
    held: FxHashMap<D::Region, Vec<D::Key>>,
    spare_keys: Vec<Vec<D::Key>>,
    order: WriteOrder<D::Key>,
    batch: Vec<D::Key>,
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
            provisional: FxHashMap::default(),
            written: FxHashSet::default(),
            unreadable: FxHashSet::default(),
            held: FxHashMap::default(),
            spare_keys: Vec::new(),
            order: WriteOrder::new(),
            batch: Vec::with_capacity(BATCH_RECORDS),
            flushes: VecDeque::new(),
            encoding: FxHashMap::default(),
            work_left: false,
        }
    }

    fn put(&mut self, key: D::Key, chunk: VersionedChunk<D::Chunk>) {
        self.written.insert(key);
        self.provisional.remove(&key);
        if let Some(keys) = self.held.remove(&D::region_of(key)) {
            self.requeue(keys);
        }
        if let Some(dirty) = self.dirty.get_mut(&key) {
            if dirty.chunk.version <= chunk.version {
                dirty.chunk = chunk;
                dirty.encode = EncodeState::Due;
            } else {
                error!(
                    kept = dirty.chunk.version.0,
                    dropped = chunk.version.0,
                    "the store dropped a write with a lower version than the unwritten one"
                );
            }
            return;
        }
        let place = self.order.push(key);
        self.dirty.insert(key, Dirty::new(chunk, place));
    }

    fn put_provisional(&mut self, key: D::Key, chunk: D::Chunk) {
        if self.written.contains(&key) && !self.unreadable.contains(&key) {
            return;
        }
        self.provisional
            .entry(key)
            .and_modify(|held| held.holders = held.holders.saturating_add(1))
            .or_insert(Provisional { chunk, holders: 1 });
    }

    fn settle(&mut self, key: D::Key, chunk: D::Chunk) {
        if !self.provisional.contains_key(&key) || self.written.contains(&key) {
            return;
        }
        self.put(
            key,
            VersionedChunk {
                version: ChunkVersion::default(),
                chunk,
            },
        );
    }

    fn release(&mut self, key: D::Key) {
        let Some(held) = self.provisional.get_mut(&key) else {
            return;
        };
        held.holders = held.holders.saturating_sub(1);
        if held.holders == 0 {
            self.provisional.remove(&key);
        }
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
        if let Some(held) = self.provisional.get_mut(&key) {
            held.holders = held.holders.saturating_add(1);
            return StoreOutput::Provisional {
                key,
                chunk: held.chunk.clone(),
            };
        }
        let read = self.disk.read(key);
        if read.is_ok() {
            self.unreadable.remove(&key);
        }
        match read {
            Ok(DiskRead::Found(chunk)) => StoreOutput::Found { key, chunk },
            Ok(DiskRead::Recovered(chunk)) => {
                let place = self.order.push(key);
                self.dirty.insert(key, Dirty::new(chunk.clone(), place));
                StoreOutput::Found { key, chunk }
            }
            Ok(DiskRead::Missing) => StoreOutput::Missing { key },
            Err(err) => {
                error!(%err, "the disk store did not read a chunk");
                self.unreadable.insert(key);
                StoreOutput::Unreadable { key }
            }
        }
    }

    fn start_encodes(&mut self, step: &mut Step<'_, Self>) {
        let mut scanned = 0;
        let mut index = 0;
        while scanned < SCAN_ENTRIES && self.encoding.len() < ENCODES_AHEAD {
            let Some(queued) = self.order.queue.get(index) else {
                return;
            };
            index += 1;
            let key = queued.key;
            let Some(dirty) = WriteOrder::current(&self.dirty, queued) else {
                continue;
            };
            if !matches!(dirty.encode, EncodeState::Due) {
                scanned += 1;
                continue;
            }
            if self.disk.record_decision(key, &dirty.chunk) == RecordDecision::Skip {
                self.dirty.remove(&key);
                continue;
            }
            scanned += 1;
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

    fn select_batch(&mut self) {
        let Self {
            disk,
            dirty,
            order,
            batch,
            ..
        } = self;
        batch.clear();
        let mut region = None;
        let mut bytes = 0;
        for (key, held) in order.window(dirty, SCAN_ENTRIES) {
            let EncodeState::Ready(encoded) = &held.encode else {
                continue;
            };
            let size = match (held.attempt, disk.record_size(encoded)) {
                (Attempt::First, RecordSize::Bytes(size)) => Some(size),
                (Attempt::Retry, _) | (_, RecordSize::Alone) => None,
            };
            let Some(first) = region else {
                region = Some(D::region_of(key));
                batch.push(key);
                match size {
                    Some(size) => bytes = size,
                    None => return,
                }
                continue;
            };
            if D::region_of(key) != first {
                continue;
            }
            let Some(next) = size
                .and_then(|size| bytes.checked_add(size))
                .filter(|&next| next <= BATCH_BYTES && batch.len() < BATCH_RECORDS)
            else {
                return;
            };
            bytes = next;
            batch.push(key);
        }
    }

    fn write_next_batch(&mut self) {
        self.order.drop_stale(&self.dirty);
        self.select_batch();
        if self.batch.is_empty() {
            return;
        }
        let Self {
            disk, dirty, batch, ..
        } = self;
        let records = batch.iter().filter_map(|&key| {
            let held = dirty.get(&key)?;
            let EncodeState::Ready(encoded) = &held.encode else {
                return None;
            };
            Some(BatchRecord {
                key,
                version: held.chunk.version,
                encoded,
            })
        });
        let written = disk.write_batch(records);
        let mut batch = mem::take(&mut self.batch);
        match written {
            Ok(()) => {
                for key in &batch {
                    self.dirty.remove(key);
                }
            }
            Err(err) => {
                error!(%err, records = batch.len(), "a batch of record writes failed, its chunks stay unwritten until a flush or a new write in their region");
                for &key in &batch {
                    self.hold(key);
                }
            }
        }
        batch.clear();
        self.batch = batch;
        self.order.drop_stale(&self.dirty);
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
        dirty.attempt = Attempt::Retry;
        let spare_keys = &mut self.spare_keys;
        self.held
            .entry(D::region_of(key))
            .or_insert_with(|| spare_keys.pop().unwrap_or_default())
            .push(key);
    }

    fn finish_flushes(&mut self, step: &mut Step<'_, Self>) -> StepWork {
        self.order.drop_stale(&self.dirty);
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

    fn has_step_work(&self) -> bool {
        for (_, dirty) in self.order.window(&self.dirty, SCAN_ENTRIES) {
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
                StoreInput::PutProvisional { key, chunk } => self.put_provisional(key, chunk),
                StoreInput::Settle { key, chunk } => self.settle(key, chunk),
                StoreInput::Release { key } => self.release(key),
                StoreInput::Get { key } => {
                    let output = self.answer(key);
                    step.emit(StageOutput::Answer(output));
                }
                StoreInput::Flush => self.request_flush(),
            }
        }
        self.start_encodes(step);
        if self.finish_flushes(step) == StepWork::RecordWrite {
            self.write_next_batch();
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
    use crate::versioned_chunk::keep_latest;
    use mcrs_engine_link::{InlineEnd, Link, Placement};
    use rustc_hash::FxHashMap;

    #[derive(Default)]
    struct MapDisk {
        chunks: FxHashMap<u32, VersionedChunk<&'static str>>,
        failing_region: Option<u32>,
        failing_force: bool,
        skipped: Option<u32>,
        unreadable: Vec<u32>,
        recovered: Option<u32>,
        encodes: EncodeMode,
        started: Vec<Started>,
        encoded: Vec<u32>,
        reads: usize,
        record_writes: Vec<u32>,
        batches: Vec<Vec<u32>>,
        sizes: Vec<(&'static str, RecordSize)>,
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
            if key >= INTERLEAVED {
                INTERLEAVED + key % 2
            } else {
                key / 32
            }
        }

        fn read(&mut self, key: u32) -> Result<DiskRead<&'static str>, Failure> {
            self.reads += 1;
            if self.unreadable.contains(&key) {
                return Err(Failure);
            }
            let Some(chunk) = self.chunks.get(&key).cloned() else {
                return Ok(DiskRead::Missing);
            };
            if self.recovered == Some(key) {
                return Ok(DiskRead::Recovered(chunk));
            }
            Ok(DiskRead::Found(chunk))
        }

        fn record_decision(&self, key: u32, _: &VersionedChunk<&'static str>) -> RecordDecision {
            if self.skipped == Some(key) || self.unreadable.contains(&key) {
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

        fn record_size(&self, encoded: &&'static str) -> RecordSize {
            self.sizes
                .iter()
                .find(|(chunk, _)| chunk == encoded)
                .map_or(RecordSize::Bytes(1), |(_, size)| *size)
        }

        fn write_batch<'a>(
            &mut self,
            records: impl IntoIterator<Item = BatchRecord<'a, u32, &'static str>, IntoIter: Clone>,
        ) -> Result<(), Failure> {
            let records = records.into_iter();
            let keys: Vec<u32> = records.clone().map(|record| record.key).collect();
            self.record_writes.extend(&keys);
            self.batches.push(keys);
            for record in records {
                if self.failing_region == Some(Self::region_of(record.key)) {
                    return Err(Failure);
                }
                keep_latest(
                    &mut self.chunks,
                    record.key,
                    VersionedChunk {
                        version: record.version,
                        chunk: record.encoded,
                    },
                );
                if !self.unforced.contains(&Self::region_of(record.key)) {
                    self.unforced.push(Self::region_of(record.key));
                }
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

    const INTERLEAVED: u32 = 1000;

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
    fn a_step_answers_every_waiting_get_and_then_writes_one_batch() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        for key in 0..10 {
            end.receive(put(key, 1, "cold"));
        }
        end.receive(put(40, 1, "other region"));
        end.receive(StoreInput::Get { key: 1 });
        let batch: Vec<_> = end.step().collect();
        assert_eq!(batch, [found(1, 1, "cold")]);
        assert_eq!(end.stage().disk.reads, 0);
        assert_eq!(end.stage().disk.batches, [Vec::from_iter(0..10)]);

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
        assert_eq!(end.stage().disk.batches, [Vec::from_iter(0..10), vec![40]]);
    }

    #[test]
    fn a_batch_takes_the_ready_columns_of_the_first_region_until_a_limit() {
        let half = RecordSize::Bytes(BATCH_BYTES / 2);
        let sizes = vec![
            ("half", half),
            ("more than half", RecordSize::Bytes(BATCH_BYTES / 2 + 1)),
            ("past the limit", RecordSize::Bytes(BATCH_BYTES * 2)),
            ("alone", RecordSize::Alone),
        ];
        let cases: [(&[(u32, &'static str)], &[&[u32]]); 5] = [
            (&[(1, "half"), (2, "half"), (3, "half")], &[&[1, 2], &[3]]),
            (&[(1, "past the limit"), (2, "small")], &[&[1], &[2]]),
            (
                &[(1, "half"), (2, "more than half"), (3, "small")],
                &[&[1], &[2, 3]],
            ),
            (
                &[(1, "small"), (2, "alone"), (3, "small")],
                &[&[1], &[2], &[3]],
            ),
            (
                &[(1, "small"), (40, "small"), (2, "small")],
                &[&[1, 2], &[40]],
            ),
        ];
        for (puts, expected) in cases {
            let disk = MapDisk {
                sizes: sizes.clone(),
                ..MapDisk::default()
            };
            let mut end = InlineEnd::new(StoreStage::new(disk));
            for &(key, chunk) in puts {
                end.receive(put(key, 1, chunk));
            }
            assert!(settle(&mut end).is_empty());
            assert_eq!(end.stage().disk.batches, expected, "{puts:?}");
        }
    }

    #[test]
    fn a_batch_takes_32_ready_columns_of_its_region_past_the_columns_of_another_region() {
        let mut end = InlineEnd::new(StoreStage::new(MapDisk::default()));
        let keys = INTERLEAVED..INTERLEAVED + 80;
        for key in keys.clone() {
            end.receive(put(key, 1, "interleaved"));
        }
        assert!(settle(&mut end).is_empty());
        let (even, odd): (Vec<u32>, Vec<u32>) = keys.partition(|key| key % 2 == 0);
        assert_eq!(
            end.stage().disk.batches,
            [&even[..32], &odd[..32], &even[32..], &odd[32..]]
        );
    }

    #[test]
    fn a_batch_passes_over_a_column_whose_encode_runs() {
        let disk = MapDisk {
            encodes: EncodeMode::Deferred,
            ..MapDisk::default()
        };
        let mut end = InlineEnd::new(StoreStage::new(disk));
        for key in [1, 2, 40, 3] {
            end.receive(put(key, 1, "cold"));
        }
        assert!(settle(&mut end).is_empty());
        let mut started = mem::take(&mut end.stage_mut().disk.started);
        let first = started.remove(0);
        for started in started {
            started.end.finish(Ok(started.chunk));
        }
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.batches, [vec![2, 3], vec![40]]);

        first.end.finish(Ok(first.chunk));
        assert!(settle(&mut end).is_empty());
        assert_eq!(end.stage().disk.batches, [vec![2, 3], vec![40], vec![1]]);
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
        assert_eq!(
            end.stage().disk.batches,
            [vec![1], vec![40], vec![41], vec![1], vec![2]]
        );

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

    fn provisional(key: u32, chunk: &'static str) -> StoreInput<u32, &'static str> {
        StoreInput::PutProvisional { key, chunk }
    }

    type ProvisionalCase = (
        &'static str,
        Vec<u32>,
        Vec<StoreInput<u32, &'static str>>,
        Vec<StageOutput<u32, &'static str>>,
    );

    fn provisional_cases() -> Vec<ProvisionalCase> {
        use StageOutput::Answer;
        use StoreInput::{Flush, Get, Release};
        let held = |chunk| Answer(StoreOutput::Provisional { key: 1, chunk });
        let missing = Answer(StoreOutput::Missing { key: 1 });
        let unreadable = Answer(StoreOutput::Unreadable { key: 1 });
        let settled = |chunk| StoreInput::Settle { key: 1, chunk };
        vec![
            (
                "a flush keeps it and writes nothing",
                vec![],
                vec![provisional(1, "gen"), Flush, Get { key: 1 }],
                vec![StageOutput::Flushed { ok: true }, held("gen")],
            ),
            (
                "a written chunk replaces it",
                vec![],
                vec![provisional(1, "gen"), put(1, 0, "lit"), Get { key: 1 }],
                vec![found(1, 0, "lit")],
            ),
            (
                "its settled copy replaces it as a written chunk",
                vec![],
                vec![provisional(1, "gen"), settled("lit"), Get { key: 1 }],
                vec![found(1, 0, "lit")],
            ),
            (
                "a settled copy never replaces a write that a flush drained",
                vec![],
                vec![
                    provisional(1, "gen"),
                    put(1, 1, "edit"),
                    Flush,
                    settled("lit"),
                    Flush,
                    Get { key: 1 },
                ],
                vec![
                    StageOutput::Flushed { ok: true },
                    StageOutput::Flushed { ok: true },
                    found(1, 1, "edit"),
                ],
            ),
            (
                "a settled copy without a provisional chunk is ignored",
                vec![],
                vec![settled("lit"), Get { key: 1 }],
                vec![missing.clone()],
            ),
            (
                "over an unreadable record it answers reads again after a write and a flush",
                vec![1],
                vec![
                    Get { key: 1 },
                    provisional(1, "gen"),
                    put(1, 1, "edit"),
                    Flush,
                    Get { key: 1 },
                    provisional(1, "gen"),
                    Get { key: 1 },
                ],
                vec![
                    unreadable.clone(),
                    StageOutput::Flushed { ok: true },
                    unreadable,
                    held("gen"),
                ],
            ),
            (
                "it never replaces a written chunk, also after a flush",
                vec![],
                vec![
                    put(1, 1, "edit"),
                    Flush,
                    provisional(1, "gen"),
                    Get { key: 1 },
                ],
                vec![StageOutput::Flushed { ok: true }, found(1, 1, "edit")],
            ),
            (
                "a reader holds it until it releases it",
                vec![],
                vec![
                    provisional(1, "gen"),
                    Get { key: 1 },
                    Release { key: 1 },
                    Get { key: 1 },
                    Release { key: 1 },
                    Release { key: 1 },
                    Get { key: 1 },
                ],
                vec![held("gen"), held("gen"), missing],
            ),
        ]
    }

    #[test]
    fn a_provisional_chunk_answers_reads_until_a_written_one_or_its_last_holder_ends_it() {
        for (name, unreadable, inputs, expected) in provisional_cases() {
            let disk = MapDisk {
                unreadable,
                ..MapDisk::default()
            };
            let mut end = InlineEnd::new(StoreStage::new(disk));
            let mut outputs = Vec::new();
            for input in inputs {
                end.receive(input);
                outputs.extend(settle(&mut end));
            }
            assert_eq!(outputs, expected, "{name}");
            assert!(
                end.stage()
                    .disk
                    .chunks
                    .values()
                    .all(|chunk| chunk.chunk != "gen"),
                "{name}: a provisional chunk reached the disk"
            );
        }
    }
}
