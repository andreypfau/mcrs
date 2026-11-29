use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerLoad {
    #[default]
    Loaded,
    Loading(LoadProgress),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadProgress {
    level_chunks_started: bool,
    pub(crate) tick_ends_sent: u8,
}

impl LoadProgress {
    pub(crate) fn start_level_chunks(&mut self) {
        self.level_chunks_started = true;
    }

    pub(crate) fn ready_to_end(&self, level_ready: bool) -> bool {
        self.level_chunks_started && level_ready
    }
}
