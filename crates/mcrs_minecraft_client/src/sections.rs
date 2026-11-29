use bevy::platform::collections::{HashMap, HashSet};

use crate::mesh_queue::MeshQueue;
use mcrs_minecraft_mesh::DrawKind;
use mcrs_minecraft_mesh::arena::Block;

pub(crate) struct Resident {
    pub(crate) quads: Block,
    pub(crate) models: Block,
    pub(crate) faces: Block,
    pub(crate) slot: u32,
    pub(crate) groups: [(u32, u32); DrawKind::COUNT],
}

#[derive(Default)]
struct Section {
    resident: Option<Resident>,
    work: Work,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Work {
    #[default]
    Idle,
    Queued,
    Meshing {
        orphaned: bool,
    },
    Deferred,
}

#[derive(Default)]
pub(crate) struct Sections {
    states: HashMap<[i32; 3], Section>,
    queue: MeshQueue,
    tally: Tally,
}

#[derive(Default)]
struct Tally {
    queued: usize,
    residents: usize,
    deferred: HashSet<[i32; 3]>,
}

impl Sections {
    pub(crate) fn work(&self, at: [i32; 3]) -> Work {
        self.states
            .get(&at)
            .map_or(Work::Idle, |section| section.work)
    }

    fn set_work(&mut self, at: [i32; 3], work: Work) {
        let entry = self.states.entry(at).or_default();
        match entry.work {
            Work::Queued => self.tally.queued -= 1,
            Work::Deferred => {
                self.tally.deferred.remove(&at);
            }
            Work::Idle | Work::Meshing { .. } => {}
        }
        match work {
            Work::Queued => self.tally.queued += 1,
            Work::Deferred => {
                self.tally.deferred.insert(at);
            }
            Work::Idle | Work::Meshing { .. } => {}
        }
        entry.work = work;
        self.prune(at);
    }

    fn prune(&mut self, at: [i32; 3]) {
        if self
            .states
            .get(&at)
            .is_some_and(|section| section.work == Work::Idle && section.resident.is_none())
        {
            self.states.remove(&at);
        }
    }

    pub(crate) fn resident_count(&self) -> usize {
        self.tally.residents
    }

    pub(crate) fn queued(&self) -> usize {
        self.tally.queued
    }

    pub(crate) fn is_meshing(&self, at: [i32; 3]) -> bool {
        matches!(self.work(at), Work::Meshing { .. })
    }

    pub(crate) fn resident(&self, at: [i32; 3]) -> Option<&Resident> {
        self.states.get(&at)?.resident.as_ref()
    }

    pub(crate) fn resident_mut(&mut self, at: [i32; 3]) -> Option<&mut Resident> {
        self.states.get_mut(&at)?.resident.as_mut()
    }

    pub(crate) fn residents(&self) -> impl Iterator<Item = ([i32; 3], &Resident)> {
        self.states
            .iter()
            .filter_map(|(at, section)| Some((*at, section.resident.as_ref()?)))
    }

    pub(crate) fn enqueue(&mut self, at: [i32; 3], camera: [i32; 3]) {
        if !matches!(self.work(at), Work::Idle | Work::Deferred) {
            return;
        }
        self.set_work(at, Work::Queued);
        self.queue.push(at, camera);
    }

    #[cfg(test)]
    pub(crate) fn dequeue(&mut self, at: [i32; 3]) {
        if self.work(at) == Work::Queued {
            self.set_work(at, Work::Idle);
        }
    }

    pub(crate) fn pop_nearest(&mut self, camera: [i32; 3]) -> Option<[i32; 3]> {
        if self.tally.queued == 0 {
            return None;
        }
        let Self {
            states,
            queue,
            tally,
        } = self;
        let at = queue.pop_nearest(camera, tally.queued, |at| {
            states
                .get(&at)
                .is_some_and(|section| section.work == Work::Queued)
        })?;
        self.set_work(at, Work::Idle);
        Some(at)
    }

    pub(crate) fn start_meshing(&mut self, at: [i32; 3]) {
        self.set_work(at, Work::Meshing { orphaned: false });
    }

    pub(crate) fn finish_meshing(&mut self, at: [i32; 3]) -> Option<bool> {
        let Work::Meshing { orphaned } = self.work(at) else {
            return None;
        };
        self.set_work(at, Work::Idle);
        Some(orphaned)
    }

    pub(crate) fn settle(&mut self, at: [i32; 3], held: Resident) -> Option<Resident> {
        let replaced = self.states.entry(at).or_default().resident.replace(held);
        if replaced.is_none() {
            self.tally.residents += 1;
        }
        replaced
    }

    pub(crate) fn defer(&mut self, at: [i32; 3]) {
        if self.work(at) == Work::Idle {
            self.set_work(at, Work::Deferred);
        }
    }

    pub(crate) fn take_resident(&mut self, at: [i32; 3]) -> Option<Resident> {
        let held = self.states.get_mut(&at)?.resident.take()?;
        self.tally.residents -= 1;
        self.prune(at);
        Some(held)
    }

    pub(crate) fn depart(&mut self, at: [i32; 3]) {
        match self.work(at) {
            Work::Meshing { .. } => self.set_work(at, Work::Meshing { orphaned: true }),
            Work::Queued | Work::Deferred => self.set_work(at, Work::Idle),
            Work::Idle => {}
        }
    }

    pub(crate) fn requeue_deferred(&mut self, camera: [i32; 3]) {
        for at in std::mem::take(&mut self.tally.deferred) {
            self.enqueue(at, camera);
        }
    }
}

#[cfg(test)]
mod mesh_queue_tests {
    use super::*;

    #[test]
    pub(crate) fn a_requeued_section_does_not_underflow_the_entry_count() {
        let mut sections = Sections::default();
        let requeued = [4, 0, 0];
        let other = [5, 0, 0];
        sections.enqueue(requeued, [0; 3]);
        sections.dequeue(requeued);
        sections.enqueue(requeued, [0; 3]);
        sections.enqueue(other, [0; 3]);
        let Sections { states, queue, .. } = &mut sections;
        queue.rebucket([0; 3], |at| {
            states
                .get(&at)
                .is_some_and(|section| section.work == Work::Queued)
        });
        assert_eq!(sections.pop_nearest([0; 3]), Some(requeued));
        assert_eq!(sections.pop_nearest([0; 3]), Some(other));
        assert_eq!(sections.pop_nearest([0; 3]), None);
    }
}
