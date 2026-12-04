use std::num::NonZeroUsize;
use std::sync::Arc;

use bevy_app::{App, Plugin, Startup, SubApp};
use bevy_ecs::prelude::{Commands, Res, Resource};
use bevy_ecs::world::World;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_engine_world::world::dimension_builders::{DimensionBuild, DimensionBuilders};
use mcrs_minecraft_light_engine::block_light::{BlockLightRegistry, block_light_registry};
use mcrs_minecraft_light_engine::level::LightBounds;

use crate::dim_light_plugin::DimLightPlugin;
use crate::light_budget;

#[derive(Clone, Copy, Debug)]
pub struct LightingPlugin {
    pub threads_per_stage: NonZeroUsize,
}

impl Default for LightingPlugin {
    fn default() -> Self {
        Self {
            threads_per_stage: light_budget::default_threads(),
        }
    }
}

#[derive(Resource, Clone, Copy)]
struct LightThreads(NonZeroUsize);

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(LightThreads(self.threads_per_stage))
            .add_systems(Startup, insert_block_light_registry);
        app.world_mut()
            .get_resource_or_init::<DimensionBuilders>()
            .add(build_dimension_light);
    }
}

fn insert_block_light_registry(mut commands: Commands, blocks: Res<Blocks>) {
    commands.insert_resource(BlockLightRegistry(block_light_registry(&blocks)));
}

fn build_dimension_light(host: &World, build: &DimensionBuild<'_>, sub_app: &mut SubApp) {
    let Some(registry) = host.get_resource::<BlockLightRegistry>() else {
        return;
    };
    let threads = host
        .get_resource::<LightThreads>()
        .map_or_else(light_budget::default_threads, |threads| threads.0);
    sub_app.add_plugins(DimLightPlugin {
        threads,
        registry: Arc::clone(&registry.0),
        bounds: LightBounds::from_dimension(
            build.type_config.min_y,
            build.type_config.section_count,
        ),
        sky: build.has_sky_light,
    });
}
