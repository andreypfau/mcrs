use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerLoad {
    #[default]
    Loaded,
    Loading(LoadProgress),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadProgress {
    pub(crate) level_chunks_started: bool,
    pub(crate) tick_ends_sent: u8,
}
