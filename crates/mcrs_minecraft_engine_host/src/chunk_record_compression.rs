use bevy_ecs::resource::Resource;
use mcrs_minecraft_region_disk::RecordCompression;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkRecordCompression(pub RecordCompression);
