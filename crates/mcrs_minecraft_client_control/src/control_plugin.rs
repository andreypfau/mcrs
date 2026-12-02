use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use bevy_input::InputSystems;
use mcrs_minecraft_client_world::hotbar_sync::SendSelectedSlot;
use mcrs_minecraft_client_world::local_player::LocalPlayerTick;
use mcrs_minecraft_client_world::world_ticks_run;

use crate::control;
use crate::control::Control;

pub struct ControlPlugin;

impl Plugin for ControlPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            control::serve
                .before(SendSelectedSlot)
                .before(LocalPlayerTick)
                .run_if(resource_exists::<Control>),
        )
        .add_systems(
            RunFixedMainLoop,
            control::serve
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(resource_exists::<Control>.and_then(not(world_ticks_run))),
        )
        .add_systems(
            PreUpdate,
            control::inject
                .before(InputSystems)
                .run_if(control::has_input),
        );
    }
}
