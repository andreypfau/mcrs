use bevy::prelude::*;

#[derive(Default)]
pub(crate) struct MeshQueue {
    buckets: Vec<Vec<[i32; 3]>>,
    reference: [i32; 3],
    entries: usize,
    scratch: Vec<[i32; 3]>,
}

const QUEUE_BUCKETS: usize = 256;
const QUEUE_STEP: usize = 8;

impl MeshQueue {
    fn bucket(at: [i32; 3], from: [i32; 3]) -> usize {
        let axis = |a: i32, c: i32| a.abs_diff(c) as usize;
        axis(at[0], from[0])
            .max(axis(at[1], from[1]))
            .max(axis(at[2], from[2]))
            .min(QUEUE_BUCKETS - 1)
    }

    pub(crate) fn push(&mut self, at: [i32; 3], camera: [i32; 3]) {
        if self.buckets.is_empty() {
            self.buckets = (0..QUEUE_BUCKETS).map(|_| Vec::new()).collect();
            self.reference = camera;
        }
        self.buckets[Self::bucket(at, self.reference)].push(at);
        self.entries += 1;
    }

    pub(crate) fn pop_nearest(
        &mut self,
        camera: [i32; 3],
        queued: usize,
        is_queued: impl Fn([i32; 3]) -> bool,
    ) -> Option<[i32; 3]> {
        let moved = Self::bucket(camera, self.reference) >= QUEUE_STEP;
        if moved || self.entries > 2 * queued + 1024 {
            self.rebucket(camera, &is_queued);
        }
        for bucket in &mut self.buckets {
            while let Some(at) = bucket.pop() {
                self.entries -= 1;
                if is_queued(at) {
                    return Some(at);
                }
            }
        }
        None
    }

    pub(crate) fn rebucket(&mut self, camera: [i32; 3], is_queued: impl Fn([i32; 3]) -> bool) {
        self.scratch.clear();
        for bucket in &mut self.buckets {
            self.scratch
                .extend(bucket.drain(..).filter(|at| is_queued(*at)));
        }
        self.reference = camera;
        self.entries = self.scratch.len();
        for at in self.scratch.drain(..) {
            self.buckets[Self::bucket(at, camera)].push(at);
        }
    }
}
