use bevy_ecs::system::Res;
use bevy_ecs::system::SystemParam;
use bevy_math::DVec3;
use mcrs_minecraft_dimension::Dimension;
use mcrs_minecraft_engine_shared::{
    GameProfile, PersistedRegistry, PersistedSnapshot, SavedSpawn, SpawnOverride,
};
use mcrs_minecraft_engine_world::world::world_save::WorldSave;
use mcrs_minecraft_resource::ResourceKeyBuf;
use mcrs_minecraft_save::{RespawnData, player_dat_path, read_player_dat};

#[derive(SystemParam)]
pub(crate) struct JoinSources<'w> {
    save: Option<Res<'w, WorldSave>>,
    saved_spawn: Option<Res<'w, SavedSpawn>>,
    spawn_override: Option<Res<'w, SpawnOverride>>,
    registry: Res<'w, PersistedRegistry>,
}

impl JoinSources<'_> {
    pub(crate) fn load_player(
        &self,
        profile: &GameProfile,
    ) -> (Option<ResourceKeyBuf<Dimension>>, PersistedSnapshot) {
        let Some(save) = self.save.as_ref() else {
            return (None, PersistedSnapshot::default());
        };
        match read_player_dat(&save.0, profile.id) {
            Ok(None) => (None, PersistedSnapshot::default()),
            Ok(Some(dat)) => {
                let path = player_dat_path(&save.0, profile.id);
                let snapshot = PersistedSnapshot::from_dat(&dat, &self.registry, &path)
                    .unwrap_or_else(|err| {
                        tracing::error!("player data not loaded, never saving it: {err}");
                        PersistedSnapshot::unreadable()
                    });
                (dat.dimension(), snapshot)
            }
            Err(err) => {
                tracing::error!(uuid = %profile.id, "player data unreadable, joining empty and never saved: {err}");
                (None, PersistedSnapshot::unreadable())
            }
        }
    }

    pub(crate) fn spawn(&self) -> Option<&RespawnData> {
        self.saved_spawn.as_deref().map(|spawn| &spawn.0)
    }

    pub(crate) fn spawn_override(&self) -> Option<DVec3> {
        self.spawn_override.as_deref().map(|spawn| spawn.0)
    }
}
