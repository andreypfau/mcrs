use std::collections::VecDeque;

use mcrs_engine_link::{Stage, Step};
use rustc_hash::{FxHashMap, FxHashSet};
use tracing::error;

use crate::chunk_version::ChunkVersion;
use crate::disk_store::DiskStore;
use crate::store_input::StoreInput;
use crate::store_output::StoreOutput;
use crate::versioned_chunk::{VersionedChunk, keep_latest};

pub(crate) const MAX_UNFLUSHED_CHUNKS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StageOutput<K, C> {
    Answer(StoreOutput<K, C>),
    Flushed { ok: bool },
}

struct Provisional<C> {
    chunk: C,
    holders: u32,
}

pub(crate) struct StoreStage<D: DiskStore> {
    cache: FxHashMap<D::Key, VersionedChunk<D::Chunk>>,
    provisional: FxHashMap<D::Key, Provisional<D::Chunk>>,
    written: FxHashSet<D::Key>,
    unreadable: FxHashSet<D::Key>,
    disk: D,
    inputs: VecDeque<StoreInput<D::Key, D::Chunk>>,
}

impl<D: DiskStore> StoreStage<D> {
    pub(crate) fn new(disk: D) -> Self {
        Self {
            cache: FxHashMap::default(),
            provisional: FxHashMap::default(),
            written: FxHashSet::default(),
            unreadable: FxHashSet::default(),
            disk,
            inputs: VecDeque::new(),
        }
    }

    fn put(&mut self, key: D::Key, chunk: VersionedChunk<D::Chunk>) {
        self.written.insert(key);
        self.provisional.remove(&key);
        keep_latest(&mut self.cache, key, chunk);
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

    fn answer(&mut self, key: D::Key) -> StoreOutput<D::Key, D::Chunk> {
        if let Some(chunk) = self.cache.get(&key) {
            return StoreOutput::Found {
                key,
                chunk: chunk.clone(),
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
            Ok(Some(chunk)) => StoreOutput::Found { key, chunk },
            Ok(None) => StoreOutput::Missing { key },
            Err(err) => {
                error!(%err, "the disk store did not read a chunk");
                self.unreadable.insert(key);
                StoreOutput::Unreadable { key }
            }
        }
    }

    fn flush_over_bound(&mut self) {
        if self.cache.len() >= MAX_UNFLUSHED_CHUNKS {
            self.flush();
        }
    }

    fn flush(&mut self) -> bool {
        for (key, chunk) in self.cache.drain() {
            self.disk.write(key, chunk);
        }
        match self.disk.flush() {
            Ok(()) => true,
            Err(err) => {
                error!(%err, "the disk store did not flush its chunks");
                false
            }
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
                StoreInput::Put { key, chunk } => {
                    self.put(key, chunk);
                    self.flush_over_bound();
                }
                StoreInput::PutProvisional { key, chunk } => self.put_provisional(key, chunk),
                StoreInput::Settle { key, chunk } => {
                    self.settle(key, chunk);
                    self.flush_over_bound();
                }
                StoreInput::Release { key } => self.release(key),
                StoreInput::Get { key } => step.emit(StageOutput::Answer(self.answer(key))),
                StoreInput::Flush => {
                    let ok = self.flush();
                    step.emit(StageOutput::Flushed { ok });
                }
            }
        }
    }

    fn has_work(&self) -> bool {
        !self.inputs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_engine_link::{Link, Placement};
    use rustc_hash::FxHashMap;

    #[derive(Default)]
    struct MapDisk {
        chunks: FxHashMap<u32, VersionedChunk<&'static str>>,
        pending: FxHashMap<u32, VersionedChunk<&'static str>>,
        unreadable: Vec<u32>,
        flush_fails: bool,
        flushes: usize,
    }

    #[derive(Debug)]
    struct Failure;

    impl std::fmt::Display for Failure {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("flush")
        }
    }

    impl DiskStore for MapDisk {
        type Key = u32;
        type Chunk = &'static str;
        type Error = Failure;

        fn read(&mut self, key: u32) -> Result<Option<VersionedChunk<&'static str>>, Failure> {
            if self.unreadable.contains(&key) {
                return Err(Failure);
            }
            Ok(self
                .pending
                .get(&key)
                .or_else(|| self.chunks.get(&key))
                .cloned())
        }

        fn write(&mut self, key: u32, chunk: VersionedChunk<&'static str>) {
            if self.unreadable.contains(&key) {
                return;
            }
            keep_latest(&mut self.pending, key, chunk);
        }

        fn flush(&mut self) -> Result<(), Failure> {
            self.flushes += 1;
            if self.flush_fails {
                return Err(Failure);
            }
            self.chunks.extend(self.pending.drain());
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
                    StageOutput::Answer(StoreOutput::Found {
                        key: 1,
                        chunk: version(2, "second"),
                    }),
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
        assert_eq!(
            outputs,
            [StageOutput::Answer(StoreOutput::Found {
                key: 7,
                chunk: version(3, "saved"),
            })]
        );
    }

    #[test]
    fn a_flush_writes_the_unwritten_versions_to_the_disk_and_clears_them() {
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(MapDisk::default()));
        end.receive(put(4, 1, "cold"));
        end.receive(StoreInput::Flush);
        let _ = end.step();
        assert_eq!(end.stage().disk.chunks.get(&4), Some(&version(1, "cold")));
        assert!(end.stage().cache.is_empty());
        assert_eq!(end.stage().disk.flushes, 1);
    }

    #[test]
    fn a_get_does_not_keep_a_chunk_that_only_the_disk_holds() {
        let mut disk = MapDisk::default();
        disk.chunks.insert(7, version(3, "first"));
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(disk));
        end.receive(StoreInput::Get { key: 7 });
        let first: Vec<_> = end.step().collect();
        end.stage_mut().disk.chunks.insert(7, version(4, "second"));
        end.receive(StoreInput::Get { key: 7 });
        let second: Vec<_> = end.step().collect();
        assert_eq!(
            first,
            [StageOutput::Answer(StoreOutput::Found {
                key: 7,
                chunk: version(3, "first"),
            })]
        );
        assert_eq!(
            second,
            [StageOutput::Answer(StoreOutput::Found {
                key: 7,
                chunk: version(4, "second"),
            })]
        );
    }

    #[test]
    fn a_flush_that_fails_leaves_the_chunks_with_the_disk_for_the_next_try() {
        let disk = MapDisk {
            flush_fails: true,
            ..MapDisk::default()
        };
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(disk));
        end.receive(put(4, 1, "cold"));
        end.receive(StoreInput::Flush);
        end.receive(StoreInput::Get { key: 4 });
        let failed: Vec<_> = end.step().collect();
        assert_eq!(
            failed,
            [
                StageOutput::Flushed { ok: false },
                StageOutput::Answer(StoreOutput::Found {
                    key: 4,
                    chunk: version(1, "cold"),
                }),
            ]
        );
        assert!(end.stage().cache.is_empty());

        end.stage_mut().disk.flush_fails = false;
        end.receive(StoreInput::Flush);
        let retried: Vec<_> = end.step().collect();
        assert_eq!(retried, [StageOutput::Flushed { ok: true }]);
        assert_eq!(end.stage().disk.chunks.get(&4), Some(&version(1, "cold")));
    }

    #[test]
    fn late_older_put_keeps_the_version_a_failed_flush_left() {
        let disk = MapDisk {
            flush_fails: true,
            ..MapDisk::default()
        };
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(disk));
        end.receive(put(4, 2, "new"));
        end.receive(StoreInput::Flush);
        end.receive(put(4, 1, "old"));
        end.receive(StoreInput::Flush);
        let _ = end.step().collect::<Vec<_>>();

        end.stage_mut().disk.flush_fails = false;
        end.receive(StoreInput::Flush);
        let _ = end.step().collect::<Vec<_>>();
        assert_eq!(end.stage().disk.chunks.get(&4), Some(&version(2, "new")));
    }

    #[test]
    fn a_memory_disk_keeps_its_chunks_through_a_flush() {
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(crate::MemoryDisk::<
            u32,
            &'static str,
            Failure,
        >::new()));
        end.receive(put(4, 1, "edit"));
        end.receive(StoreInput::Flush);
        end.receive(StoreInput::Get { key: 4 });
        let outputs: Vec<_> = end.step().collect();
        assert_eq!(
            outputs,
            [
                StageOutput::Flushed { ok: true },
                StageOutput::Answer(StoreOutput::Found {
                    key: 4,
                    chunk: version(1, "edit"),
                }),
            ]
        );
    }

    #[test]
    fn the_cache_flushes_by_itself_when_it_passes_the_bound() {
        let written: [fn(u32) -> Vec<StoreInput<u32, &'static str>>; 2] = [
            |key| vec![put(key, 1, "cold")],
            |key| {
                vec![
                    provisional(key, "gen"),
                    StoreInput::Settle { key, chunk: "lit" },
                ]
            },
        ];
        for inputs in written {
            let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(MapDisk::default()));
            for key in 0..MAX_UNFLUSHED_CHUNKS as u32 {
                for input in inputs(key) {
                    end.receive(input);
                }
            }
            let outputs: Vec<_> = end.step().collect();
            assert!(outputs.is_empty());
            assert!(end.stage().cache.is_empty());
            assert_eq!(end.stage().disk.chunks.len(), MAX_UNFLUSHED_CHUNKS);
        }
    }

    #[test]
    fn a_failing_disk_is_not_flushed_again_for_every_put_over_the_bound() {
        let disk = MapDisk {
            flush_fails: true,
            ..MapDisk::default()
        };
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(disk));
        for key in 0..MAX_UNFLUSHED_CHUNKS as u32 + 10 {
            end.receive(put(key, 1, "cold"));
        }
        let _ = end.step();
        assert_eq!(end.stage().disk.flushes, 1);
    }

    fn provisional(key: u32, chunk: &'static str) -> StoreInput<u32, &'static str> {
        StoreInput::PutProvisional { key, chunk }
    }

    #[test]
    fn a_provisional_chunk_answers_reads_until_a_written_one_or_its_last_holder_ends_it() {
        use StageOutput::Answer;
        use StoreInput::{Flush, Get, Release};
        let held = |chunk| Answer(StoreOutput::Provisional { key: 1, chunk });
        let found = |number, chunk| {
            Answer(StoreOutput::Found {
                key: 1,
                chunk: version(number, chunk),
            })
        };
        let missing = Answer(StoreOutput::Missing { key: 1 });
        let unreadable = Answer(StoreOutput::Unreadable { key: 1 });
        let settle = |chunk| StoreInput::Settle { key: 1, chunk };
        let cases: Vec<(&str, Vec<u32>, Vec<StoreInput<u32, &'static str>>, Vec<_>)> = vec![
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
                vec![found(0, "lit")],
            ),
            (
                "its settled copy replaces it as a written chunk",
                vec![],
                vec![provisional(1, "gen"), settle("lit"), Get { key: 1 }],
                vec![found(0, "lit")],
            ),
            (
                "a settled copy never replaces a write that a flush drained",
                vec![],
                vec![
                    provisional(1, "gen"),
                    put(1, 1, "edit"),
                    Flush,
                    settle("lit"),
                    Flush,
                    Get { key: 1 },
                ],
                vec![
                    StageOutput::Flushed { ok: true },
                    StageOutput::Flushed { ok: true },
                    found(1, "edit"),
                ],
            ),
            (
                "a settled copy without a provisional chunk is ignored",
                vec![],
                vec![settle("lit"), Get { key: 1 }],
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
                vec![StageOutput::Flushed { ok: true }, found(1, "edit")],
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
        ];
        for (name, unreadable, inputs, expected) in cases {
            let disk = MapDisk {
                unreadable,
                ..MapDisk::default()
            };
            let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(disk));
            for input in inputs {
                end.receive(input);
            }
            let outputs: Vec<_> = end.step().collect();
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

    #[test]
    fn provisional_chunks_do_not_count_toward_the_flush_bound() {
        let mut end = mcrs_engine_link::InlineEnd::new(StoreStage::new(MapDisk::default()));
        for key in 0..MAX_UNFLUSHED_CHUNKS as u32 {
            end.receive(provisional(key, "gen"));
        }
        let _ = end.step();
        assert_eq!(end.stage().disk.flushes, 0);
    }
}
