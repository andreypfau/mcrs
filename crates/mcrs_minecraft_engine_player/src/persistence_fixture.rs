use bevy_app::App;
use bevy_ecs::component::Component;
use mcrs_minecraft_engine_shared::{GameProfile, PersistScope, PersistedAppExt};
use mcrs_minecraft_engine_world::world::world_save::WorldSave;
use mcrs_minecraft_protocol::uuid::Uuid;
use serde::{Deserialize, Serialize};

use crate::persistence::PlayerPersistencePlugin;

#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Marker(pub(crate) u32);

#[expect(
    clippy::unwrap_used,
    reason = "a fixture that cannot create its directory must fail the test"
)]
pub fn temp_world_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcrs-player-{}-{}",
        std::process::id(),
        Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn test_profile() -> GameProfile {
    GameProfile {
        id: Uuid::from_u128(0x1234),
        username: "persisted".to_owned(),
        properties: Vec::new(),
    }
}

pub fn persistence_test_app(dir: &std::path::Path) -> App {
    let mut app = App::new();
    app.add_plugins(PlayerPersistencePlugin);
    app.register_persisted::<Marker>(&["TestMarker"], PersistScope::Persisted);
    app.insert_resource(WorldSave(dir.to_owned()));
    app
}
