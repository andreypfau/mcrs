use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::AsyncComputeTaskPool;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_client_world::camera_section_ready::CameraSectionReady;
use mcrs_minecraft_client_world::client_terrain_set::ClientTerrainSet;
use mcrs_minecraft_client_world::column_change::ColumnChange;
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_registries::CurrentRegistries;
use mcrs_voxel::ColumnPos;

use crate::block_catalog::BlockCatalog;
use crate::block_catalog::bake_catalog;
use crate::cave::{self, CaveCull};
use crate::column_tints::ColumnTints;
use crate::loader::Loader;
use crate::section_drawn::SectionDrawn;
use crate::stream_focus::StreamFocus;
use crate::tint::{self, BiomeTints};
use crate::vanilla::VanillaAssets;
use mcrs_minecraft_client_world::joined_game::CurrentDimension;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::registries::SessionSet;
use mcrs_minecraft_client_world::session::session_boundary;
use mcrs_minecraft_dimension::CardinalLight;
use mcrs_minecraft_dimension_environment::dimension_type::DimensionTypeFile;
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_mesh::smooth_light::SmoothLight;
use mcrs_minecraft_render::{Budget, TerrainShade, Uploads};
use mcrs_minecraft_resource::Id;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LightOptions {
    pub smooth_light: SmoothLight,
}

#[derive(Resource, Clone, Copy)]
pub struct MeshPacing {
    pub per_frame: usize,
    pub in_flight: usize,
}

#[derive(Resource, Clone, Copy)]
struct UploadBacklog {
    limit: usize,
}

const BACKLOG_FRAMES: usize = 4;

pub struct StreamPlugin {
    budget: Arc<Budget>,
    uploads: Uploads,
    pacing: MeshPacing,
}

impl StreamPlugin {
    pub fn new(budget: Arc<Budget>, uploads: Uploads, pacing: MeshPacing) -> Self {
        Self {
            budget,
            uploads,
            pacing,
        }
    }
}

impl Plugin for StreamPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Loader::new(&self.budget))
            .init_resource::<StreamFocus>()
            .add_message::<SectionDrawn>()
            .insert_resource(BlockCatalog::new())
            .insert_resource(ColumnTints::new(self.budget.tint_size))
            .insert_resource(self.uploads.clone())
            .insert_resource(self.pacing)
            .insert_resource(UploadBacklog {
                limit: self.budget.upload.saturating_mul(BACKLOG_FRAMES),
            })
            .init_resource::<LightOptions>()
            .init_resource::<TerrainShade>()
            .init_resource::<CameraSectionReady>()
            .add_systems(
                Update,
                apply_dimension_shade
                    .before(ClientTerrainSet::Build)
                    .run_if(resource_exists::<CurrentRegistries>),
            )
            .add_systems(
                Update,
                (
                    follow_camera,
                    remesh_on_light_options,
                    bake_catalog.run_if(in_state(VanillaAssets::Ready)),
                    tint_columns,
                    place_meshes,
                    project_camera_section_ready,
                    flush_streams,
                    admit_meshing,
                )
                    .chain()
                    .in_set(ClientTerrainSet::Build)
                    .run_if(can_stream),
            )
            .add_systems(
                PostUpdate,
                cave::record_drawn_sections
                    .before(cave::cave_cull)
                    .run_if(resource_exists::<CaveCull>),
            )
            .add_systems(
                Update,
                clear_biome_tints
                    .in_set(SessionSet::Clear)
                    .run_if(session_boundary),
            )
            .add_systems(
                Update,
                derive_biome_tints
                    .in_set(SessionSet::Derive)
                    .after(bake_catalog)
                    .before(tint_columns)
                    .run_if(resource_exists::<CurrentRegistries>),
            )
            .add_systems(
                Update,
                adopt_columns
                    .in_set(ClientTerrainSet::Build)
                    .after(remesh_on_light_options)
                    .before(bake_catalog)
                    .run_if(resource_exists::<Blocks>)
                    .run_if(resource_exists::<ColumnStore>),
            );
    }
}

pub(crate) fn can_stream(
    store: Option<Res<ColumnStore>>,
    blocks: Option<Res<Blocks>>,
    cameras: Query<(), With<Camera3d>>,
) -> bool {
    store.is_some() && blocks.is_some() && cameras.single().is_ok()
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "the queue buckets are allocated once, and the eviction heap is rebuilt only when the camera enters another section"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(1))]
fn follow_camera(
    mut loader: ResMut<Loader>,
    mut focus: ResMut<StreamFocus>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
) {
    let next = refocus(&mut loader, *focus, camera.translation());
    focus.set_if_neq(next);
}

pub(crate) fn refocus(loader: &mut Loader, mut focus: StreamFocus, eye: Vec3) -> StreamFocus {
    if focus.look_from(eye) {
        loader.rebuild_blended();
    }
    loader.reanchor(eye, &focus);
    focus
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only on a frame with column changes, and the early return skips the other frames"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(1))]
fn adopt_columns(
    mut changes: MessageReader<ColumnChange>,
    mut loader: ResMut<Loader>,
    mut catalog: ResMut<BlockCatalog>,
    mut tints: ResMut<ColumnTints>,
    mut drawn: ResMut<Messages<SectionDrawn>>,
    focus: Res<StreamFocus>,
    store: Res<ColumnStore>,
    definitions: Res<Blocks>,
) {
    if changes.is_empty() {
        return;
    }
    let _adopting = info_span!("stream adopt").entered();
    catalog.cover(&definitions);
    loader.adopt(
        changes.read(),
        &store,
        &mut catalog,
        &mut tints,
        &focus,
        &mut drawn,
    );
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "the tints are derived only after the registries change"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(14))]
fn derive_biome_tints(
    registries: Res<CurrentRegistries>,
    catalog: Res<BlockCatalog>,
    mut due: Local<bool>,
    mut commands: Commands,
) {
    *due |= registries.is_changed();
    if !*due {
        return;
    }
    let Some(pack) = catalog.pack() else {
        return;
    };
    *due = false;
    match tint::derive_tints(pack, &registries) {
        Some((tints, failures)) => {
            for failure in &failures {
                warn!("no tint for {failure}");
            }
            commands.insert_resource(tints);
        }
        None => {
            error!("the session registries hold no biomes to tint columns by");
            commands.remove_resource::<BiomeTints>();
        }
    }
}

fn clear_biome_tints(mut commands: Commands, mut tints: ResMut<ColumnTints>) {
    commands.remove_resource::<BiomeTints>();
    tints.clear();
}

fn tint_columns(
    mut tints: ResMut<ColumnTints>,
    palette: Option<Res<BiomeTints>>,
    uploads: Res<Uploads>,
    store: Res<ColumnStore>,
) {
    tints.upload_ready(&uploads);
    let Some(palette) = palette.filter(|palette| !palette.is_empty()) else {
        return;
    };
    let palette = BiomeTints::clone(&palette);
    tints.start_tinting(&palette, &store);
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only when meshes land or sections go stale, and the geometry moves into the upload queue"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(6))]
fn place_meshes(
    mut loader: ResMut<Loader>,
    mut drawn: ResMut<Messages<SectionDrawn>>,
    focus: Res<StreamFocus>,
    store: Res<ColumnStore>,
) {
    let _placing = info_span!("stream place").entered();
    loader.place_ready(&store, &focus, &mut drawn);
}

fn project_camera_section_ready(
    loader: Res<Loader>,
    focus: Res<StreamFocus>,
    store: Res<ColumnStore>,
    modes: Query<&PlayerGameMode, With<Player>>,
    mut ready: ResMut<CameraSectionReady>,
) {
    let spectator = modes.iter().any(|mode| mode.0 == GameMode::Spectator);
    ready.set_if_neq(CameraSectionReady(
        spectator || loader.camera_section_drawable(&store, &focus),
    ));
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only when the geometry is dirty, and the runs move into the upload queue of the render world"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(9))]
pub(crate) fn flush_streams(
    mut loader: ResMut<Loader>,
    focus: Res<StreamFocus>,
    uploads: Res<Uploads>,
) {
    let _flushing = info_span!("stream flush").entered();
    loader.flush_to(&uploads, &focus);
}

fn apply_dimension_shade(
    current: Single<&CurrentDimension, Changed<CurrentDimension>>,
    registries: Res<CurrentRegistries>,
    mut shade: ResMut<TerrainShade>,
) {
    let Some(dimension_types) = registries.registry::<DimensionTypeFile>() else {
        return;
    };
    let table = Id::checked(current.dimension_type.number(), dimension_types.len())
        .and_then(|id| dimension_types.get(id))
        .map_or(CardinalLight::Default, |file| file.cardinal_light);
    shade.set_if_neq(TerrainShade(table));
}

fn remesh_on_light_options(
    options: Res<LightOptions>,
    shade: Res<TerrainShade>,
    mut loader: ResMut<Loader>,
) {
    let options_changed = options.is_changed() && !options.is_added();
    let shade_changed = shade.is_changed() && !shade.is_added();
    if !options_changed && !shade_changed {
        return;
    }
    loader.mark_all_stale();
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only while sections wait to mesh, within the per-frame mesh budget"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(3))]
fn admit_meshing(
    mut loader: ResMut<Loader>,
    catalog: Res<BlockCatalog>,
    store: Res<ColumnStore>,
    pacing: Res<MeshPacing>,
    options: Res<LightOptions>,
    shade: Res<TerrainShade>,
    focus: Res<StreamFocus>,
    uploads: Option<Res<Uploads>>,
    backlog: Res<UploadBacklog>,
) {
    if !catalog.caught_up() {
        return;
    }
    if uploads.is_some_and(|uploads| uploads.waiting_bytes() > backlog.limit) {
        return;
    }
    let _admitting = info_span!("stream admit").entered();
    let loader = &mut *loader;
    let pool = AsyncComputeTaskPool::get();
    let room = loader.meshing_room(pacing.in_flight);
    let wanted = loader.take_wanted(room.min(pacing.per_frame), &store, &focus);
    for (taken, &at) in wanted.iter().enumerate() {
        let Some(slot) = loader.take_slot() else {
            for &back in &wanted[taken..] {
                loader.enqueue(back, &focus);
            }
            break;
        };
        let world = store.around(ColumnPos::new(at[0], at[2]));
        let blocks = catalog.shared_blocks();
        let smooth_light = options.smooth_light;
        let shade = shade.0;
        loader.start_meshing(at, slot, |mut scratch| {
            pool.spawn(async move {
                let mesh = mcrs_minecraft_mesh::mesh_section(
                    &world,
                    &blocks,
                    at,
                    slot,
                    smooth_light,
                    shade,
                    &mut scratch,
                );
                (mesh, scratch)
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_minecraft_biome_file::BiomeFile;
    use mcrs_minecraft_client_world::registries::LastConfiguration;
    use mcrs_minecraft_game_registries::registry_load::{sent_by, test_registries};
    use mcrs_minecraft_model::resource_set::ResourceSet;
    use mcrs_minecraft_registries::Received;

    fn session(edit: impl FnOnce(&mut Received)) -> CurrentRegistries {
        let mut configuration = LastConfiguration {
            received: sent_by(test_registries(), false),
            vanilla_known: false,
        };
        edit(&mut configuration.received);
        let (registries, _) =
            mcrs_minecraft_client_world::registries::load_registries(&configuration, None)
                .unwrap_or_else(|error| panic!("{error}"));
        CurrentRegistries::new(registries)
    }

    #[test]
    fn entering_configuration_drops_the_tint_table() {
        use mcrs_minecraft_network::ConnectionState;

        let mut app = App::new();
        app.add_message::<mcrs_minecraft_network::client::ConnectionEnded>()
            .add_systems(Update, clear_biome_tints.run_if(session_boundary));
        app.insert_resource(BiomeTints::default())
            .insert_resource(ColumnTints::new([512; 2]));
        let connection = app.world_mut().spawn(ConnectionState::Game).id();
        app.update();
        assert!(app.world().get_resource::<BiomeTints>().is_some());

        app.world_mut()
            .resource_mut::<ColumnTints>()
            .owe(ColumnPos::new(0, 0));
        app.world_mut()
            .entity_mut(connection)
            .insert(ConnectionState::Configuration);
        app.update();
        assert!(
            app.world().get_resource::<BiomeTints>().is_none(),
            "a new registry set renumbers the biomes the table is indexed by"
        );
        assert!(
            app.world().resource::<ColumnTints>().idle(),
            "a column queued in the previous world is not tinted with the next palette"
        );
    }

    mod jar {
        use super::*;
        use mcrs_minecraft_resource::ResourceLocationBuf;

        #[test]
        fn the_tint_table_follows_the_session_biomes() {
            let mut app = App::new();
            app.insert_resource(BlockCatalog::new());
            app.add_systems(
                Update,
                derive_biome_tints.run_if(resource_exists::<CurrentRegistries>),
            );
            app.update();
            assert!(app.world().get_resource::<BiomeTints>().is_none());

            let first = session(|_| {});
            app.insert_resource(first.clone());
            app.update();
            assert!(
                app.world().get_resource::<BiomeTints>().is_none(),
                "the colormaps are read from the pack, which is not in yet"
            );

            app.world_mut()
                .resource_mut::<BlockCatalog>()
                .ready_pack(ResourceSet::shared_corpus());
            app.update();
            let tints = app.world().resource::<BiomeTints>().clone();
            fn biomes(set: &CurrentRegistries) -> &mcrs_minecraft_registries::Registry<BiomeFile> {
                set.registry::<BiomeFile>().unwrap()
            }
            assert_eq!(tints.len(), biomes(&first).len());

            let second = session(|received| {
                received
                    .registries
                    .iter_mut()
                    .find(|(sent, _)| sent.as_str() == "minecraft:worldgen/biome")
                    .expect("a server syncs its biomes")
                    .1
                    .reverse();
            });
            app.insert_resource(second.clone());
            app.update();
            let replaced = app.world().resource::<BiomeTints>();
            assert_eq!(replaced.len(), biomes(&second).len());

            let swamp = |set: &CurrentRegistries| {
                biomes(set)
                    .by_name(&ResourceLocationBuf::read("minecraft:swamp").unwrap())
                    .unwrap()
            };
            assert_ne!(swamp(&first), swamp(&second), "the swamp is numbered anew");
            assert_eq!(
                replaced[swamp(&second).index()],
                tints[swamp(&first).index()],
                "each biome keeps its tint at its new number"
            );
        }
    }
}
