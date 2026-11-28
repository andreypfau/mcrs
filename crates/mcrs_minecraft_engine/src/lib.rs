#![recursion_limit = "256"]

use bevy_app::{App, Plugin};
use mcrs_minecraft_engine_host::CoordinatorPlugin;

use crate::muxer::muxer_plugin::MuxerPlugin;

pub mod between_ticks;
pub mod muxer;
pub mod view_radius;

pub struct EnginePlugin;

impl Plugin for EnginePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<mcrs_minecraft_engine_player::PlayerPersistencePlugin>() {
            app.add_plugins(mcrs_minecraft_engine_player::PlayerPersistencePlugin);
        }
        app.add_plugins((CoordinatorPlugin, MuxerPlugin));
    }
}
