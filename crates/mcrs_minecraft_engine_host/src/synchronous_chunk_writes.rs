use bevy_ecs::resource::Resource;
use mcrs_minecraft_region_disk::SynchronousWrites;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SynchronousChunkWrites(pub SynchronousWrites);
