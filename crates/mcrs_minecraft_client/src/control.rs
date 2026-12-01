use bevy::prelude::*;
use mcrs_minecraft_client_control::GuiScale;
use mcrs_minecraft_client_control::Meshed;
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_voxel::ColumnPos;

use crate::loader::Loader;
use crate::stream;
use crate::stream_focus::StreamFocus;

const MESHED_RADIUS: i32 = 2;

pub struct ControlStatePlugin;

impl Plugin for ControlStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Meshed>()
            .add_systems(
                Update,
                meshed
                    .after(stream::flush_streams)
                    .run_if(resource_exists::<Loader>),
            )
            .add_systems(
                Update,
                gui_scale.run_if(resource_exists_and_changed::<GuiSize>),
            );
    }
}

fn meshed(
    loader: Res<Loader>,
    store: Res<ColumnStore>,
    focus: Res<StreamFocus>,
    mut meshed: ResMut<Meshed>,
) {
    let [x, _, z] = focus.section();
    let center = ColumnPos::new(x, z);
    meshed.set_if_neq(Meshed(loader.meshed_around(&store, center, MESHED_RADIUS)));
}

fn gui_scale(mut commands: Commands, size: Res<GuiSize>, scale: Option<ResMut<GuiScale>>) {
    match scale {
        Some(mut scale) => {
            scale.set_if_neq(GuiScale(size.scale));
        }
        None => commands.insert_resource(GuiScale(size.scale)),
    }
}
