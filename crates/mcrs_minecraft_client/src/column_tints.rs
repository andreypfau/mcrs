use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_mesh::SECTION_SIZE;
use mcrs_voxel::ColumnPos;

use crate::tint::{self, BiomeTints};
use mcrs_minecraft_render::{Upload, Uploads};

#[derive(Resource)]
pub struct ColumnTints {
    to_tint: Vec<ColumnPos>,
    tinting: Vec<([u32; 2], Task<Vec<u8>>)>,
    size: [u32; 2],
}

impl ColumnTints {
    pub fn new(size: [u32; 2]) -> Self {
        Self {
            to_tint: Vec::new(),
            tinting: Vec::new(),
            size,
        }
    }

    #[must_use]
    pub(crate) fn idle(&self) -> bool {
        self.to_tint.is_empty() && self.tinting.is_empty()
    }

    pub(crate) fn owe(&mut self, pos: ColumnPos) {
        self.to_tint.push(pos);
    }

    pub(crate) fn forget(&mut self, pos: ColumnPos) {
        self.to_tint.retain(|queued| *queued != pos);
    }

    pub(crate) fn clear(&mut self) {
        self.to_tint.clear();
        self.tinting.clear();
    }

    pub(crate) fn upload_ready(&mut self, uploads: &Uploads) {
        self.tinting
            .retain_mut(|(origin, task)| match check_ready(task) {
                Some(data) => {
                    uploads.push(Upload::Tints {
                        origin: *origin,
                        size: SECTION_SIZE as u32,
                        data,
                    });
                    false
                }
                None => true,
            });
    }

    pub(crate) fn start_tinting(&mut self, palette: &BiomeTints, store: &ColumnStore) {
        let pool = AsyncComputeTaskPool::get();
        for pos in std::mem::take(&mut self.to_tint) {
            let corner = self.corner(pos);
            let world = store.around(pos);
            let palette = palette.clone();
            self.tinting.push((
                corner,
                pool.spawn(async move { tint::tint_column(&world, &palette, pos) }),
            ));
        }
    }

    pub(crate) fn corner(&self, pos: ColumnPos) -> [u32; 2] {
        let wrapped = |axis: i32, size: u32| (axis * SECTION_SIZE as i32).rem_euclid(size as i32);
        [
            wrapped(pos.x, self.size[0]) as u32,
            wrapped(pos.z, self.size[1]) as u32,
        ]
    }
}
