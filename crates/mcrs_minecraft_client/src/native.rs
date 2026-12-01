use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::AssetPlugin;
use bevy::asset::io::AssetSourceId;
use bevy::asset::io::file::FileAssetReader;
use bevy::log::{BoxedLayer, LogPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::WgpuFeatures;
use bevy::render::settings::WgpuSettings;
use bevy::transform::TransformSystems;
use bevy::window::ExitCondition;
use bevy::window::{
    Monitor, MonitorSelection, PrimaryMonitor, WindowLevel, WindowPosition, WindowResolution,
};
use bevy::winit::WinitPlugin;
use mcrs_minecraft_biome_file::BiomeFile;
use mcrs_minecraft_datapack::DirectoryPacks;
use mcrs_minecraft_dimension_environment::dimension_type::DimensionTypeFile;
use mcrs_minecraft_dimension_environment::environment::WeatherLevel;
use mcrs_minecraft_engine_world::entity::physics::Transform as PhysicsTransform;
use mcrs_minecraft_environment::{AdvanceTime, WorldClocks};
use mcrs_minecraft_registries::CurrentRegistries;
use mcrs_minecraft_resource::Id;

use mcrs_minecraft_assets::packs::PackRoots;
use mcrs_minecraft_client::config::{Knobs, MAX_VIEW_DISTANCE, TerrainLimits};
use mcrs_minecraft_client::headless::HeadlessClientPlugin;
#[cfg(feature = "scene")]
use mcrs_minecraft_client::scene_capture::SceneCapturePlugin;
use mcrs_minecraft_client::screenshot;
use mcrs_minecraft_client::{
    ClientCorePlugins, ClientPlugins, ClientTerrainPlugin, config,
    game_directory::{GameDirectory, Platform},
    offscreen, sky, vanilla, window_options,
};
use mcrs_minecraft_client_gui::menu_plugin::MenuPlugin;
use mcrs_minecraft_client_gui::menu_screens_plugin::MenuScreensPlugin;
use mcrs_minecraft_client_gui::{chat_input, death_screen_plugin, game_mode_switcher, health_hud};
use mcrs_minecraft_client_world::asset_source::asset_source;
use mcrs_minecraft_client_world::client_chat_plugin::ClientChatPlugin;
use mcrs_minecraft_client_world::registries::ClientRegistriesPlugin;
#[cfg(feature = "singleplayer")]
use mcrs_minecraft_client_world::world_list::{WorldList, WorldStoreError};
use mcrs_minecraft_client_world::{local_player, player};
#[cfg(all(feature = "singleplayer", feature = "dev"))]
use mcrs_minecraft_engine_world::world::lifecycle::trace::ColumnTraceSink;
use mcrs_minecraft_environment::WorldClock;
use mcrs_minecraft_mesh::SECTION_SIZE;
use mcrs_minecraft_network::client::JoinRequest;

#[cfg(feature = "telemetry-tracy")]
#[global_allocator]
static ALLOC: tracing_tracy::client::ProfiledAllocator<std::alloc::System> =
    tracing_tracy::client::ProfiledAllocator::new(std::alloc::System, 8);

#[cfg(feature = "telemetry-tracy")]
fn tracy_layer(_: &mut App) -> Option<BoxedLayer> {
    Some(Box::new(tracing_tracy::TracyLayer::default()))
}

#[cfg(not(feature = "telemetry-tracy"))]
fn tracy_layer(_: &mut App) -> Option<BoxedLayer> {
    None
}

#[cfg(feature = "telemetry-tracy")]
fn frame_mark() {
    tracing_tracy::client::frame_mark();
}

#[cfg(feature = "scene")]
const SCENE_SIZE: UVec2 = UVec2::new(854, 480);

#[cfg(feature = "scene")]
fn scene_dir(knobs: &Knobs) -> Option<PathBuf> {
    knobs.scene_dir()
}

#[cfg(not(feature = "scene"))]
fn scene_dir(_: &Knobs) -> Option<PathBuf> {
    None
}

#[expect(
    clippy::too_many_lines,
    reason = "app setup reads top to bottom in the order added"
)]
pub fn run() -> AppExit {
    let utc_offset = time::UtcOffset::current_local_offset().unwrap_or_else(|error| {
        eprintln!("warning: the time zone of the system: {error}; the world list shows UTC");
        time::UtcOffset::UTC
    });
    #[cfg(target_os = "macos")]
    mcrs_minecraft_client::app_nap::decline();
    let arguments = Arguments::read();
    let world = arguments.world;
    let game_directory = game_directory();
    let knobs = knobs(game_directory.as_ref());
    knobs.validate_screen();
    let frozen_at = knobs.frozen_time();
    let resolution = knobs.resolution();
    let scene = scene_dir(&knobs);
    let offscreen = scene.is_none().then(|| knobs.offscreen()).flatten();
    let windowless = scene.is_some() || offscreen.is_some();
    let view_distance = knobs.view_distance();
    let assets = AssetPlugin::default().file_path;
    let data_pack = match mcrs_minecraft_client_jar::vanilla_data(
        &mcrs_minecraft_client_jar::ClientJar::InstalledOrDownloaded,
        None,
        &mcrs_minecraft_client_jar::Progress::default(),
    ) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("error: the vanilla data pack: {error}");
            return AppExit::error();
        }
    };

    if arguments.headless {
        return run_headless(&knobs, arguments.control, assets, data_pack);
    }
    let wgpu = WgpuSettings {
        features: WgpuFeatures::TIMESTAMP_QUERY,
        ..default()
    };
    #[cfg(not(debug_assertions))]
    let wgpu = {
        use bevy::render::settings::InstanceFlags;
        let mut wgpu = wgpu;
        #[cfg(not(target_os = "windows"))]
        wgpu.instance_flags
            .remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
        wgpu.instance_flags = (wgpu.instance_flags | InstanceFlags::DISCARD_HAL_LABELS).with_env();
        wgpu
    };
    let mut task_pool_options = bevy::app::TaskPoolOptions::default();
    task_pool_options.async_compute.max_threads = knobs.async_threads();
    task_pool_options.async_compute.percent = 1.0;
    task_pool_options.io.max_threads = config::IO_THREADS;
    let mut app = App::new();
    app.insert_resource(knobs.clone());
    app.register_asset_source(
        AssetSourceId::Default,
        asset_source(&PackRoots {
            assets: assets.clone(),
            vanilla: data_pack.clone(),
        }),
    );
    vanilla::register(&mut app);
    let defaults = DefaultPlugins
        .set(bevy::app::TaskPoolPlugin { task_pool_options })
        .set(AssetPlugin {
            file_path: assets.clone(),
            ..default()
        })
        .set(RenderPlugin {
            render_creation: wgpu.into(),
            ..default()
        })
        .set(LogPlugin {
            custom_layer: tracy_layer,
            ..default()
        })
        .set(WindowPlugin {
            primary_window: scene.is_none().then(|| Window {
                title: match &world {
                    Some(world) => format!("mcrs — {}", world.display()),
                    None => "mcrs".to_owned(),
                },
                mode: window_options::window_mode(knobs.fullscreen()),
                position: WindowPosition::Centered(MonitorSelection::Primary),
                window_level: if resolution.is_some() {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                },
                resolution: match (offscreen, resolution) {
                    (Some(size), _) => {
                        WindowResolution::new(size.x, size.y).with_scale_factor_override(1.0)
                    }
                    (None, Some((width, height))) => {
                        WindowResolution::new(width, height).with_scale_factor_override(1.0)
                    }
                    (None, None) => WindowResolution::default(),
                },
                present_mode: window_options::present_mode(knobs.vsync()),
                #[cfg(feature = "dev")]
                desired_maximum_frame_latency: knobs.frame_latency(),
                ..default()
            }),
            exit_condition: if windowless {
                ExitCondition::DontExit
            } else {
                ExitCondition::OnAllClosed
            },
            ..default()
        });
    app.add_plugins(if scene.is_some() {
        defaults
            .disable::<WinitPlugin>()
            .add(ScheduleRunnerPlugin::default())
    } else if offscreen.is_some() {
        defaults
            .disable::<WinitPlugin>()
            .add(ScheduleRunnerPlugin::run_loop(offscreen::OFFSCREEN_FRAME))
    } else {
        defaults
    })
    .add_plugins({
        let plugins = ClientPlugins(knobs.clone())
            .build()
            .add_before::<sky::SkyPlugin>(
                mcrs_minecraft_client_gui::slot_icon_plugin::SlotIconPlugin,
            )
            .add_before::<sky::SkyPlugin>(knobs.gui())
            .add_before::<sky::SkyPlugin>(mcrs_minecraft_gui_screen::GuiScreenPlugin);
        if scene.is_none() {
            plugins.add_before::<sky::SkyPlugin>(mcrs_minecraft_gui_render::GuiRenderPlugin)
        } else {
            plugins
        }
        .add(screenshot::ScreenshotPlugin)
    })
    .init_resource::<mcrs_minecraft_gui_atlas::StitchRequests>()
    .add_systems(
        First,
        mcrs_minecraft_client::show_world.run_if(
            any_match_filter::<Added<player::Player>>
                .or_else(any_component_removed::<player::Player>),
        ),
    )
    .add_systems(
        Update,
        mcrs_minecraft_client::load_gui_atlas.run_if(not(resource_exists::<
            mcrs_minecraft_gui_atlas::GuiAtlasLayout,
        >)),
    )
    .add_systems(
        Update,
        (log_registry_counts, log_seeded_resources)
            .run_if(resource_exists_and_changed::<CurrentRegistries>),
    )
    .add_systems(
        PostStartup,
        (
            log_spawned_transforms.after(TransformSystems::Propagate),
            log_monitors,
        ),
    );

    #[cfg(feature = "scene")]
    if let Some(dir) = scene {
        app.add_plugins(SceneCapturePlugin {
            dir,
            size: resolution.map_or(SCENE_SIZE, |(width, height)| UVec2::new(width, height)),
            record: knobs.scene_record(),
        });
    }

    if offscreen.is_some() {
        app.add_plugins(offscreen::OffscreenPlugin);
    }

    let username = knobs.username();
    let local_world = cfg!(feature = "singleplayer") && knobs.server().is_none();
    let join = server_address(&knobs).map(|server| JoinRequest {
        server,
        username: username.clone(),
        profile_id: None,
        view_distance,
    });
    app.add_plugins(
        ClientCorePlugins { join }
            .set(ClientRegistriesPlugin {
                defer_definitions: true,
                local_corpus: Some(DirectoryPacks::new(
                    FileAssetReader::get_base_path().join(&assets),
                    data_pack.clone(),
                )),
            })
            .set(ClientChatPlugin {
                command_history: knobs
                    .command_history()
                    .or_else(|| game_directory.as_ref().map(GameDirectory::command_history)),
            }),
    );
    #[cfg(feature = "singleplayer")]
    {
        #[cfg(feature = "dev")]
        let column_traces = {
            let traces = ColumnTraceSink::default();
            app.insert_resource(traces.clone());
            Some(traces)
        };
        #[cfg(not(feature = "dev"))]
        let column_traces = None;
        #[cfg(feature = "dev")]
        let extend_server = knobs.join_menu_server().unwrap_or(|_| {});
        #[cfg(not(feature = "dev"))]
        let extend_server: fn(&mut App) = |_| {};
        let server = mcrs_minecraft_client::local_server::LocalServerPlugin {
            asset_path: assets.clone(),
            data_pack: data_pack.clone(),
            ops_file: game_directory.as_ref().map(GameDirectory::ops_file),
            username,
            open_to_lan: knobs.open_to_lan(),
            settings: knobs.server_settings(),
            column_traces,
            extend_server,
        };
        if let Some(game_directory) = &game_directory {
            app.add_plugins(mcrs_minecraft_client::world_list::WorldListPlugin {
                saves: game_directory.saves(),
                server: server.clone(),
            });
        } else {
            app.insert_resource(WorldList::Unavailable(WorldStoreError::Io(
                std::io::ErrorKind::NotFound,
            )));
        }
        app.add_plugins(server);
    }
    app.init_resource::<mcrs_minecraft_client_world::screen::Screen>();
    app.add_plugins(game_mode_switcher::GameModeSwitcherPlugin);
    app.add_plugins(mcrs_minecraft_client_gui::hud_visibility::HudVisibilityPlugin);
    app.add_plugins(mcrs_minecraft_client_gui::crosshair::CrosshairPlugin);
    app.add_plugins(health_hud::HealthHudPlugin);
    app.add_plugins(mcrs_minecraft_client_gui::hotbar::HotbarPlugin);
    app.add_plugins(death_screen_plugin::DeathScreenPlugin);
    app.add_plugins(mcrs_minecraft_client_gui::inventory_clicks::InventoryClicksPlugin);
    if knobs.opens_inventory() {
        app.add_observer(mcrs_minecraft_client_gui::open_start_inventory::open_start_inventory);
    }
    if knobs.opens_pause() {
        app.add_systems(
            Startup,
            mcrs_minecraft_client_gui::open_start_pause::open_start_pause,
        );
    }
    if let Some(start) = knobs.start_option_screens() {
        app.insert_resource(start);
    }
    app.add_plugins((
        mcrs_minecraft_client_gui::creative_screen_plugin::CreativeScreenPlugin,
        mcrs_minecraft_client_gui::inventory_figure::InventoryFigurePlugin,
    ));
    app.add_plugins(chat_input::ChatScreenPlugin);
    app.add_plugins(mcrs_minecraft_client_gui::chat::ChatDrawPlugin);
    let preselected = world
        .as_deref()
        .filter(|_| local_world)
        .and_then(|world| preselected_world(world, game_directory.as_ref()));
    app.add_plugins((
        MenuPlugin,
        MenuScreensPlugin {
            preselected_world: preselected.clone(),
            utc_offset,
            singleplayer: cfg!(feature = "singleplayer"),
        },
    ));
    app.insert_resource(AdvanceTime(frozen_at.is_none()))
        .insert_resource(WeatherLevel::default());

    app.add_plugins(ClientTerrainPlugin(terrain_limits(MAX_VIEW_DISTANCE)));
    #[cfg(feature = "dev")]
    {
        app.add_plugins(mcrs_minecraft_client::dev::DevPlugin {
            preselected_world: preselected,
        });
    }

    #[cfg(feature = "telemetry-tracy")]
    app.add_systems(Last, frame_mark);

    if let Some((yaw, pitch)) = knobs.look_override() {
        app.insert_resource(local_player::LookOverride { yaw, pitch });
    }
    if let Some(position) = knobs.position_override() {
        app.insert_resource(local_player::PositionOverride(position));
    }
    #[cfg(feature = "dev")]
    mcrs_minecraft_client::dev::script_flight(&mut app);
    let control = arguments.control.as_deref();
    if !add_control(&mut app, control) {
        return AppExit::error();
    }
    #[cfg(all(feature = "control", unix))]
    if control.is_some() {
        app.add_plugins(mcrs_minecraft_client::control::ControlStatePlugin);
    }

    app.run()
}

fn run_headless(
    knobs: &Knobs,
    control: Option<String>,
    assets: String,
    data_pack: PathBuf,
) -> AppExit {
    let Some(server) = server_address(knobs) else {
        eprintln!("--headless needs MCRS_SERVER=<host>:<port>");
        return AppExit::error();
    };
    let mut app = App::new();
    app.add_plugins(HeadlessClientPlugin {
        packs: PackRoots {
            assets,
            vanilla: data_pack,
        },
        join: JoinRequest {
            server,
            username: knobs.username(),
            profile_id: None,
            view_distance: knobs.view_distance(),
        },
    });
    if !add_control(&mut app, control.as_deref()) {
        return AppExit::error();
    }
    app.run()
}

fn add_control(app: &mut App, address: Option<&str>) -> bool {
    let Some(address) = address else {
        return true;
    };
    #[cfg(all(feature = "control", unix))]
    match mcrs_minecraft_client_control::Control::bind(address) {
        Ok(control) => {
            app.insert_resource(control)
                .add_plugins(mcrs_minecraft_client_control::ControlPlugin);
            true
        }
        Err(error) => {
            eprintln!("--control {address}: {error}");
            false
        }
    }
    #[cfg(not(all(feature = "control", unix)))]
    {
        let _ = app;
        eprintln!("--control {address}: this client is built without the feature control");
        false
    }
}

#[derive(Default)]
struct Arguments {
    world: Option<PathBuf>,
    control: Option<String>,
    headless: bool,
}

impl Arguments {
    fn read() -> Self {
        let mut arguments = Self::default();
        let mut words = std::env::args_os().skip(1);
        while let Some(word) = words.next() {
            match word.to_str() {
                Some("--headless") => arguments.headless = true,
                Some("--control") => {
                    let Some(address) = words.next().and_then(|word| word.into_string().ok())
                    else {
                        eprintln!("--control needs a socket path");
                        std::process::exit(1);
                    };
                    arguments.control = Some(address);
                }
                _ => arguments.world = Some(world_folder(PathBuf::from(word))),
            }
        }
        arguments
    }
}

fn log_monitors(monitors: Query<(&Monitor, Has<PrimaryMonitor>)>) {
    for (monitor, primary) in &monitors {
        info!(
            name = monitor.name.as_deref().unwrap_or("?"),
            width = monitor.physical_width,
            height = monitor.physical_height,
            hz = monitor.refresh_rate_millihertz.map(|hz| hz as f32 / 1000.0),
            scale = monitor.scale_factor,
            primary,
            "monitor"
        );
    }
}

fn terrain_limits(view_distance: u8) -> TerrainLimits {
    TerrainLimits {
        arena_scale: 4,
        groups: 1 << 23,
        sections: 1 << 19,
        tint_span: (2 * (u32::from(view_distance) + 2) + 1) * SECTION_SIZE as u32,
    }
}

fn server_address(knobs: &Knobs) -> Option<SocketAddr> {
    let address = knobs.server()?;
    match address.to_socket_addrs().map(|mut a| a.next()) {
        Ok(Some(address)) => Some(address),
        Ok(None) | Err(_) => {
            eprintln!("MCRS_SERVER={address}: expected <host>:<port>");
            std::process::exit(1);
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the client binary reads its settings from the environment"
)]
fn knobs(game_directory: Option<&GameDirectory>) -> Knobs {
    let variables = std::env::vars_os().filter_map(|(name, value)| {
        let name = name.into_string().ok()?;
        #[cfg(windows)]
        let name = name.to_ascii_uppercase();
        Some((
            name.strip_prefix("MCRS_")?.to_owned(),
            value.into_string().ok()?,
        ))
    });
    Knobs::new(
        variables,
        std::env::var("MTL_HUD_ENCODER_TIMING_ENABLED").is_ok_and(|on| on != "0"),
        game_directory.map(GameDirectory::options_file),
    )
}

#[expect(
    clippy::disallowed_methods,
    reason = "the client binary reads its settings from the environment"
)]
fn game_directory() -> Option<GameDirectory> {
    let directory = GameDirectory::pick(Platform::current(), |name| std::env::var_os(name));
    if directory.is_none() {
        eprintln!(
            "no game directory: set MCRS_GAME_DIR; the options and the command history are not kept"
        );
    }
    directory
}

fn preselected_world(world: &Path, game_directory: Option<&GameDirectory>) -> Option<String> {
    let world = std::fs::canonicalize(world).ok()?;
    let saves = game_directory.and_then(|directory| std::fs::canonicalize(directory.saves()).ok());
    if saves.is_none_or(|saves| world.parent() != Some(saves.as_path())) {
        warn!(world = %world.display(), "the world folder is not in the saves folder, no world is preselected");
        return None;
    }
    world
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

fn world_folder(path: PathBuf) -> PathBuf {
    if !path.is_dir() {
        eprintln!("not a world folder: {}", path.display());
        std::process::exit(1);
    }
    path
}

fn log_registry_counts(registries: Res<CurrentRegistries>) {
    fn count<V: mcrs_minecraft_resource::RegistryValue + Send + Sync + 'static>(
        registries: &CurrentRegistries,
    ) -> usize {
        registries
            .registry::<V>()
            .map_or(0, |registry| registry.len())
    }
    info!(
        dimension_types = count::<DimensionTypeFile>(&registries),
        biomes = count::<BiomeFile>(&registries),
        timelines = count::<mcrs_minecraft_environment::Timeline>(&registries),
        world_clocks = count::<WorldClock>(&registries),
        "registry assets loaded"
    );
}

fn log_spawned_transforms(
    player: Single<(&Transform, &PhysicsTransform), With<player::Player>>,
    camera: Single<&GlobalTransform, With<mcrs_minecraft_client::camera::PlayerCamera>>,
) {
    let (transform, physics) = player.into_inner();
    info!(
        player_translation = ?transform.translation,
        camera_world_translation = ?camera.translation(),
        yaw = physics.rotation.yaw(),
        pitch = physics.rotation.pitch(),
        "spawned player"
    );
}

fn log_seeded_resources(
    clocks: Res<WorldClocks>,
    registries: Res<CurrentRegistries>,
    advance_time: Res<AdvanceTime>,
    weather: Res<WeatherLevel>,
) {
    let names = registries.registry::<WorldClock>();
    info!(
        clocks = ?clocks
            .iter()
            .map(|(id, state)| {
                let name = names.and_then(|names| {
                    names.name(Id::checked(id.number(), names.len())?)
                });
                (name.map(ToString::to_string), state.total_ticks)
            })
            .collect::<Vec<_>>(),
        advance_time = advance_time.0,
        rain = weather.rain,
        thunder = weather.thunder,
        "seeded resources from save"
    );
}
