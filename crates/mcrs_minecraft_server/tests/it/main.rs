#![recursion_limit = "256"]
#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable,
    clippy::unwrap_used,
    reason = "a test reports a failure by panicking"
)]
#![expect(
    clippy::disallowed_macros,
    clippy::disallowed_types,
    reason = "test input is written as JSON"
)]

mod anvil_block_states;
mod attribute_command;
mod ban;
mod block_break;
mod block_entities;
mod block_loot_addressing;
mod block_place;
mod block_support;
mod bridge_dispatch;
mod bridge_inbound;
mod bridge_outbound;
mod bus_e2e;
mod channel_overload;
mod chat;
mod client_join;
mod column_store;
mod commands;
mod configuration_registries;
mod configuration_start;
mod configuration_tags;
mod cross_player_isolation;
mod dead_targets;
mod death_drops;
mod death_messages;
mod dimension_change;
mod dimension_list;
mod dimension_plugins;
mod dimension_type;
mod disconnect;
mod entity_ids;
mod entity_replication;
mod epoch_round_trip;
mod falling_block;
mod game_pause;
mod host_app;
mod host_subapp_handoff;
mod hostile_commands;
mod inventory;
mod item_summon;
mod light_engine_e2e;
mod login_handshake_e2e;
mod login_profile;
mod mob_ai;
mod mob_replication;
#[path = "common/mock_connection.rs"]
mod mock_connection;
mod op_level;
mod own_attributes;
mod persistence;
mod play_state_delivery;
mod player_attack;
mod player_file;
mod player_pose;
mod probe_bans;
mod proxy_forwarding;
mod respawn;
mod run_server_loop_exit;
mod schedule_ambiguity;
mod session_lifecycle;
mod sprint_attribute;
mod subapp_lifecycle;
mod support;
mod swing;
mod teleport_confirmation;
mod thread_budget;
mod tick_determinism;
mod tick_freeze;
mod view_distance;
mod whitelist;
mod world_cells;
mod world_server;
mod worldgen_y_range_clamp;
