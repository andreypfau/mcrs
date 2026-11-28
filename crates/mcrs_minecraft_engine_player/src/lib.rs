mod carried_attributes;
mod cell_crossing;
mod client_info;
mod client_on_ground;
mod client_view_distance;
mod consume_inbound_player_spawn;
mod departure;
mod despawn_inbound_player;
mod dim_player_plugin;
mod dimension_change;
mod drain_player_despawn;
mod enter_level_packets;
mod game_mode;
mod loaded_client;
mod max_health;
mod minecraft_entity;
mod movement;
mod network_id;
mod op_level;
mod persistence;
#[cfg(any(test, feature = "test-support"))]
mod persistence_fixture;
mod player_bundle;
mod player_dimension_change;
mod player_dimensions;
mod player_order;
mod player_signal;
mod player_sprinting;
mod player_state;
mod player_tracker;
mod pose_systems;
mod publish_player_tiles;
mod publish_pose;
mod respawn_packet;
mod send_own_attributes;
mod shift_key;
mod swing;
mod teleport;
mod transform_serde;

pub use cell_crossing::{Crossing, arrive, cross_players, update_remote};
pub use client_info::{ClientInfo, ClientInfoPlugin};
pub use client_on_ground::ClientOnGround;
pub use consume_inbound_player_spawn::InboundPlayerSpawnSet;
pub use departure::{CarriedPlayer, Departure, PlayerTransfer};
pub use despawn_inbound_player::{InboundPlayerDespawnSet, despawn_inbound_player};
pub use dimension_change::{Arrival, DimensionChangeError};
pub use drain_player_despawn::drain_inbound_player_despawn;
pub use enter_level_packets::enter_level_packets;
pub use game_mode::abilities;
pub use loaded_client::{LoadedClientPlugin, UnloadedClient};
pub use max_health::max_health;
pub use minecraft_entity::{InboundDispatch, MinecraftEntity, MinecraftEntityPlugin};
pub use movement::process_movement;
pub use network_id::player_network_id;
pub use persistence::{
    PersistedSnapshotExt, PlayerPersistencePlugin, PlayerSaveQueue, UnreadablePlayerDat,
    apply_join_snapshot, flush_player_saves, load_player, save_player, write_player,
};
pub use player_dimension_change::{check_departure, depart_players, is_own_dimension};
pub use player_dimensions::{PlayerBody, PlayerBodyItem, player_dimensions, player_scale};
pub use player_order::{
    DepartureRequests, OrderedPlayer, PlayerOrder, TeleportOrder, set_game_mode, teleport,
};
pub use player_signal::PlayerSignal;
pub use player_sprinting::PlayerSprinting;
pub use player_state::{Effect, PlayerFileState};
pub use player_tracker::PlayerTrackerPlugin;
pub use pose_systems::PoseSystems;
pub use publish_player_tiles::HiddenPlayer;
pub use respawn_packet::{KeptPlayerData, respawn_packet};
pub use send_own_attributes::OwnAttributesSet;
pub use shift_key::ShiftKey;
pub use swing::{PlayerSwing, PlayerSwingPlugin, SwingPlayer, SwingSimulateSet};
pub use teleport::{MAX_XZ, MAX_XZ_BLOCKS, MAX_Y, TeleportState};

#[cfg(feature = "test-support")]
pub use persistence_fixture::{persistence_test_app, temp_world_dir, test_profile};
