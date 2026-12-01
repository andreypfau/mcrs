use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use mcrs_minecraft_entity_visual::CameraMode;

use crate::input;

pub struct CameraModeKeysPlugin;

impl Plugin for CameraModeKeysPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraMode>().add_systems(
            Update,
            cycle_camera_mode
                .run_if(input_just_pressed(KeyCode::F5))
                .run_if(input::cursor_grabbed_without_screen),
        );
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::missed_set_if_neq,
        reason = "each press of the key moves the mode one step, so each run changes the value"
    )
)]
fn cycle_camera_mode(mut mode: ResMut<CameraMode>) {
    *mode = mode.next();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

    fn press_f5(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::F5);
        keys.clear();
    }

    #[test]
    fn the_perspective_key_cycles_the_mode_and_does_nothing_with_a_screen_open() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(CameraModeKeysPlugin);
        let window = app
            .world_mut()
            .spawn((
                PrimaryWindow,
                CursorOptions {
                    grab_mode: CursorGrabMode::Locked,
                    ..default()
                },
            ))
            .id();
        let mut seen = Vec::new();
        for _ in 0..4 {
            press_f5(&mut app);
            seen.push(*app.world().resource::<CameraMode>());
        }
        assert_eq!(
            seen,
            [
                CameraMode::ThirdPersonBack,
                CameraMode::ThirdPersonFront,
                CameraMode::FirstPerson,
                CameraMode::ThirdPersonBack,
            ]
        );
        app.world_mut()
            .get_mut::<CursorOptions>(window)
            .unwrap()
            .grab_mode = CursorGrabMode::None;
        press_f5(&mut app);
        assert_eq!(
            *app.world().resource::<CameraMode>(),
            CameraMode::ThirdPersonBack
        );
    }
}
