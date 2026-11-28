#![recursion_limit = "256"]

use bevy_app::{App, Plugin};

use crate::coordinator::coordinator_plugin::CoordinatorPlugin;
use crate::muxer::muxer_plugin::MuxerPlugin;

mod advance_digs;
mod assign_global_entity_id;
mod autosave;
pub mod between_ticks;
mod block_break;
mod block_mail;
pub mod block_simulation;
mod block_update;
mod break_session;
mod cell_mail;
mod cell_volume;
pub mod channel_types;
pub mod command_handoff;
pub mod coordinator;
mod dig_rate;
mod diggers;
pub mod dim_mail;
pub mod dim_tick;
mod held_joins;
pub mod muxer;
pub mod player_roster;
mod random_tick_speed;
pub mod to_coordinator;
pub mod to_muxer;
pub mod use_item_on_request;
pub mod view_radius;
pub mod world_kinds;
mod world_state;

#[cfg(feature = "world-access")]
pub use cell_volume::CellVolume;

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
pub use block_break::{BlockBreakSet, eye_position, in_reach, reach};
pub use held_joins::HeldJoins;
pub use world_state::{WorldStatePlugin, WorldStateSources, WorldStateWrite, WorldStateWriter};
