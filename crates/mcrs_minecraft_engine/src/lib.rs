#![recursion_limit = "256"]

use bevy_app::{App, Plugin};

use crate::coordinator::coordinator_plugin::CoordinatorPlugin;
use crate::muxer::muxer_plugin::MuxerPlugin;

mod assign_global_entity_id;
mod autosave;
pub mod between_ticks;
mod cell_mail;
pub mod channel_types;
pub mod command_handoff;
pub mod coordinator;
pub mod dim_mail;
pub mod dim_tick;
mod held_joins;
pub mod muxer;
pub mod player_roster;
pub mod to_coordinator;
pub mod to_muxer;
pub mod view_radius;
mod world_state;

pub struct EnginePlugin;

impl Plugin for EnginePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<mcrs_minecraft_engine_player::PlayerPersistencePlugin>() {
            app.add_plugins(mcrs_minecraft_engine_player::PlayerPersistencePlugin);
        }
        app.add_plugins((CoordinatorPlugin, MuxerPlugin));
    }
}

pub use autosave::{AutosaveCadence, AutosavePlugin};
pub use held_joins::HeldJoins;
pub use world_state::{WorldStatePlugin, WorldStateSources, WorldStateWrite, WorldStateWriter};
