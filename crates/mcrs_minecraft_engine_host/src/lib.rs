#![recursion_limit = "256"]

mod assign_global_entity_id;
mod autosave;
mod ban_list_host_plugin;
mod birth_clock;
mod cell_mail;
mod channel_types;
mod chunk_record_compression;
mod command_handoff;
mod coordinator_plugin;
mod dim;
mod dim_cells;
mod dim_mail;
mod dim_tick;
mod entity_id_ranges;
mod game_pause_host_plugin;
mod held_joins;
mod join;
mod op_list_host_plugin;
mod player_roster;
mod roster;
mod server_state_host_plugin;
mod sub_app_builder;
mod synchronous_chunk_writes;
mod to_coordinator;
mod to_muxer;
mod whitelist_host_plugin;
mod world_clock_host_plugin;
mod world_state;

pub use autosave::{AutosaveCadence, AutosavePlugin};
pub use ban_list_host_plugin::BanListHostPlugin;
pub use birth_clock::BirthClockPlugin;
pub use channel_types::ToDim;
pub use chunk_record_compression::ChunkRecordCompression;
pub use command_handoff::{CommandHandoff, SourceMob, SourceState};
pub use coordinator_plugin::{CoordinatorPlugin, enqueue_dim_spawns};
pub use dim::{DimSubAppHandle, drain_dim_despawn_queue, take_dim_outputs};
pub use dim_cells::{DimCells, DimCellsPlugin};
pub use dim_mail::{DimMail, edit_bans, edit_clock, edit_ops, edit_server, edit_whitelist};
pub use dim_tick::{TickDimensions, TickDimensionsSet};
pub use game_pause_host_plugin::GamePauseHostPlugin;
pub use held_joins::HeldJoins;
pub use join::place_joining_players;
pub use mcrs_minecraft_region_disk::{RecordCompression, SynchronousWrites};
pub use op_list_host_plugin::OpListHostPlugin;
pub use player_roster::ForeignPlayers;
pub use server_state_host_plugin::{ServerStateHostPlugin, announce_tick_state};
pub use sub_app_builder::drain_dim_spawn_queue;
pub use synchronous_chunk_writes::SynchronousChunkWrites;
pub use to_coordinator::{JoinRequested, RoutedInput};
pub use to_muxer::{
    ClientOutput, Destination, DimClosed, DimDelivered, DimOpened, JoinPlaced, RoutedDeparture,
};
pub use whitelist_host_plugin::WhitelistHostPlugin;
pub use world_clock_host_plugin::WorldClockHostPlugin;
pub use world_state::{WorldStatePlugin, WorldStateSources, WorldStateWrite, WorldStateWriter};
