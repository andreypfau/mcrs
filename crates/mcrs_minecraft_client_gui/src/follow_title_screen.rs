use bevy::prelude::*;
use mcrs_minecraft_client_widget::WidgetEvent;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_client_world::world_list::ReadWorldList;

use crate::accessibility_settings_screen::AccessibilitySettingsScreen;
use crate::menu_event::MenuEvent;
use crate::menu_event_kind::MenuEventKind;
use crate::options_screen::OptionsScreen;
use crate::title_screen::{self, TitleScreen};

pub(crate) fn follow_title_screen(
    mut events: MessageReader<MenuEvent>,
    titles: Query<(), With<TitleScreen>>,
    mut screen: ResMut<Screen>,
    mut reads: MessageWriter<ReadWorldList>,
    mut exit: MessageWriter<AppExit>,
    mut commands: Commands,
) {
    for event in events.read() {
        if !titles.contains(event.screen) {
            continue;
        }
        let MenuEventKind::Widget(WidgetEvent::Activated { widget, .. }) = event.kind else {
            continue;
        };
        match widget {
            title_screen::OPTIONS => {
                commands.spawn(OptionsScreen);
            }
            title_screen::ACCESSIBILITY => {
                commands.spawn(AccessibilitySettingsScreen);
            }
            title_screen::QUIT => {
                exit.write(AppExit::Success);
            }
            title_screen::SINGLEPLAYER => {
                reads.write(ReadWorldList);
                screen.set_if_neq(Screen::SelectWorld);
            }
            _ => {}
        }
    }
}
