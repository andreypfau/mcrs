use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::block_catalog::BlockCatalog;
use crate::column_tints::ColumnTints;
use crate::loader::{Loader, Status};
use mcrs_minecraft_render::Uploads;

#[derive(SystemParam)]
pub struct Streaming<'w> {
    loader: Res<'w, Loader>,
    catalog: Res<'w, BlockCatalog>,
    tints: Res<'w, ColumnTints>,
    uploads: Res<'w, Uploads>,
}

impl Streaming<'_> {
    pub fn status(&self) -> Status {
        self.loader.status(self.uploads.waiting())
    }

    pub fn done(&self) -> bool {
        self.idle() && self.uploads.waiting() == 0
    }

    fn idle(&self) -> bool {
        self.catalog.idle() && self.tints.idle() && self.loader.idle()
    }
}
