use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::Real;
use bevy::window::PrimaryWindow;
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::{GuiExtent, GuiInput, Widget, WidgetEvent, WidgetId, Widgets};
use mcrs_minecraft_client_world::hardcore_mode::HardcoreMode;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_client_world::session::LocalServer;
use mcrs_minecraft_client_world::world_list::{WorldList, WorldTypes};

use crate::accessibility_settings_screen::{
    self, accessibility_settings_screen, fov_effects_tooltip,
};
use crate::controls_screen::{self, controls_screen};
use crate::create_world_screen::{self, NewWorldForm, create_world_menu};
use crate::death_screen::DeathScreen;
use crate::delete_world_screen::delete_world_screen;
use crate::disconnected_screen::disconnected_screen;
use crate::follow_menu_events::DeleteTarget;
use crate::level_loading_screen::level_loading_screen;
use crate::menu::{Menu, MenuBackground};
use crate::mouse_settings_screen::mouse_settings_screen;
use crate::options_screen::{self, options_screen};
use crate::pause_screen::pause_screen;
use crate::screen_bridge::ScreenBridge;
use crate::select_world_screen::{self, select_world_screen};
use crate::session_screens::{DisconnectReason, Reason};
use crate::title_screen::{self, accessibility_tooltip, title_screen};
use crate::video_settings_screen::{self, video_settings_screen};
use crate::world_list_error_screen::world_list_error_screen;
use mcrs_minecraft_font::{ClientLanguage, Font, Span};
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_scene::gui_clock;
use mcrs_minecraft_gui_scene::window_framebuffer;
use mcrs_minecraft_gui_screen::WorldShown;
#[derive(Resource)]
pub(crate) struct SingleplayerActive(pub(crate) bool);

fn keeps_widgets(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::Options
            | Screen::VideoSettings
            | Screen::AccessibilitySettings(_)
            | Screen::Controls(_)
            | Screen::MouseSettings(_)
            | Screen::SelectWorld
            | Screen::CreateWorld(_)
    )
}

fn kept_focus(left: Screen, screen: Screen) -> Option<WidgetId> {
    match (left, screen) {
        (Screen::VideoSettings, Screen::Options) => Some(options_screen::VIDEO),
        (Screen::AccessibilitySettings(_), Screen::Options) => Some(options_screen::ACCESSIBILITY),
        (Screen::Controls(_), Screen::Options) => Some(options_screen::CONTROLS),
        (Screen::Controls(_), Screen::AccessibilitySettings(_)) => {
            Some(accessibility_settings_screen::CONTROLS)
        }
        (Screen::Options, Screen::Title) => Some(title_screen::OPTIONS),
        (Screen::AccessibilitySettings(_), Screen::Title) => Some(title_screen::ACCESSIBILITY),
        (Screen::SelectWorld, Screen::Title) => Some(title_screen::SINGLEPLAYER),
        (_, Screen::SelectWorld) => Some(select_world_screen::SEARCH),
        (_, Screen::CreateWorld(_)) => Some(create_world_screen::NAME),
        (Screen::MouseSettings(_), Screen::Controls(_)) => Some(controls_screen::MOUSE_SETTINGS),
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
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    death: Option<Res<'w, DeathScreen>>,
    hardcore: Query<'w, 's, &'static HardcoreMode, With<Player>>,
    world: Res<'w, WorldShown>,
}

pub(crate) fn max_gui_scale(window: &Window) -> u32 {
    GuiSize::auto_scale(window_framebuffer(window))
}

#[expect(
    clippy::too_many_lines,
    reason = "one match lists the builder of every menu screen"
)]
fn screen_menu(
    screen: Screen,
    extent: GuiExtent,
    input: GuiInput,
    source: &MenuSource,
) -> Option<Menu> {
    let language = &*source.language;
    let font = &source.font;
    let options = &*source.options;
    let (widgets, tooltips) = match screen {
        Screen::Title => {
            let mut widgets = title_screen(extent, language);
            for widget in &mut widgets {
                if widget.id() == title_screen::SINGLEPLAYER {
                    widget.active = source.singleplayer.0;
                }
            }
            let mut menu = Menu::new(widgets_of(extent, input, widgets)?, MenuBackground::None);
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
            return Some(Menu::new(
                widgets_of(
                    extent,
                    input,
                    world_list_error_screen(extent, language, font),
                )?,
                MenuBackground::ErrorGradient,
            ));
        }
        Screen::Options => (
            widgets_of(
                extent,
                input,
                options_screen(extent, language, font, options.fov)?,
            )?,
            Vec::new(),
        ),
        Screen::VideoSettings => (
            widgets_of(
                extent,
                input,
                video_settings_screen(
                    extent,
                    language,
                    font,
                    options,
                    max_gui_scale(&source.window),
                )?,
            )?,
            vec![video_settings_screen::improved_transparency_tooltip(
                language,
            )],
        ),
        Screen::AccessibilitySettings(_) => (
            widgets_of(
                extent,
                input,
                accessibility_settings_screen(extent, language, font, options)?,
            )?,
            vec![fov_effects_tooltip(language)],
        ),
        Screen::Controls(_) => (
            widgets_of(extent, input, controls_screen(extent, language, font)?)?,
            Vec::new(),
        ),
        Screen::MouseSettings(_) => (
            widgets_of(
                extent,
                input,
                mouse_settings_screen(extent, language, font, options)?,
            )?,
            Vec::new(),
        ),
        Screen::None => {
            return None;
        }
    };
    let mut menu = Menu::new(widgets, MenuBackground::Texture);
    menu.tooltips = tooltips;
    Some(menu)
}

fn select_world_menu(extent: GuiExtent, input: GuiInput, source: &MenuSource) -> Option<Menu> {
    let (widgets, hint) = select_world_screen(extent, &source.language, &source.font)?;
    let mut menu = Menu::new(widgets_of(extent, input, widgets)?, MenuBackground::Texture);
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
        WorldTypes::Loading | WorldTypes::Failed(_) => Some(Menu::new(
            widgets_of(extent, input, [])?,
            MenuBackground::Texture,
        )),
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

pub(crate) fn widgets_of(
    extent: GuiExtent,
    input: GuiInput,
    list: impl IntoIterator<Item = Widget>,
) -> Option<Widgets> {
    let mut widgets = Widgets::new(extent, input);
    for widget in list {
        widgets.push(widget).ok()?;
    }
    Some(widgets)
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
    bridge: Option<Single<(Entity, Option<&mut Menu>), With<ScreenBridge>>>,
    mut commands: Commands,
    mut shown: Local<Screen>,
    mut events: Local<Vec<WidgetEvent>>,
) {
    let screen = *source.screen;
    let left = std::mem::replace(&mut *shown, screen);
    let extent = GuiExtent::new(source.size.width, source.size.height);
    let Some(bridge) = bridge else {
        if screen == Screen::None {
            return;
        }
        match opened_menu(screen, extent, &source, &mut events) {
            Some(built) => commands.spawn((ScreenBridge, built)),
            None => commands.spawn(ScreenBridge),
        };
        return;
    };
    let (entity, menu) = bridge.into_inner();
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
    let reopened =
        left != screen || (matches!(screen, Screen::CreateWorld(_)) && source.types.is_changed());
    let rearranged = menu.widgets.screen() != extent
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
        built.widgets.focus_initial(
            kept_focus(left, screen),
            gui_clock(&source.time),
            &mut events,
        );
        events.clear();
        *menu = built;
        return;
    }
    menu.widgets.set_screen(extent);
    for placed in built.widgets.iter() {
        menu.widgets.set_rect(placed.id(), placed.rect());
        if let Some(widget) = menu.widgets.get_mut(placed.id()) {
            widget.caption.clone_from(&placed.caption);
        }
    }
    menu.tooltips = built.tooltips;
    menu.hints = built.hints;
}
