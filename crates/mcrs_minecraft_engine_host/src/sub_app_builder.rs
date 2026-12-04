use bevy_app::{App, FixedPreUpdate, FixedUpdate, Last, PluginsState, SubApp};
use bevy_asset::AssetPlugin;
use bevy_ecs::entity::Entity;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::system::Res;
use bevy_ecs::world::World;
use mcrs_engine_cell::{BoxPartition, CellIndex, Placement};
use mcrs_engine_store::MemoryDisk;
use tracing::{error, warn};

use crate::assign_global_entity_id::assign_global_entity_id;
use crate::cell_mail::CellMailPlugin;
use crate::chunk_record_compression::ChunkRecordCompression;
use crate::command_handoff::CommandHandoff;
use crate::dim::DimSubAppHandle;
use crate::dim_cells::{ColumnDisk, DimCells};
use crate::dim_mail::DimMail;
use crate::dim_tick::{DimInbox, drain_dim_inbox, inbox_holds_messages};
use crate::entity_id_ranges::EntityIdRanges;
use crate::player_roster::{ForeignPlayers, OwnPlayers, report_own_players};
use crate::synchronous_chunk_writes::SynchronousChunkWrites;
use crate::to_muxer::DimOpened;
use mcrs_minecraft_engine_player::{DepartureRequests, OrderedPlayer};
use mcrs_minecraft_engine_shared::{
    DimInboxDrain, InboundPlayerSpawn, OutboundPlayerPacket, RunningDimension, RunningDimensions,
};
use mcrs_minecraft_engine_world::block_update::{BlockPlaced, BlockSetRequest};
use mcrs_minecraft_engine_world::entity_ids::CellEntityIds;

use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_dimension_environment::dimension_type::DimensionTypeFile;
use mcrs_minecraft_dimension_environment::environment::DimensionEnvironment;
use mcrs_minecraft_engine_block::{
    BlockBreakPlugin, BlockSimulationConfig, DimensionBlockRules, RandomTickSpeed,
};
use mcrs_minecraft_engine_columns::{
    BlockHeightmapPredicates, ColumnStorePlugin, DimHeightmapPlugin,
};
use mcrs_minecraft_engine_player::MinecraftEntityPlugin;
use mcrs_minecraft_engine_player::PlayerTrackerPlugin;
use mcrs_minecraft_engine_world::owned_columns::{OwnedColumns, region_partition};
use mcrs_minecraft_engine_world::server_loop::run_schedules_on_one_thread;
use mcrs_minecraft_engine_world::tick::TickSet;
use mcrs_minecraft_engine_world::world::dimension::{
    DimensionTypeConfig, DimensionTypeId, HasSkyLight, HasWeather,
};
use mcrs_minecraft_engine_world::world::dimension_builders::{
    DimensionBuild, DimensionBuilders, DimensionHostBuilder,
};
use mcrs_minecraft_engine_world::world::dimension_bundle::DimensionBundle;
use mcrs_minecraft_engine_world::world::dimension_plugin::DimensionPlugin;
use mcrs_minecraft_engine_world::world::lifecycle::trace::{ColumnTraceLog, ColumnTraceSink};
use mcrs_minecraft_engine_world::world::storage::column::ColumnLifecycleSet;
use mcrs_minecraft_engine_world::world::sub_app::{
    DimSpawnQueue, DimSpawnRequest, DimensionPlugins,
};
use mcrs_minecraft_engine_world::world::world_save::WorldSave;
use mcrs_minecraft_engine_world::world_cells::WorldCells;
use mcrs_minecraft_engine_world::world_placement::WorldPlacement;
use mcrs_minecraft_region_disk::{RegionDisk, quarantine_dir, region_dir};
use mcrs_minecraft_registries::CurrentRegistries;

fn spawn_dim_subapp(app: &mut App, request: &DimSpawnRequest) -> Result<Entity, DimSpawnError> {
    let unknown = || UnknownDimensionType {
        dimension: request.dimension.as_str().to_owned(),
        dimension_type: request.dimension_type.number(),
    };
    let (type_config, has_sky, has_weather) = {
        let file = app
            .world()
            .get_resource::<CurrentRegistries>()
            .and_then(|registries| registries.registry::<DimensionTypeFile>())
            .and_then(|types| {
                let id = mcrs_minecraft_resource::Id::checked(
                    request.dimension_type.number(),
                    types.len(),
                )?;
                types.get(id)
            })
            .ok_or_else(unknown)?;
        let (dimension_type, environment) = file.split();
        (
            DimensionTypeConfig::new(dimension_type.min_y, dimension_type.height),
            dimension_type.has_skylight,
            DimensionEnvironment::of(&request.dimension, &dimension_type, &environment)
                .can_have_weather,
        )
    };

    let roots = app
        .world()
        .get_resource::<mcrs_minecraft_assets::packs::PackRoots>()
        .cloned()
        .ok_or(DimSpawnError::NoPackRoots)?;
    let layering = app
        .world()
        .get_resource::<mcrs_minecraft_assets::packs::PackLayering>()
        .cloned()
        .ok_or(DimSpawnError::NoPackRoots)?;

    let disk = column_disk(app.world(), request)?;

    let label_entity = app
        .world_mut()
        .spawn((
            DimSubAppHandle,
            request.dimension.clone(),
            DimensionTypeId(request.dimension_type),
        ))
        .id();

    app.world_mut()
        .write_message(DimOpened { dim: label_entity });
    app.world_mut()
        .get_resource_or_init::<RunningDimensions>()
        .insert(RunningDimension {
            label: label_entity,
            key: request.dimension.clone(),
            dimension_type: request.dimension_type,
        });

    let traces_columns = app.world().contains_resource::<ColumnTraceSink>();
    let cells = app
        .world()
        .get_resource::<WorldCells>()
        .copied()
        .unwrap_or_default();
    let partition = region_partition(cells.cells);
    if cells.cells.get() > 1 {
        app.world_mut()
            .get_resource_or_init::<DimCells>()
            .divide(label_entity, partition);
    }
    let cell = CellContext {
        type_config,
        has_sky,
        has_weather,
        roots,
        layering,
        label_entity,
        traces_columns,
        cells,
        partition,
    };
    for index in (0..partition.cells().get()).map(CellIndex) {
        let sub_app = build_cell_sub_app(app, request, &cell, index);
        land_cell_sub_app(app, request, &cell, index, sub_app);
    }
    if let Some(mut cells) = app.world_mut().get_resource_mut::<DimCells>() {
        cells.set_disk(label_entity, disk);
    }
    Ok(label_entity)
}

struct CellContext {
    type_config: DimensionTypeConfig,
    has_sky: bool,
    has_weather: bool,
    roots: mcrs_minecraft_assets::packs::PackRoots,
    layering: mcrs_minecraft_assets::packs::PackLayering,
    label_entity: Entity,
    traces_columns: bool,
    cells: WorldCells,
    partition: BoxPartition,
}

fn build_cell_sub_app(
    app: &mut App,
    request: &DimSpawnRequest,
    cell: &CellContext,
    index: CellIndex,
) -> SubApp {
    let &CellContext {
        type_config,
        has_sky,
        label_entity,
        traces_columns,
        cells,
        partition,
        ..
    } = cell;
    let roots = &cell.roots;
    let layering = &cell.layering;
    let mut sub_app = SubApp::new();
    mcrs_minecraft_engine_registries::extract_registries(app.world(), sub_app.world_mut());

    sub_app.init_resource::<DimInbox>();
    let owned = (cells.cells.get() > 1).then(|| OwnedColumns::new(partition, index));
    if let Some(owned) = owned {
        sub_app.add_plugins(CellMailPlugin { owned });
    }

    register_cell_messages(&mut sub_app);

    sub_app.init_resource::<mcrs_minecraft_engine_world::session::DimPlayerIndex>();
    let mut entity_ids = CellEntityIds::default();
    match app
        .world_mut()
        .get_resource_or_init::<EntityIdRanges>()
        .grant()
    {
        Some(range) => entity_ids.add(range),
        None => error!("no global entity ids remain for a new dimension"),
    }
    sub_app.insert_resource(entity_ids);
    sub_app.add_observer(assign_global_entity_id);
    if traces_columns {
        sub_app.init_resource::<ColumnTraceLog>();
    }
    sub_app.insert_resource(mcrs_minecraft_engine_world::world::sub_app::DimensionLabel(
        label_entity,
    ));

    add_inbox_systems(&mut sub_app);
    sub_app.add_plugins(DimensionPlugin);
    sub_app.init_resource::<bevy_ecs::reflect::AppTypeRegistry>();
    sub_app
        .world_mut()
        .get_resource_or_init::<bevy_asset::io::AssetSourceBuilders>()
        .insert(
            bevy_asset::io::AssetSourceId::Default,
            mcrs_minecraft_assets::packs::layered_file_source(roots, layering),
        );
    sub_app.add_plugins(AssetPlugin {
        watch_for_changes_override: Some(false),
        file_path: roots.assets.clone(),
        ..AssetPlugin::default()
    });
    sub_app.add_plugins(PlayerTrackerPlugin);
    let config = app
        .world()
        .get_resource::<BlockSimulationConfig>()
        .copied()
        .unwrap_or_default();
    sub_app.insert_resource(config);
    let rules = app
        .world()
        .get_resource::<DimensionBlockRules>()
        .copied()
        .unwrap_or_default();
    (rules.0)(&mut sub_app);
    sub_app.add_plugins((BlockBreakPlugin, MinecraftEntityPlugin));
    sub_app.add_plugins(DimHeightmapPlugin);
    sub_app.add_plugins(ColumnStorePlugin::new(owned));

    copy_host_resources(app.world(), &mut sub_app);

    let build = DimensionBuild {
        dimension: &request.dimension,
        type_config,
        has_sky_light: has_sky,
    };
    if let Some(builders) = app.world().get_resource::<DimensionBuilders>() {
        builders.build(app.world(), &build, &mut sub_app);
    }
    if index == CellIndex(0) {
        let hosts: Vec<DimensionHostBuilder> = app
            .world()
            .get_resource::<DimensionBuilders>()
            .map(|builders| builders.hosts().to_vec())
            .unwrap_or_default();
        for host in hosts {
            host(app.world_mut(), label_entity, &build, sub_app.world());
        }
    }
    if let Some(plugins) = app.world().get_resource::<DimensionPlugins>() {
        plugins.build(&request.dimension, &mut sub_app);
    }

    sub_app
}

fn land_cell_sub_app(
    app: &mut App,
    request: &DimSpawnRequest,
    cell: &CellContext,
    index: CellIndex,
    mut sub_app: SubApp,
) {
    let &CellContext {
        type_config,
        has_sky,
        has_weather,
        label_entity,
        ..
    } = cell;
    let dim_entity = sub_app
        .world_mut()
        .spawn((
            DimensionBundle::new(request.dimension.clone(), type_config),
            DimensionTypeId(request.dimension_type),
        ))
        .id();
    if has_sky {
        sub_app
            .world_mut()
            .entity_mut(dim_entity)
            .insert(HasSkyLight);
    }
    if has_weather {
        sub_app
            .world_mut()
            .entity_mut(dim_entity)
            .insert(HasWeather);
    }

    let waiting = std::time::Instant::now();
    let mut warned = false;
    while sub_app.plugins_state() == PluginsState::Adding {
        bevy_tasks::tick_global_task_pools_on_main_thread();
        std::thread::yield_now();
        if !warned && waiting.elapsed() > std::time::Duration::from_secs(10) {
            warn!(
                dim = request.dimension.as_str(),
                "a plugin of this dimension is not ready after 10 s; the server waits for it"
            );
            warned = true;
        }
    }
    sub_app.finish();
    sub_app.cleanup();
    let placement = app.world().get_resource::<WorldPlacement>().copied();
    if placement == Some(WorldPlacement(Placement::Inline)) {
        run_schedules_on_one_thread(sub_app.world_mut());
    }
    app.world_mut().get_resource_or_init::<DimCells>().add(
        label_entity,
        index,
        sub_app,
        placement.map_or(Placement::Inline, |placement| placement.0),
    );
}

fn register_cell_messages(sub_app: &mut SubApp) {
    sub_app.add_message::<OutboundPlayerPacket>();
    sub_app.add_message::<InboundPlayerSpawn>();
    sub_app.add_message::<mcrs_minecraft_engine_shared::InboundPlayerDespawn>();
    sub_app.add_message::<mcrs_minecraft_engine_shared::OutboundPlayerReleased>();
    sub_app.add_message::<mcrs_minecraft_engine_shared::InboundPlayerPacket>();
    sub_app.add_message::<mcrs_minecraft_engine_shared::OutboundPlayerAttached>();
    sub_app.add_message::<mcrs_minecraft_engine_player::PlayerTransfer>();
    sub_app.add_message::<mcrs_minecraft_engine_world::entity::player::ChangeDimensionRequest>();
    sub_app.add_message::<OrderedPlayer>();
    sub_app.add_message::<CommandHandoff>();
    sub_app.init_resource::<DimMail>();
    sub_app.init_resource::<DepartureRequests>();
    sub_app.init_resource::<ForeignPlayers>();
    sub_app.init_resource::<OwnPlayers>();
    sub_app.add_systems(Last, report_own_players);
    sub_app.add_message::<BlockSetRequest>();
    sub_app.add_message::<BlockPlaced>();
}

fn add_inbox_systems(sub_app: &mut SubApp) {
    sub_app.configure_sets(
        FixedPreUpdate,
        (
            DimInboxDrain::Before,
            DimInboxDrain::Drain,
            DimInboxDrain::After,
        )
            .chain(),
    );
    sub_app.add_systems(
        FixedPreUpdate,
        drain_dim_inbox
            .run_if(inbox_holds_messages)
            .in_set(DimInboxDrain::Drain),
    );
    sub_app.add_systems(
        FixedUpdate,
        mcrs_minecraft_engine_columns::prime_column_heightmaps
            .run_if(heightmaps_pending)
            .in_set(TickSet::Project)
            .after(ColumnLifecycleSet)
            .before(mcrs_minecraft_engine_columns::ColumnStreamSet),
    );
}

fn heightmaps_pending(
    pending: Res<mcrs_minecraft_engine_columns::PendingColumnHeightmaps>,
) -> bool {
    !pending.0.is_empty()
}

#[derive(Debug, thiserror::Error)]
#[error(
    "dimension {dimension} names dimension type {dimension_type}, which the loaded registry does not hold"
)]
pub struct UnknownDimensionType {
    pub dimension: String,
    pub dimension_type: u16,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DimSpawnError {
    #[error(transparent)]
    UnknownDimensionType(#[from] UnknownDimensionType),
    #[error("the host registered no pack roots for a dimension's assets to read")]
    NoPackRoots,
    #[error("the world has a save but no block table for its region files")]
    NoBlocks,
    #[error("the dimension key leaves the world save")]
    DimensionOutsideSave,
}

fn copy_host_resources(host: &World, sub_app: &mut SubApp) {
    let default_op_level = host
        .get_resource::<mcrs_minecraft_engine_shared::DefaultOpLevel>()
        .copied()
        .unwrap_or_default();
    sub_app.insert_resource(default_op_level);
    let default_game_mode = host
        .get_resource::<mcrs_minecraft_engine_shared::DefaultGameMode>()
        .copied()
        .unwrap_or_default();
    sub_app.insert_resource(default_game_mode);
    if let Some(predicates) = host.get_resource::<BlockHeightmapPredicates>() {
        sub_app.insert_resource(predicates.clone());
    }
    if let Some(save) = host.get_resource::<WorldSave>() {
        sub_app.insert_resource(save.clone());
    }
    if let Some(spawn) = host.get_resource::<mcrs_minecraft_engine_shared::SpawnOverride>() {
        sub_app.insert_resource(*spawn);
    }
    if let Some(spawn) = host.get_resource::<mcrs_minecraft_engine_shared::SavedSpawn>() {
        sub_app.insert_resource(spawn.clone());
    }
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_environment::WorldClocks>()
            .cloned()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_engine_shared::GameTime>()
            .copied()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_engine_shared::OpList>()
            .cloned()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_engine_shared::Whitelist>()
            .cloned()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_engine_shared::BanList>()
            .cloned()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<RunningDimensions>()
            .cloned()
            .unwrap_or_default(),
    );
    sub_app.insert_resource(
        host.get_resource::<mcrs_minecraft_engine_world::game_rules::GameRules>()
            .cloned()
            .unwrap_or_default(),
    );
    if let Some(pace) = host.get_resource::<mcrs_minecraft_engine_world::tick_pace::TickPace>() {
        sub_app.insert_resource(pace.clone());
    }
    sub_app.insert_resource(
        host.get_resource::<RandomTickSpeed>()
            .copied()
            .unwrap_or_default(),
    );
    if let Some(seed) = host.get_resource::<mcrs_minecraft_engine_world::world_seed::WorldSeed>() {
        sub_app.insert_resource(*seed);
    }
}

fn column_disk(world: &World, request: &DimSpawnRequest) -> Result<ColumnDisk, DimSpawnError> {
    let Some(save) = world.get_resource::<WorldSave>() else {
        return Ok(ColumnDisk::Memory(MemoryDisk::new()));
    };
    let blocks = world
        .get_resource::<Blocks>()
        .ok_or(DimSpawnError::NoBlocks)?;
    let registries =
        world
            .get_resource::<CurrentRegistries>()
            .ok_or_else(|| UnknownDimensionType {
                dimension: request.dimension.as_str().to_owned(),
                dimension_type: request.dimension_type.number(),
            })?;
    let dir = region_dir(&save.0, &request.dimension).ok_or(DimSpawnError::DimensionOutsideSave)?;
    let sync = world
        .get_resource::<SynchronousChunkWrites>()
        .copied()
        .unwrap_or_default();
    let compression = world
        .get_resource::<ChunkRecordCompression>()
        .copied()
        .unwrap_or_default();
    let mut disk = RegionDisk::new(dir, blocks.clone(), (**registries).clone())
        .with_synchronous_writes(sync.0)
        .with_record_compression(compression.0);
    if let Some(quarantine) = quarantine_dir(&save.0, &request.dimension) {
        disk = disk.with_quarantine(quarantine);
    }
    Ok(ColumnDisk::Region(Box::new(disk)))
}

pub fn drain_dim_spawn_queue(app: &mut App) {
    let Some(mut queue) = app.world_mut().get_resource_mut::<DimSpawnQueue>() else {
        return;
    };
    let requests: Vec<DimSpawnRequest> = std::mem::take(&mut queue.0);
    if requests.is_empty() {
        return;
    }
    for request in requests {
        if let Err(error) = spawn_dim_subapp(app, &request) {
            error!(%error, "a dimension was not spawned");
        }
    }
}
