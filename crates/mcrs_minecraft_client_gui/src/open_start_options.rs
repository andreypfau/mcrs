use bevy::prelude::*;
use mcrs_minecraft_gui_screen::TopScreen;

use crate::accessibility_settings_screen::AccessibilitySettingsScreen;
use crate::options_screen::OptionsScreen;
use crate::screen_bridge::ScreenBridge;
use crate::video_settings_screen::VideoSettingsScreen;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartOptions {
    Options,
    VideoSettings,
    AccessibilitySettings,
}

pub(crate) fn open_start_options(
    _bridge: Single<(), (With<ScreenBridge>, With<TopScreen>)>,
    start: Res<StartOptions>,
    mut commands: Commands,
) {
    commands.spawn(OptionsScreen);
    match *start {
        StartOptions::Options => {}
        StartOptions::VideoSettings => {
            commands.spawn(VideoSettingsScreen);
        }
        StartOptions::AccessibilitySettings => {
            commands.spawn(AccessibilitySettingsScreen);
        }
    }
    commands.remove_resource::<StartOptions>();
}
