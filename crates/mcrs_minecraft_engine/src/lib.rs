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
mod carried_attributes;
mod cell_crossing;
mod cell_mail;
mod cell_volume;
pub mod channel_types;
pub mod client_info;
pub mod client_on_ground;
mod client_view_distance;
pub mod command_handoff;
mod consume_inbound_player_spawn;
pub mod coordinator;
mod departure;
pub mod despawn_inbound_player;
mod dig_rate;
mod diggers;
pub mod dim_mail;
mod dim_player_plugin;
pub mod dim_tick;
pub mod dimension_change;
pub mod drain_player_despawn;
mod enter_level_packets;
mod game_mode;
mod held_joins;
pub mod loaded_client;
mod max_health;
pub mod minecraft_entity;
mod movement;
pub mod muxer;
pub mod network_id;
mod op_level;
mod persistence;
mod player_bundle;
mod player_dimension_change;
mod player_dimensions;
pub mod player_order;
pub mod player_roster;
pub mod player_signal;
pub mod player_sprinting;
pub mod player_state;
mod player_tracker;
mod pose_systems;
mod publish_player_tiles;
mod publish_pose;
mod random_tick_speed;
mod respawn_packet;
mod send_own_attributes;
mod shift_key;
pub mod swing;
pub mod teleport;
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
        if !app.is_plugin_added::<persistence::PlayerPersistencePlugin>() {
            app.add_plugins(persistence::PlayerPersistencePlugin);
        }
        app.add_plugins((CoordinatorPlugin, MuxerPlugin));
    }
}

pub use autosave::{AutosaveCadence, AutosavePlugin};
pub use block_break::{BlockBreakSet, eye_position, in_reach, reach};
pub use consume_inbound_player_spawn::InboundPlayerSpawnSet;
pub use held_joins::HeldJoins;
pub use max_health::max_health;
pub use persistence::{
    PersistedSnapshotExt, PlayerPersistencePlugin, UnreadablePlayerDat, apply_join_snapshot,
    load_player, save_player, write_player,
};
pub use player_dimension_change::{check_departure, is_own_dimension};
pub use player_dimensions::{PlayerBody, PlayerBodyItem, player_dimensions, player_scale};
pub use pose_systems::PoseSystems;
pub use publish_player_tiles::HiddenPlayer;
pub use respawn_packet::{KeptPlayerData, respawn_packet};
pub use send_own_attributes::OwnAttributesSet;
pub use shift_key::ShiftKey;
pub use world_state::{WorldStatePlugin, WorldStateSources, WorldStateWrite, WorldStateWriter};
