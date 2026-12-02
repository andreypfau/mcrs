use bevy::input::InputSystems;
use bevy::prelude::*;
use mcrs_minecraft_client_options::ClientOptions;

use crate::accessibility_settings_screen::AccessibilitySettingsScreen;
use crate::controls_screen::ControlsScreen;
use crate::follow_option_screen::follow_option_screen;
use crate::lay_out_option_screen::lay_out_option_screen;
use crate::lays_out::spawned_without_menu;
use crate::menu_event::MenuEvent;
use crate::menu_input_systems::MenuInputSystems;
use crate::menu_options_systems::MenuOptionsSystems;
use crate::mouse_settings_screen::MouseSettingsScreen;
use crate::open_start_options::{StartOptions, open_start_options};
use crate::option_screen::OptionScreen;
use crate::options_screen::OptionsScreen;
use crate::video_settings_screen::{VideoSettingsScreen, ctrl_wheel_gui_scale};
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::{GuiPhase, GuiPointerSystems};
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::despawn_without_entry;

pub(crate) struct OptionsPlugin;

impl Plugin for OptionsPlugin {
    fn build(&self, app: &mut App) {
        add_option_screen::<OptionsScreen>(app);
        add_option_screen::<VideoSettingsScreen>(app);
        add_option_screen::<AccessibilitySettingsScreen>(app);
        add_option_screen::<ControlsScreen>(app);
        add_option_screen::<MouseSettingsScreen>(app);
        app.add_systems(
            PreUpdate,
            ctrl_wheel_gui_scale
                .run_if(any_match_filter::<(With<VideoSettingsScreen>, With<TopScreen>)>)
                .in_set(MenuOptionsSystems)
                .after(InputSystems)
                .before(MenuInputSystems),
        )
        .add_systems(
            Update,
            open_start_options.run_if(
                resource_exists::<StartOptions>.and_then(any_match_filter::<Added<TopScreen>>),
            ),
        );
    }
}

fn option_lays_out<K: OptionScreen>() -> impl SystemCondition<()> {
    resource_exists::<GuiAtlasLayout>
        .and_then(resource_exists::<ClientLanguage>)
        .and_then(
            any_match_filter::<Added<K>>
                .or_else(resource_changed::<GuiSize>)
                .or_else(resource_changed::<ClientOptions>)
                .or_else(resource_changed::<ClientLanguage>),
        )
}

fn add_option_screen<K: OptionScreen>(app: &mut App) {
    app.add_observer(despawn_without_entry::<K>)
        .add_systems(
            PreUpdate,
            (
                lay_out_option_screen::<K>
                    .run_if(option_lays_out::<K>())
                    .after(GuiPointerSystems)
                    .after(ctrl_wheel_gui_scale)
                    .before(MenuInputSystems),
                follow_option_screen::<K>
                    .run_if(on_message::<MenuEvent>)
                    .in_set(MenuOptionsSystems)
                    .after(MenuInputSystems),
            ),
        )
        .add_systems(
            PostUpdate,
            lay_out_option_screen::<K>
                .run_if(spawned_without_menu::<K>())
                .before(GuiPhase::Draw),
        );
}
