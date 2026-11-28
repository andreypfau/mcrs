use bevy_ecs::resource::Resource;

use mcrs_minecraft_engine_shared::InboundPlayerSpawn;

#[derive(Resource, Debug, Default)]
pub struct HeldJoins(pub Vec<InboundPlayerSpawn>);
