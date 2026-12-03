use bevy::prelude::*;
use mcrs_minecraft_client_world::joined_game::CurrentDimension;
use mcrs_minecraft_engine_world::world::lifecycle::trace::ColumnTraceSink;
use mcrs_minecraft_network::client::ClientConnection;

use crate::loader::Loader;

#[cfg_attr(mcrs_lint, mcrs::event_condition)]
pub(crate) fn traces_pending(loader: Res<Loader>) -> bool {
    loader.has_traces()
}

pub fn record_traces(
    mut loader: ResMut<Loader>,
    traces: Option<Res<ColumnTraceSink>>,
    current: Option<Single<&CurrentDimension, With<ClientConnection>>>,
) {
    match (&traces, &current) {
        (Some(traces), Some(current)) => traces.record(current.key.as_str(), loader.drain_traces()),
        _ => loader.clear_traces(),
    }
}
