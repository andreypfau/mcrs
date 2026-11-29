use mcrs_minecraft_client_widget::{WidgetEvent, WidgetId};
use mcrs_minecraft_client_world::screen::{CreateWorldParent, Screen};

use crate::create_world_screen;
use crate::delete_world_screen;
use crate::disconnected_screen;
use crate::menu_event_kind::MenuEventKind;
use crate::pause_screen;
use crate::select_world_screen;
use crate::title_screen;
use crate::world_list_error_screen;

fn parent(screen: Screen) -> Screen {
    match screen {
        Screen::SelectWorld | Screen::CreateWorld(CreateWorldParent::Title) => Screen::Title,
        Screen::DeleteWorldConfirmation | Screen::CreateWorld(CreateWorldParent::SelectWorld) => {
            Screen::SelectWorld
        }
        Screen::None
        | Screen::Title
        | Screen::Pause
        | Screen::Death
        | Screen::Message(_)
        | Screen::LevelLoading
        | Screen::Disconnected
        | Screen::WorldListError => Screen::None,
    }
}

fn target(shown: Screen, widget: WidgetId) -> Option<Screen> {
    match (shown, widget) {
        (Screen::Disconnected, disconnected_screen::BACK)
        | (Screen::WorldListError, world_list_error_screen::CANCEL)
        | (Screen::SelectWorld, select_world_screen::BACK) => Some(Screen::Title),
        (Screen::Title, title_screen::SINGLEPLAYER) => Some(Screen::SelectWorld),
        (Screen::SelectWorld, select_world_screen::DELETE) => Some(Screen::DeleteWorldConfirmation),
        (Screen::SelectWorld, select_world_screen::CREATE) => {
            Some(Screen::CreateWorld(CreateWorldParent::SelectWorld))
        }
        (
            Screen::DeleteWorldConfirmation,
            delete_world_screen::DELETE | delete_world_screen::CANCEL,
        ) => Some(Screen::SelectWorld),
        (Screen::Pause, pause_screen::BACK_TO_GAME)
        | (Screen::CreateWorld(_), create_world_screen::CANCEL) => Some(parent(shown)),
        _ => None,
    }
}

pub(crate) fn next_screen(shown: Screen, event: MenuEventKind) -> Option<Screen> {
    match event {
        MenuEventKind::CloseRequested
            if matches!(
                shown,
                Screen::Title
                    | Screen::Death
                    | Screen::Message(_)
                    | Screen::LevelLoading
                    | Screen::Disconnected
                    | Screen::WorldListError
            ) =>
        {
            None
        }
        MenuEventKind::CloseRequested => Some(parent(shown)),
        MenuEventKind::Widget(WidgetEvent::Activated { widget, .. }) => target(shown, widget),
        MenuEventKind::Widget(_) | MenuEventKind::Confirmed => None,
    }
}
