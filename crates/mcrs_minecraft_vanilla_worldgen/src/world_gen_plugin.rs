use bevy_app::{App, Plugin};
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_state::prelude::OnEnter;
use mcrs_minecraft_assets::AppState;
use mcrs_minecraft_engine_host::{TickDimensions, TickDimensionsSet};
use mcrs_minecraft_engine_world::world::dimension_builders::DimensionBuilders;
use mcrs_minecraft_engine_world::world::sub_app::DimSpawnEnqueue;
use std::num::NonZeroUsize;

use crate::dimension_plans::build_dimension_plans;
use crate::dimension_world::build_dimension_world;
use crate::generation_stage::available_threads;
use crate::world_generation::{
    WorldGeneration, ask_world_columns, build_world_generation, deliver_world_columns,
    generates_worlds,
};

#[derive(Clone, Copy, Debug)]
pub struct WorldGenPlugin {
    pub threads_per_dimension: NonZeroUsize,
}

impl Default for WorldGenPlugin {
    fn default() -> Self {
        Self {
            threads_per_dimension: available_threads(),
        }
    }
}

impl Plugin for WorldGenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(AppState::Playing),
            build_dimension_plans.before(DimSpawnEnqueue),
        );
        let mut builders = app.world_mut().get_resource_or_init::<DimensionBuilders>();
        builders.add(build_dimension_world);
        builders.add_host(build_world_generation);
        app.insert_resource(WorldGeneration::with_threads(self.threads_per_dimension));
        app.add_systems(
            TickDimensions,
            (
                deliver_world_columns
                    .run_if(generates_worlds)
                    .before(TickDimensionsSet::Tick),
                ask_world_columns
                    .run_if(generates_worlds)
                    .after(TickDimensionsSet::Tick),
            ),
        );
    }
}
