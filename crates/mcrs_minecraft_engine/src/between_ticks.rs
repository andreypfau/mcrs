use bevy_app::App;
use bevy_ecs::world::World;
use mcrs_minecraft_engine_edge as edge;
use mcrs_minecraft_engine_host as host;

pub fn take_dim_outputs(world: &mut World) {
    host::take_dim_outputs(world);
    edge::receive_dim_outputs(world);
}

pub fn drain_dim_spawn_queue(app: &mut App) {
    host::drain_dim_spawn_queue(app);
    edge::receive_dim_lifecycle(app.world_mut());
}

pub fn drain_dim_despawn_queue(app: &mut App) {
    host::drain_dim_despawn_queue(app);
    edge::receive_dim_lifecycle(app.world_mut());
}
