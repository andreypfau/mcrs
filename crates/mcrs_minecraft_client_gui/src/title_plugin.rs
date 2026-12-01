use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_gui_scene::{GuiPhase, GuiPointerSystems};
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::despawn_without_entry;

use crate::follow_menu_events::follow_menu_events;
use crate::follow_title_screen::follow_title_screen;
use crate::lay_out_title_screen::lay_out_title_screen;
use crate::lays_out::{lays_out, spawned_without_menu};
use crate::menu_event::MenuEvent;
use crate::menu_input_systems::MenuInputSystems;
use crate::screen_bridge::close_screen_bridge;
use crate::show_title_screen::show_title_screen;
use crate::title_screen::TitleScreen;

pub(crate) struct TitlePlugin;

impl Plugin for TitlePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(despawn_without_entry::<TitleScreen>)
            .add_systems(
                PreUpdate,
                (
                    lay_out_title_screen
                        .run_if(lays_out::<TitleScreen>())
                        .after(GuiPointerSystems)
                        .before(MenuInputSystems),
                    follow_title_screen
                        .run_if(on_message::<MenuEvent>)
                        .after(follow_menu_events),
                    show_title_screen
                        .run_if(
                            resource_changed::<ScreenStack>
                                .or_else(any_component_removed::<Player>),
                        )
                        .after(close_screen_bridge)
                        .after(follow_title_screen),
                ),
            )
            .add_systems(
                PostUpdate,
                lay_out_title_screen
                    .run_if(spawned_without_menu::<TitleScreen>())
                    .before(GuiPhase::Draw),
            );
    }
}

#[cfg(test)]
mod tests {
    use mcrs_minecraft_gui_primitives::gui_test_assets::GUI;
    use mcrs_minecraft_gui_scene::GuiSize;

    use super::*;
    use crate::menu_test_app::{click, title_app};

    #[test]
    fn a_click_in_a_resize_frame_hits_the_new_layout() {
        let mut app = title_app();
        app.world_mut()
            .resource_mut::<GuiSize>()
            .set_if_neq(GuiSize {
                width: GUI.width,
                height: 400,
                scale: 1,
            });
        click(&mut app, 220, 205);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }
}
