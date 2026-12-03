#![recursion_limit = "2048"]

pub mod configuration;
mod data_pack;
mod dimension_worlds_plugin;
mod join_sources;
mod keep_alive;
pub mod login;
mod loopback_ops;
mod require;
pub mod runner;
mod server_core_plugin;
mod server_network_plugin;
mod server_thread;
mod session_state;
mod shutdown;
mod status;
mod world_open_error;
pub mod world_options;

pub use data_pack::{DataPack, DataPackError};
pub use dimension_worlds_plugin::DimensionWorldsPlugin;
pub use login::NetworkCompressionThreshold;
pub use loopback_ops::ServerProfile;
pub use mcrs_engine_link::Placement;
#[cfg(feature = "client-jar")]
pub use mcrs_minecraft_client_jar::ClientJar;
pub use mcrs_minecraft_engine_host::{RecordCompression, SynchronousWrites};
pub use mcrs_minecraft_engine_world::server_loop::spawn_server_thread;
pub use mcrs_minecraft_engine_world::world_cells::WorldCells;
pub use mcrs_minecraft_game_mode::GameMode;
pub use mcrs_minecraft_network::inbound_rate::InboundRateLimit;
pub use mcrs_minecraft_network::{BoundAddress, EmptyForwardingSecret, ForwardingSecret};
pub use runner::{DEFAULT_TPS, run_server_loop, run_server_loop_with};
pub use server_core_plugin::ServerCorePlugin;
pub use server_network_plugin::ServerNetworkPlugin;
pub use server_thread::{ServerThread, ServerThreadError};
pub use session_state::{LoginState, SessionsById};
pub use shutdown::{ShutdownPlugin, ShutdownRequest};
pub use world_open_error::WorldOpenError;
