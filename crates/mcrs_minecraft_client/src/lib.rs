#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "an application has no caller to return an error to"
)]
#![recursion_limit = "256"]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_macros,
        clippy::disallowed_types,
        reason = "test input is written as JSON"
    )
)]

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;

#[cfg(target_os = "macos")]
pub mod app_nap;
mod block_catalog;
pub mod camera;
mod camera_distance;
pub mod camera_mode_keys;
pub mod cave;
mod client_core_plugins;
mod client_terrain_plugin;
mod column_tints;
pub mod config;
#[cfg(all(feature = "control", unix))]
pub mod control;
#[cfg(feature = "dev")]
pub mod dev;
#[cfg(feature = "dev")]
mod dev_census;
#[cfg(all(feature = "dev", not(target_family = "wasm")))]
mod dev_chunk_guard;
#[cfg(feature = "dev")]
mod dev_entry_frame;
#[cfg(feature = "dev")]
mod dev_flight;
#[cfg(all(feature = "dev", target_os = "macos"))]
mod dev_gputrace;
#[cfg(all(feature = "dev", feature = "singleplayer", not(target_family = "wasm")))]
mod dev_join_menu;
#[cfg(feature = "dev")]
mod dev_knobs;
#[cfg(all(feature = "dev", not(target_family = "wasm")))]
mod dev_light_guard;
#[cfg(feature = "dev")]
mod dev_play_world;
#[cfg(feature = "dev")]
mod dev_raster;
#[cfg(feature = "dev")]
mod dev_traces;
#[cfg(all(feature = "dev", feature = "telemetry-tracy"))]
mod dev_tracy_preview;
pub mod entities;
pub mod frozen_clocks;
#[cfg(not(target_family = "wasm"))]
pub mod game_directory;
mod glyph_page;
pub mod hand_keys_plugin;
#[cfg(not(target_family = "wasm"))]
pub mod headless;
pub mod input;
pub mod light_volume;
mod loader;
pub mod local_player_body;
#[cfg(all(feature = "singleplayer", not(target_family = "wasm")))]
pub mod local_server;
mod mesh_queue;
pub mod name_tag;
#[cfg(not(target_family = "wasm"))]
pub mod offscreen;
pub mod options;
#[cfg(not(target_family = "wasm"))]
mod options_file;
pub mod player_skins;
#[cfg(all(feature = "scene", not(target_family = "wasm")))]
pub mod scene_capture;
#[cfg(all(feature = "scene", not(target_family = "wasm")))]
pub mod scene_record;
#[cfg(not(target_family = "wasm"))]
pub mod screenshot;
pub mod section_drawn;
mod sections;
#[cfg(not(target_family = "wasm"))]
pub mod settle;
mod show_world;
pub mod sign_text;
#[cfg(not(target_family = "wasm"))]
mod skin_download;
pub mod sky;
pub mod sky_state;
pub mod stream;
pub mod stream_focus;
mod streaming;
pub mod terrain_debug_entry;
#[cfg(all(feature = "test-support", not(target_family = "wasm")))]
pub mod test_support;
pub mod tint;
#[cfg(not(target_family = "wasm"))]
mod title;
pub mod vanilla;
#[cfg(target_family = "wasm")]
pub mod web;
#[cfg(not(target_family = "wasm"))]
pub mod window_options;
#[cfg(all(feature = "singleplayer", not(target_family = "wasm")))]
pub mod world_list;

pub use block_catalog::load_gui_atlas;
pub use client_core_plugins::ClientCorePlugins;
pub use client_terrain_plugin::ClientTerrainPlugin;
pub use show_world::show_world;

#[derive(Message)]
pub struct Unsettled;

pub struct ClientPlugins(pub config::Knobs);

impl PluginGroup for ClientPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(vanilla::VanillaAssetsPlugin)
            .add(input::ClientInputPlugin)
            .add(hand_keys_plugin::HandKeysPlugin)
            .add(camera_mode_keys::CameraModeKeysPlugin)
            .add(options::ClientOptionsPlugin {
                options: self.0.options(),
                file: self.0.options_file(),
                gui_scale: self.0.gui_scale(),
            })
            .add(camera::CameraPlugin)
            .add(mcrs_minecraft_client_gui::debug_screen::DebugScreenPlugin {
                stats_interval: self.0.stats_interval(),
                always_time_passes: self.0.always_time_passes(),
            })
            .add(mcrs_minecraft_client_gui::chunk_map::ChunkMapPlugin {
                visible: self.0.chunk_map(),
            })
            .add(mcrs_minecraft_client_gui::light_levels::LightLevelsPlugin::<
                camera::PlayerCamera,
            >::new(self.0.light_levels()))
            .add(sky::SkyPlugin)
            .add(frozen_clocks::FrozenClocksPlugin)
    }
}
