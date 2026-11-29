use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, WidgetEvent, WidgetId};
use mcrs_minecraft_client_world::hardcore_mode::HardcoreMode;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_client_world::session::LocalServer;
use mcrs_minecraft_client_world::world_list::{WorldList, WorldTypes};

use crate::create_world_screen::{self, NewWorldForm, create_world_menu};
use crate::death_screen::DeathScreen;
use crate::delete_world_screen::delete_world_screen;
use crate::disconnected_screen::disconnected_screen;
use crate::follow_menu_events::DeleteTarget;
use crate::level_loading_screen::level_loading_screen;
use crate::menu::Menu;
use crate::message_screen::MessageLayer;
use crate::pause_screen::pause_screen;
use crate::screen_bridge::ScreenBridge;
use crate::select_world_screen::{self, select_world_screen};
use crate::session_screens::{DisconnectReason, Reason};
use crate::title_draw::TitleLayer;
use crate::title_screen::{self, accessibility_tooltip, title_screen};
use crate::widgets_of::widgets_of;
use crate::world_list_error_screen::world_list_error_screen;
use mcrs_minecraft_font::{ClientLanguage, Font, Span};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_scene::gui_clock;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::WorldShown;
#[derive(Resource)]
pub(crate) struct SingleplayerActive(pub(crate) bool);

fn keeps_widgets(screen: Screen) -> bool {
    matches!(screen, Screen::SelectWorld | Screen::CreateWorld(_))
}

fn kept_focus(left: Screen, screen: Screen) -> Option<WidgetId> {
    match (left, screen) {
        (Screen::SelectWorld, Screen::Title) => Some(title_screen::SINGLEPLAYER),
        (_, Screen::SelectWorld) => Some(select_world_screen::SEARCH),
        (_, Screen::CreateWorld(_)) => Some(create_world_screen::NAME),
        _ => None,
    }
}

#[derive(SystemParam)]
pub(crate) struct MenuSource<'w, 's> {
    screen: Res<'w, Screen>,
    size: Res<'w, GuiSize>,
    pointer: Res<'w, GuiPointer>,
    options: Res<'w, ClientOptions>,
    language: Res<'w, ClientLanguage>,
    font: Res<'w, Font>,
    local_server: Option<Res<'w, LocalServer>>,
    singleplayer: Res<'w, SingleplayerActive>,
    reason: Res<'w, DisconnectReason>,
    worlds: Res<'w, WorldList>,
    types: Res<'w, WorldTypes>,
    form: Res<'w, NewWorldForm>,
    delete_target: Res<'w, DeleteTarget>,
    time: Res<'w, Time<Real>>,
    death: Option<Res<'w, DeathScreen>>,
    hardcore: Query<'w, 's, &'static HardcoreMode, With<Player>>,
    world: Res<'w, WorldShown>,
}

fn screen_menu(
    screen: Screen,
    extent: GuiExtent,
    input: GuiInput,
    source: &MenuSource,
) -> Option<Menu> {
    let language = &*source.language;
    let font = &source.font;
    let (widgets, tooltips) = match screen {
        Screen::Title => {
            let mut widgets = title_screen(extent, language);
            for widget in &mut widgets {
                if widget.id() == title_screen::SINGLEPLAYER {
                    widget.active = source.singleplayer.0;
                }
            }
            let mut menu = Menu::new(widgets_of(extent, input, widgets)?);
            menu.tooltips = vec![accessibility_tooltip(language)];
            menu.icons = vec![title_screen::ACCESSIBILITY_ICON];
            return Some(menu);
        }
        Screen::SelectWorld => return select_world_menu(extent, input, source),
        Screen::CreateWorld(_) => return create_world_screen_menu(extent, input, source),
        Screen::DeleteWorldConfirmation => (
            widgets_of(
                extent,
                input,
                delete_world_screen(extent, language, font, delete_name(source))?,
            )?,
            Vec::new(),
        ),
        Screen::Pause => (
            widgets_of(
                extent,
                input,
                pause_screen(extent, language, font, last_button_key(source))?,
            )?,
            Vec::new(),
        ),
        Screen::Death => (
            widgets_of(
                extent,
                input,
                source.death.as_deref()?.widgets(
                    extent,
                    language,
                    font,
                    source.hardcore.single().copied().unwrap_or_default(),
                ),
            )?,
            Vec::new(),
        ),
        Screen::Message(_) => (widgets_of(extent, input, [])?, Vec::new()),
        Screen::LevelLoading => (
            widgets_of(
                extent,
                input,
                [level_loading_screen(extent, language, font)],
            )?,
            Vec::new(),
        ),
        Screen::Disconnected => (
            widgets_of(
                extent,
                input,
                disconnected_screen(
                    extent,
                    language,
                    font,
                    source
                        .reason
                        .0
                        .as_ref()
                        .map_or("disconnect.lost", Reason::title_key),
                    &reason_spans(source),
                )?,
            )?,
            Vec::new(),
        ),
        Screen::WorldListError => {
            return Some(Menu::new(widgets_of(
                extent,
                input,
                world_list_error_screen(extent, language, font),
            )?));
        }
        Screen::None => {
            return None;
        }
    };
    let mut menu = Menu::new(widgets);
    menu.tooltips = tooltips;
    Some(menu)
}

fn select_world_menu(extent: GuiExtent, input: GuiInput, source: &MenuSource) -> Option<Menu> {
    let (widgets, hint) = select_world_screen(extent, &source.language, &source.font)?;
    let mut menu = Menu::new(widgets_of(extent, input, widgets)?);
    menu.hints = vec![hint];
    Some(menu)
}

fn create_world_screen_menu(
    extent: GuiExtent,
    input: GuiInput,
    source: &MenuSource,
) -> Option<Menu> {
    match &*source.types {
        WorldTypes::Ready(types) => create_world_menu(
            extent,
            input,
            &source.language,
            &source.font,
            types,
            &source.form,
        ),
        WorldTypes::Loading | WorldTypes::Failed(_) => {
            Some(Menu::new(widgets_of(extent, input, [])?))
        }
    }
}

fn last_button_key(source: &MenuSource) -> &'static str {
    if source.local_server.is_some() {
        "menu.returnToMenu"
    } else {
        "menu.disconnect"
    }
}

fn delete_name<'a>(source: &'a MenuSource) -> &'a str {
    let Some(folder) = source.delete_target.0.as_deref() else {
        return "";
    };
    let worlds = match &*source.worlds {
        WorldList::Ready(worlds) => worlds.as_slice(),
        WorldList::Reading | WorldList::Unavailable(_) => &[],
    };
    worlds
        .iter()
        .find(|world| world.folder_id == folder)
        .map_or(folder, |world| world.name())
}

fn reason_spans(source: &MenuSource) -> Vec<Span> {
    source
        .reason
        .0
        .as_ref()
        .map(|reason| vec![Span::new(reason.text(&source.language), WHITE)])
        .unwrap_or_default()
}

#[cfg_attr(mcrs_lint, mcrs::event_condition)]
pub(crate) fn menu_pending(screen: Res<Screen>, menus: Query<(), With<Menu>>) -> bool {
    *screen != Screen::None && menus.is_empty()
}

fn opened_menu(
    screen: Screen,
    extent: GuiExtent,
    source: &MenuSource,
    events: &mut Vec<WidgetEvent>,
) -> Option<Menu> {
    let input = GuiInput::new(source.pointer.point());
    let mut built = screen_menu(screen, extent, input, source)?;
    built
        .widgets
        .focus_initial(None, gui_clock(&source.time), events);
    events.clear();
    Some(built)
}

pub(crate) fn project_menu(
    source: MenuSource,
    bridge: Option<Single<(Entity, Option<&mut Menu>, Option<Ref<TopScreen>>), With<ScreenBridge>>>,
    stack: Res<ScreenStack>,
    mut commands: Commands,
    mut shown: Local<Screen>,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let screen = *source.screen;
    let extent = GuiExtent::new(source.size.width, source.size.height);
    let Some(bridge) = bridge else {
        *shown = screen;
        if screen == Screen::None {
            return;
        }
        let layers = children![TitleLayer, MessageLayer];
        match opened_menu(screen, extent, &source, &mut events) {
            Some(built) => commands.spawn((ScreenBridge, built, layers)),
            None => commands.spawn((ScreenBridge, layers)),
        };
        return;
    };
    let (entity, menu, top) = bridge.into_inner();
    let Some(top) = top else {
        if screen != *shown {
            close_above(&stack, entity, commands.reborrow());
        }
        if screen == Screen::None {
            commands.entity(entity).try_despawn();
        }
        return;
    };
    let left = std::mem::replace(&mut *shown, screen);
    if screen == Screen::None {
        commands.entity(entity).try_despawn();
        return;
    }
    let Some(mut menu) = menu else {
        if let Some(built) = opened_menu(screen, extent, &source, &mut events) {
            commands.entity(entity).try_insert(built);
        }
        return;
    };
    let returned = top.is_added();
    let reopened =
        left != screen || (matches!(screen, Screen::CreateWorld(_)) && source.types.is_changed());
    let rearranged = returned
        || menu.widgets.screen() != extent
        || source.options.is_changed()
        || source.language.is_changed()
        || source.form.is_changed()
        || source.world.is_changed();
    if !reopened && !rearranged {
        return;
    }
    let Some(mut built) = screen_menu(screen, extent, menu.widgets.input(), &source) else {
        commands.entity(entity).try_remove::<Menu>();
        return;
    };
    if reopened || !keeps_widgets(screen) {
        let focus = if reopened {
            kept_focus(left, screen)
        } else {
            returned_focus(screen, returned, &menu)
        };
        built
            .widgets
            .focus_initial(focus, gui_clock(&source.time), &mut events);
        events.clear();
        *menu = built;
        return;
    }
    menu.rearrange(built);
}

fn returned_focus(screen: Screen, returned: bool, menu: &Menu) -> Option<WidgetId> {
    match (screen, returned) {
        (Screen::Title, true) => menu.widgets.focused(),
        _ => None,
    }
}

fn close_above(stack: &ScreenStack, bridge: Entity, mut commands: Commands) {
    for screen in stack.iter().skip_while(|&screen| screen != bridge).skip(1) {
        commands
            .entity(screen)
            .try_remove::<(ScreenEntry, TopScreen)>();
    }
}
