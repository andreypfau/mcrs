use bevy_app::App;
use bevy_app::Plugin;
use bevy_app::Update;
use bevy_ecs::prelude::*;
use bevy_input::common_conditions::input_just_pressed;
use bevy_input::keyboard::KeyCode;

use crate::ScreenStack;
use crate::WorldShown;
use crate::close_top_screen;
use crate::screen_entry;

pub struct GuiScreenPlugin;

impl Plugin for GuiScreenPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScreenStack>()
            .init_resource::<WorldShown>()
            .add_observer(screen_entry::enter_stack)
            .add_observer(screen_entry::leave_stack)
            .add_systems(
                Update,
                close_top_screen.run_if(input_just_pressed(KeyCode::Escape)),
            );
    }
}
