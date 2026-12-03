use core::hash::Hash;
use std::collections::VecDeque;

use rustc_hash::FxHashMap;

use crate::dirty::Dirty;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct WritePlace(u64);

pub(crate) struct Queued<K> {
    pub(crate) key: K,
    pub(crate) place: WritePlace,
}

pub(crate) struct WriteOrder<K> {
    pub(crate) queue: VecDeque<Queued<K>>,
    pub(crate) next_place: WritePlace,
}

impl<K: Copy + Eq + Hash> WriteOrder<K> {
    pub(crate) fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            next_place: WritePlace(0),
        }
    }

    pub(crate) fn take_place(&mut self) -> WritePlace {
        let place = self.next_place;
        self.next_place = WritePlace(place.0.saturating_add(1));
        place
    }

    pub(crate) fn push(&mut self, key: K) -> WritePlace {
        let place = self.take_place();
        self.queue.push_back(Queued { key, place });
        place
    }

    pub(crate) fn current<'a, C, E>(
        dirty: &'a FxHashMap<K, Dirty<C, E>>,
        queued: &Queued<K>,
    ) -> Option<&'a Dirty<C, E>> {
        dirty
            .get(&queued.key)
            .filter(|held| held.place == queued.place)
    }

    pub(crate) fn drop_stale<C, E>(&mut self, dirty: &FxHashMap<K, Dirty<C, E>>) {
        while let Some(queued) = self.queue.front() {
            if Self::current(dirty, queued).is_some() {
                return;
            }
            self.queue.pop_front();
        }
    }

    pub(crate) fn window<'a, C, E>(
        &'a self,
        dirty: &'a FxHashMap<K, Dirty<C, E>>,
        len: usize,
    ) -> impl Iterator<Item = (K, &'a Dirty<C, E>)> {
        self.queue
            .iter()
            .filter_map(|queued| Some((queued.key, Self::current(dirty, queued)?)))
            .take(len)
    }
}
