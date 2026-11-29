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
    tick_ends_sent: u8,
}

impl LoadProgress {
    pub(crate) fn start_level_chunks(&mut self) {
        self.level_chunks_started = true;
    }

    pub(crate) fn record_tick_end(&mut self) {
        self.tick_ends_sent = self.tick_ends_sent.saturating_add(1);
    }

    pub(crate) fn ready_to_end(&self, level_ready: impl FnOnce() -> bool) -> bool {
        self.level_chunks_started && level_ready()
    }

    pub(crate) fn gave_up_waiting(&self, tick_ends_allowed: u8) -> bool {
        self.tick_ends_sent >= tick_ends_allowed
    }
}
