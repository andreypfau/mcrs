use bevy::app::{App, Plugin, Update};
use bevy::ecs::prelude::{IntoScheduleConfigs, ResMut};
use mcrs_minecraft_network::client::{ClientNetworkSystems, ConnectionEnded, DeferredRows};
use mcrs_minecraft_protocol_game::clientbound::ClientboundLevelChunkWithLight;

use crate::arrivals::{self, Arrivals};
use crate::block_prediction::BlockPredictions;
use crate::client_terrain_set::ClientTerrainSet;
use crate::column_change::ColumnChange;
use crate::column_store::ColumnStore;
use crate::registries::SessionSet;
use crate::session::session_boundary;
use crate::settle_columns::{columns_unsettled, settle_columns};
use crate::unlit_column_light::UnlitColumnLight;

#[derive(Default)]
pub struct ColumnCachePlugin {
    pub unlit_light: UnlitColumnLight,
}

impl Plugin for ColumnCachePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ColumnStore>()
            .add_message::<ConnectionEnded>();
        app.world_mut()
            .resource_mut::<ColumnStore>()
            .set_unlit_light(self.unlit_light);
        app.init_resource::<Arrivals>();
        app.init_resource::<BlockPredictions>();
        app.add_message::<ColumnChange>();
        app.add_observer(arrivals::on_login);
        app.add_observer(arrivals::on_respawn);
        app.add_observer(arrivals::on_level_chunk);
        app.add_observer(arrivals::on_light_update);
        app.add_observer(arrivals::on_block_update);
        app.add_observer(arrivals::on_block_entity_data);
        app.add_observer(arrivals::on_section_blocks_update);
        app.add_observer(arrivals::on_block_changed_ack);
        app.add_observer(arrivals::on_forget);
        app.add_observer(arrivals::on_batch_start);
        app.add_observer(arrivals::on_batch_finished);
        app.world_mut()
            .get_resource_or_init::<DeferredRows>()
            .defer::<ClientboundLevelChunkWithLight<'static>>();
        app.configure_sets(
            Update,
            (
                ClientTerrainSet::Settle
                    .after(ClientNetworkSystems::Receive)
                    .before(ClientNetworkSystems::Flush),
                ClientTerrainSet::Build.after(ClientTerrainSet::Settle),
            ),
        );
        app.add_systems(
            Update,
            (
                clear_columns
                    .in_set(SessionSet::Clear)
                    .before(settle_columns)
                    .run_if(session_boundary),
                settle_columns
                    .run_if(columns_unsettled)
                    .in_set(ClientTerrainSet::Settle),
            ),
        );
    }
}

fn clear_columns(
    mut store: ResMut<ColumnStore>,
    mut arrivals: ResMut<Arrivals>,
    mut predictions: ResMut<BlockPredictions>,
) {
    if !store.holds_nothing() {
        store.clear();
    }
    predictions.clear();
    if !arrivals.holds_nothing() {
        arrivals.clear();
    }
}
