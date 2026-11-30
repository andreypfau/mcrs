use bevy::prelude::*;
use mcrs_minecraft_client_control::Meshed;

use crate::stream;
use crate::streaming::Streaming;

pub struct MeshedPlugin;

impl Plugin for MeshedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Meshed>().add_systems(
            Update,
            meshed
                .after(stream::flush_streams)
                .run_if(resource_exists::<crate::loader::Loader>),
        );
    }
}

fn meshed(streaming: Streaming, mut meshed: ResMut<Meshed>) {
    meshed.set_if_neq(Meshed(streaming.done() && streaming.status().columns > 0));
}
