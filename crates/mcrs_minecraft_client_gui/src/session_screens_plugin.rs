use bevy::prelude::*;
use mcrs_minecraft_gui_scene::{GuiPhase, GuiPointerSystems};
use mcrs_minecraft_gui_screen::despawn_without_entry;

use crate::disconnected_screen::DisconnectedScreen;
use crate::follow_disconnected_screen::follow_disconnected_screen;
use crate::lay_out_widget_screen::lay_out_widget_screen;
use crate::lays_out::{lays_out, spawned_without_menu};
use crate::level_loading_screen::LevelLoadingScreen;
use crate::menu_event::MenuEvent;
use crate::menu_input_systems::MenuInputSystems;
use crate::session_screens::follow_session;
use crate::show_title_screen::show_title_screen;

pub(crate) struct SessionScreensPlugin;

impl Plugin for SessionScreensPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(despawn_without_entry::<DisconnectedScreen>)
            .add_observer(despawn_without_entry::<LevelLoadingScreen>)
            .add_systems(
                PreUpdate,
                (
                    (
                        lay_out_widget_screen::<DisconnectedScreen>
                            .run_if(lays_out::<DisconnectedScreen>()),
                        lay_out_widget_screen::<LevelLoadingScreen>
                            .run_if(lays_out::<LevelLoadingScreen>()),
                    )
                        .after(GuiPointerSystems)
                        .after(follow_session)
                        .before(MenuInputSystems),
                    follow_disconnected_screen
                        .run_if(on_message::<MenuEvent>)
                        .after(MenuInputSystems)
                        .before(show_title_screen),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    lay_out_widget_screen::<DisconnectedScreen>
                        .run_if(spawned_without_menu::<DisconnectedScreen>()),
                    lay_out_widget_screen::<LevelLoadingScreen>
                        .run_if(spawned_without_menu::<LevelLoadingScreen>()),
                )
                    .before(GuiPhase::Draw),
            );
    }
}
