use bevy::prelude::*;

#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    #[default]
    None,
    Title,
    Pause,
    Death,
    SelectWorld,
    WorldListError,
    DeleteWorldConfirmation,
    CreateWorld(CreateWorldParent),
    Message(ScreenMessage),
    LevelLoading,
    Disconnected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenMessage {
    ReadingWorldData,
    PreparingWorldCreation,
    SavingWorld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateWorldParent {
    SelectWorld,
    Title,
}
