use bevy::ecs::schedule::SystemSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClientTerrainSet {
    Settle,
    Build,
}
