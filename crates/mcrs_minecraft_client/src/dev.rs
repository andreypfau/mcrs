use bevy::prelude::*;
use bevy::window::{Monitor, PrimaryMonitor, WindowPosition};
use mcrs_minecraft_render::DrawMask;
use mcrs_minecraft_render::sky::SkyDrawsOnly;

use crate::config::Knobs;
use crate::dev_play_world::{PlayAtStart, play_at_start, read_world_list};
use crate::loader::Loader;
use crate::stream;
use crate::terrain_debug_entry;
use crate::{dev_census, dev_entry_frame, dev_flight, dev_raster, dev_traces};
use mcrs_minecraft_client_gui::debug_screen::{DebugScreenSet, collecting};
use mcrs_minecraft_client_gui::{debug_entry_fps, debug_entry_system_specs};
use mcrs_minecraft_client_world::client_terrain_set::ClientTerrainSet;
use mcrs_minecraft_client_world::local_player::LocalPlayerTick;

pub struct DevPlugin {
    pub preselected_world: Option<String>,
}

impl Plugin for DevPlugin {
    fn build(&self, app: &mut App) {
        let knobs = Knobs::of(app);
        if let Some(folder_id) = self
            .preselected_world
            .clone()
            .filter(|_| knobs.play_at_start())
        {
            app.insert_resource(PlayAtStart { folder_id })
                .add_systems(Startup, read_world_list)
                .add_systems(Update, play_at_start.run_if(resource_exists::<PlayAtStart>));
        }
        app.add_plugins(dev_raster::RasterPlugin).insert_resource(
            knobs
                .raster_fraction()
                .map(dev_raster::Raster)
                .unwrap_or_default(),
        );
        if let Some(bits) = knobs.draw_mask() {
            app.insert_resource(DrawMask(bits));
        }
        if let Some(only) = knobs.sky_draws_only() {
            app.insert_resource(SkyDrawsOnly(only));
        }
        #[cfg(target_os = "macos")]
        app.insert_resource(crate::dev_gputrace::AutoTrace(knobs.gputrace_path()))
            .init_resource::<crate::dev_gputrace::CaptureFrames>()
            .add_systems(
                Update,
                crate::dev_gputrace::gputrace.run_if(crate::dev_gputrace::trace_due),
            );
        #[cfg(not(target_family = "wasm"))]
        {
            if let Some(level) = knobs.light_guard() {
                app.add_plugins(crate::dev_light_guard::LightGuardPlugin { level });
            }
            if let Some(level) = knobs.chunk_guard() {
                app.add_plugins(crate::dev_chunk_guard::ChunkGuardPlugin { level });
            }
            if knobs.hot_clocks() {
                std::thread::Builder::new()
                    .name("hot clocks".into())
                    .spawn(|| {
                        loop {
                            std::hint::spin_loop();
                        }
                    })
                    .expect("a thread");
            }
            if !knobs.monitor_primary() {
                app.add_systems(PostStartup, place_window);
            }
        }
        if let Some(seconds) = knobs.census_interval() {
            app.insert_resource(dev_census::Census::every(seconds))
                .add_systems(Update, dev_census::census.run_if(dev_census::due));
        }
        #[cfg(feature = "telemetry-tracy")]
        if knobs.tracy_preview() {
            app.init_resource::<crate::dev_tracy_preview::Preview>()
                .add_systems(Update, crate::dev_tracy_preview::request);
        }
        app.add_systems(
            Update,
            dev_traces::record_traces
                .in_set(ClientTerrainSet::Build)
                .after(stream::flush_streams)
                .run_if(stream::can_stream)
                .run_if(dev_traces::traces_pending),
        )
        .insert_resource(dev_entry_frame::UploadBudget(knobs.upload_budget()))
        .add_systems(
            Update,
            (
                dev_entry_frame::display
                    .after(debug_entry_fps::display)
                    .before(debug_entry_fps::display_version),
                dev_entry_frame::display_triangles
                    .after(debug_entry_system_specs::display)
                    .before(terrain_debug_entry::display)
                    .run_if(resource_exists::<Loader>),
            )
                .in_set(DebugScreenSet::Collect)
                .run_if(collecting),
        );
    }
}

pub fn script_flight(app: &mut App) {
    let knobs = Knobs::of(app);
    let Some(speed) = knobs.scripted_flight() else {
        return;
    };
    app.insert_resource(dev_flight::ScriptedFlight {
        flying_speed: speed,
        turn_at: knobs.turn_after(),
        turned: false,
        cruise_height: None,
    })
    .add_systems(
        FixedUpdate,
        dev_flight::fly_scripted
            .after(crate::input::read_movement_keys)
            .before(LocalPlayerTick),
    );
}

pub fn place_window(
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    window: Option<Single<&mut Window>>,
) {
    let Some(mut window) = window else {
        return;
    };
    let Some((monitor, _)) = monitors
        .iter()
        .max_by_key(|(monitor, primary)| (monitor.refresh_rate_millihertz, *primary))
    else {
        return;
    };
    let free = IVec2::new(
        monitor.physical_width as i32 - window.resolution.physical_width() as i32,
        monitor.physical_height as i32 - window.resolution.physical_height() as i32,
    );
    window.position = WindowPosition::At(monitor.physical_position + free.max(IVec2::ZERO) / 2);
    info!(
        name = monitor.name.as_deref().unwrap_or("?"),
        hz = monitor.refresh_rate_millihertz.map(|hz| hz as f32 / 1000.0),
        at = ?window.position,
        "window monitor"
    );
}
