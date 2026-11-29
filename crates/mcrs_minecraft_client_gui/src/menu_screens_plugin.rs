use bevy::input::InputSystems;
use bevy::input::common_conditions::input_just_pressed;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use mcrs_minecraft_client_options::ClientOptions;
use mcrs_minecraft_client_widget::WidgetEvent;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_client_world::session::{LocalServerStopped, OpenLocalWorld};
use mcrs_minecraft_client_world::world_list::{
    CreateWorld, DeleteWorld, PlayWorld, ReadWorldList, WorldList, WorldStoreFailed, WorldTypes,
};
use mcrs_minecraft_network::client::{ConnectionEnded, LeaveRequest};
use mcrs_minecraft_render::PanoramaView;
use time::UtcOffset;

use crate::accessibility_settings_screen;
use crate::create_world_screen::NewWorldForm;
use crate::cursor_grab::grab;
use crate::follow_create_world::{follow_create_world, on_create_world};
use crate::follow_list_answer::follow_list_answer;
use crate::follow_menu_events::{DeleteTarget, follow_menu_events};
use crate::menu::Menu;
use crate::menu_draw::MenuLayer;
use crate::menu_event::MenuEvent;
use crate::menu_event_kind::MenuEventKind;
use crate::menu_input::modifiers;
use crate::menu_input_systems::MenuInputSystems;
use crate::menu_options_systems::MenuOptionsSystems;
use crate::message_screen::MessageLayer;
use crate::mouse_settings_screen;
use crate::next_screen::next_screen;
use crate::option_sub_screen;
use crate::options_screen;
use crate::panorama_view;
use crate::project_menu::{SingleplayerActive, max_gui_scale, menu_pending, project_menu};
use crate::screen_bridge::{ScreenBridge, close_screen_bridge};
use crate::session_screens::{DisconnectReason, follow_session, show_failed_start};
use crate::title_draw::{TitleLayer, TitleScreenState};
use crate::video_settings_screen::{self, wheel_gui_scale};
use crate::world_entry::LocalOffset;
use crate::world_rows::{PreselectedWorld, project_world_rows};
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_render::panorama_shows;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::spawn_layer;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::WorldShown;
use mcrs_minecraft_gui_screen::despawn_without_entry;

pub struct MenuScreensPlugin {
    pub preselected_world: Option<String>,
    pub utc_offset: UtcOffset,
    pub singleplayer: bool,
}

impl Plugin for MenuScreensPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PreselectedWorld(self.preselected_world.clone()))
            .insert_resource(LocalOffset(self.utc_offset))
            .insert_resource(SingleplayerActive(self.singleplayer))
            .init_resource::<DeleteTarget>()
            .init_resource::<WorldList>()
            .init_resource::<WorldTypes>()
            .init_resource::<NewWorldForm>()
            .init_resource::<TitleScreenState>()
            .init_resource::<mcrs_minecraft_gui_scene::GuiFade>()
            .init_resource::<DisconnectReason>()
            .add_message::<OpenLocalWorld>()
            .add_message::<LocalServerStopped>()
            .add_message::<ConnectionEnded>()
            .add_message::<LeaveRequest>()
            .add_message::<ReadWorldList>()
            .add_message::<PlayWorld>()
            .add_message::<DeleteWorld>()
            .add_message::<CreateWorld>()
            .add_message::<WorldStoreFailed>()
            .add_observer(despawn_without_entry::<ScreenBridge>)
            .add_systems(
                PreUpdate,
                (
                    (
                        open_pause_screen.run_if(
                            input_just_pressed(KeyCode::Escape)
                                .and_then(any_with_component::<Player>),
                        ),
                        ctrl_wheel_gui_scale
                            .run_if(resource_equals(Screen::VideoSettings))
                            .in_set(MenuOptionsSystems),
                        follow_session.run_if(
                            not(resource_equals(Screen::None))
                                .or_else(|stack: Res<ScreenStack>| !stack.is_empty())
                                .or_else(on_message::<ConnectionEnded>)
                                .or_else(on_message::<LocalServerStopped>),
                        ),
                        project_menu.run_if(
                            resource_exists::<GuiAtlasLayout>
                                .and_then(resource_exists::<ClientLanguage>)
                                .and_then(
                                    resource_changed::<Screen>
                                        .or_else(resource_changed::<GuiSize>)
                                        .or_else(resource_changed::<ClientOptions>)
                                        .or_else(resource_changed::<ClientLanguage>)
                                        .or_else(resource_changed::<NewWorldForm>)
                                        .or_else(resource_changed::<WorldTypes>)
                                        .or_else(menu_pending)
                                        .or_else(resource_changed::<WorldShown>),
                                ),
                        ),
                    )
                        .chain()
                        .after(InputSystems)
                        .before(MenuInputSystems),
                    (
                        follow_list_answer.run_if(resource_equals(Screen::SelectWorld)),
                        project_world_rows.run_if(
                            resource_equals(Screen::SelectWorld)
                                .and_then(resource_exists::<GuiAtlasLayout>)
                                .and_then(resource_exists::<ClientLanguage>),
                        ),
                        write_menu_options.in_set(MenuOptionsSystems),
                        show_failed_start.run_if(on_message::<WorldStoreFailed>),
                        follow_create_world.run_if(on_create_world),
                        follow_menu_events,
                    )
                        .chain()
                        .after(MenuInputSystems)
                        .run_if(any_match_filter::<(With<Menu>, With<TopScreen>)>),
                    close_screen_bridge.after(follow_menu_events).run_if(
                        resource_equals(Screen::None).and_then(any_with_component::<ScreenBridge>),
                    ),
                ),
            )
            .add_systems(
                Startup,
                (
                    spawn_layer::<MenuLayer>,
                    spawn_layer::<MessageLayer>,
                    spawn_layer::<TitleLayer>,
                ),
            )
            .add_systems(
                PostUpdate,
                panorama_view::project_panorama_view
                    .before(GuiPhase::Batch)
                    .run_if(
                        resource_exists::<PanoramaView>.and_then(
                            resource_changed::<Screen>
                                .or_else(any_match_filter::<Added<Player>>)
                                .or_else(any_component_removed::<Player>)
                                .or_else(panorama_shows),
                        ),
                    ),
            );
        add_screen_draws(app);
    }
}

fn add_screen_draws(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            (
                crate::menu_draw::draw.run_if(
                    layer_stale::<MenuLayer>()
                        .or_else(any_match_filter::<Changed<Menu>>)
                        .or_else(any_component_removed::<Menu>)
                        .or_else(resource_changed::<WorldShown>),
                ),
                crate::message_screen::draw.run_if(
                    layer_stale::<MessageLayer>()
                        .or_else(resource_changed::<Screen>)
                        .or_else(resource_exists_and_changed::<WorldTypes>)
                        .or_else(resource_exists_and_changed::<ClientLanguage>),
                ),
                crate::title_draw::draw
                    .run_if(layer_stale::<TitleLayer>().or_else(resource_changed::<Screen>)),
            )
                .chain()
                .in_set(GuiPhase::Draw),
            crate::title_draw::project_title_fade
                .in_set(GuiPhase::Draw)
                .run_if(|screen: Res<Screen>| *screen == Screen::Title || screen.is_changed()),
        ),
    );
}

fn open_pause_screen(
    mut screen: ResMut<Screen>,
    stack: Res<ScreenStack>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if *screen == Screen::None && stack.is_empty() {
        *screen = Screen::Pause;
        grab(&mut cursor, false);
    }
}

fn ctrl_wheel_gui_scale(
    keys: Res<ButtonInput<KeyCode>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut options: ResMut<ClientOptions>,
    menu: Option<Single<&mut Menu, With<TopScreen>>>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    if !modifiers(&keys).control || scroll.delta.y == 0.0 {
        return;
    }
    let y = std::mem::take(&mut scroll.delta.y);
    if let Some(scale) = wheel_gui_scale(options.gui_scale, max_gui_scale(&window), y) {
        options
            .reborrow()
            .map_unchanged(|options| &mut options.gui_scale)
            .set_if_neq(scale);
        if let Some(mut menu) = menu {
            menu.widgets.set_scroll_offset(option_sub_screen::LIST, 0.0);
        }
    }
}

fn write_menu_options(
    mut events: MessageReader<MenuEvent>,
    screen: Res<Screen>,
    mut menu: Single<&mut Menu, With<TopScreen>>,
    mut options: ResMut<ClientOptions>,
    keys: Res<ButtonInput<KeyCode>>,
    (window, world): (Single<&Window, With<PrimaryWindow>>, Res<WorldShown>),
    mut changes: Local<Vec<WidgetEvent>>,
) {
    for event in events.read() {
        match event.kind {
            MenuEventKind::Widget(change @ WidgetEvent::ValueChanged { .. }) => {
                changes.push(change);
            }
            kind if next_screen(*screen, kind, *world).is_some() => {
                menu.widgets.apply_deferred(u64::MAX, &mut changes);
            }
            _ => {}
        }
    }
    let mut next = *options;
    for change in changes.drain(..) {
        let WidgetEvent::ValueChanged { widget } = change else {
            continue;
        };
        let Some(widget) = menu.widgets.get(widget) else {
            continue;
        };
        match *screen {
            Screen::Options => options_screen::write_option(&mut next, widget),
            Screen::VideoSettings => video_settings_screen::write_option(
                &mut next,
                widget,
                max_gui_scale(&window),
                modifiers(&keys),
            ),
            Screen::AccessibilitySettings(_) => {
                accessibility_settings_screen::write_option(&mut next, widget);
            }
            Screen::MouseSettings(_) => mouse_settings_screen::write_option(&mut next, widget),
            Screen::None
            | Screen::Title
            | Screen::Pause
            | Screen::Death
            | Screen::Controls(_)
            | Screen::Message(_)
            | Screen::LevelLoading
            | Screen::Disconnected
            | Screen::WorldListError
            | Screen::SelectWorld
            | Screen::DeleteWorldConfirmation
            | Screen::CreateWorld(_) => {}
        }
    }
    options.set_if_neq(next);
}

#[cfg(test)]
mod tests {
    mod jar {

        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
        use bevy::input::touch::TouchPhase;
        use bevy::input::{ButtonState, InputPlugin};
        use bevy::time::Real;
        use bevy::window::CursorGrabMode;
        use mcrs_minecraft_client_widget::{GuiRect, Widget};
        use mcrs_minecraft_client_world::session::{
            LocalServer, LocalServerPhase, LocalWorldOrigin,
        };
        use mcrs_minecraft_model::resource_set::ResourceSet;
        use time::UtcOffset;

        use mcrs_minecraft_client_widget::WidgetId;
        use mcrs_minecraft_client_world::screen::{AccessibilityParent, ControlsParent};

        use super::super::*;
        use crate::accessibility_settings_screen::accessibility_settings_screen;
        use crate::controls_screen::controls_screen;
        use crate::corpus_language::corpus_language;
        use crate::game_mode_switcher::GameModeSwitcher;
        use crate::menu_plugin::MenuPlugin;
        use crate::menu_test_app::{
            caption, click, game_app, grab_mode, insert_gui_assets, screen, shown_menu, tap_escape,
        };
        use crate::mouse_settings_screen::mouse_settings_screen;
        use crate::options_screen::options_screen;
        use crate::pause_screen::pause_screen;
        use crate::video_settings_screen::video_settings_screen;
        use mcrs_minecraft_game_mode::GameMode;
        use mcrs_minecraft_gui_primitives::gui_test_assets::GUI;
        use mcrs_minecraft_gui_primitives::gui_test_assets::corpus_font;
        use mcrs_minecraft_gui_scene::GuiConfig;
        use mcrs_minecraft_gui_scene::GuiPointer;
        use mcrs_minecraft_gui_scene::GuiSize;
        use mcrs_minecraft_gui_screen::GuiScreenPlugin;

        #[test]
        fn escape_opens_the_pause_screen_and_back_to_game_takes_the_mouse_again() {
            let mut app = game_app();
            tap_escape(&mut app);
            assert_eq!(screen(&app), Screen::Pause);
            assert_eq!(grab_mode(&mut app), CursorGrabMode::None);
            assert!(shown_menu(app.world()).is_some());

            click(&mut app, 150, 90);
            assert_eq!(screen(&app), Screen::None);
            assert_eq!(grab_mode(&mut app), CursorGrabMode::Locked);
            assert!(shown_menu(app.world()).is_none());
        }

        #[test]
        fn the_screen_stack_is_empty_in_the_frame_the_pause_screen_closes() {
            type Press = fn(&mut App);
            let escape: Press = |app| hold_key(app, KeyCode::Escape, Key::Escape);
            let back_to_game: Press = |app| {
                app.world_mut()
                    .resource_mut::<GuiPointer>()
                    .set_if_neq(GuiPointer::new(IVec2::new(150, 90).as_dvec2()));
                app.world_mut().write_message(MouseButtonInput {
                    button: MouseButton::Left,
                    state: ButtonState::Pressed,
                    window: Entity::PLACEHOLDER,
                });
            };
            for (case, press) in [("escape", escape), ("back to game", back_to_game)] {
                let mut app = game_app();
                tap_escape(&mut app);
                assert!(
                    !app.world().resource::<ScreenStack>().is_empty(),
                    "{case}: the pause screen is on the stack"
                );
                press(&mut app);
                app.update();
                assert_eq!(screen(&app), Screen::None, "{case}");
                assert!(
                    app.world().resource::<ScreenStack>().is_empty(),
                    "{case}: the stack after one frame"
                );
            }
        }

        #[test]
        fn escape_closes_an_open_switcher_without_opening_the_pause_screen() {
            let mut app = game_app();
            app.world_mut().spawn(GameModeSwitcher(GameMode::Creative));
            app.update();
            app.world_mut()
                .query_filtered::<&mut CursorOptions, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap()
                .grab_mode = CursorGrabMode::Locked;
            tap_escape(&mut app);
            assert_eq!(screen(&app), Screen::None);
            assert_eq!(grab_mode(&mut app), CursorGrabMode::Locked);
            assert!(app.world().resource::<ScreenStack>().is_empty());
        }

        #[test]
        fn escape_before_the_atlas_loads_shows_the_pause_screen_once_it_loads() {
            let mut app = App::new();
            app.add_plugins((
                InputPlugin,
                GuiScreenPlugin,
                MenuPlugin,
                MenuScreensPlugin {
                    preselected_world: None,
                    utc_offset: UtcOffset::UTC,
                    singleplayer: true,
                },
            ))
            .insert_resource(GuiConfig {
                scale: 1,
                cursor: None,
                frozen_ticks: None,
                advanced_tooltips: false,
            })
            .insert_resource(GuiSize {
                width: GUI.width,
                height: GUI.height,
                scale: 1,
            })
            .insert_resource(GuiPointer::default())
            .init_resource::<ClientOptions>()
            .init_resource::<Screen>()
            .init_resource::<Time<Real>>();
            app.world_mut().spawn((Window::default(), PrimaryWindow));
            app.world_mut().spawn(Player);
            app.insert_resource(WorldShown(true));
            app.update();
            let language = ClientLanguage::load(ResourceSet::corpus().files()).unwrap();
            tap_escape(&mut app);
            assert_eq!(screen(&app), Screen::Pause);
            assert!(shown_menu(app.world()).is_none());

            insert_gui_assets(app.world_mut());
            app.insert_resource(language);
            app.update();
            assert!(shown_menu(app.world()).is_some());
        }

        #[test]
        fn options_then_done_walks_from_the_pause_screen_and_back() {
            let mut app = game_app();
            tap_escape(&mut app);
            click(&mut app, 150, 110);
            assert_eq!(screen(&app), Screen::Options);
            click(&mut app, 200, 220);
            assert_eq!(screen(&app), Screen::Pause);
        }

        #[test]
        fn the_fov_slider_writes_the_options_and_its_caption_follows() {
            let mut app = game_app();
            tap_escape(&mut app);
            click(&mut app, 150, 110);
            assert_eq!(caption(&app, options_screen::FOV), "FOV: Normal");

            click(&mut app, 287, 39);
            assert_eq!(app.world().resource::<ClientOptions>().fov, 110);
            assert_eq!(caption(&app, options_screen::FOV), "FOV: Quake Pro");
        }

        #[test]
        fn the_last_button_of_a_local_world_leaves_the_session() {
            let mut app = game_app();
            app.insert_resource(LocalServer {
                phase: LocalServerPhase::Running,
                origin: LocalWorldOrigin::Opened,
            });
            tap_escape(&mut app);
            assert_eq!(
                caption(&app, crate::pause_screen::LAST),
                "Save and Quit to Title"
            );
            click(&mut app, 150, 135);
            assert_eq!(app.should_exit(), None);
            assert!(!app.world().resource::<Messages<LeaveRequest>>().is_empty());
            let menu = shown_menu(app.world()).unwrap();
            assert!(!menu.widgets.get(crate::pause_screen::LAST).unwrap().active);
        }

        #[test]
        fn the_widgets_sit_where_the_screens_place_them() {
            let language = corpus_language();
            let font = corpus_font();
            let pause = pause_screen(GUI, language, font, "menu.returnToMenu").unwrap();
            let options = options_screen(GUI, language, font, 70).unwrap();
            let defaults = ClientOptions::default();
            let video = video_settings_screen(GUI, language, font, &defaults, 2).unwrap();
            let accessibility =
                accessibility_settings_screen(GUI, language, font, &defaults).unwrap();
            let controls = controls_screen(GUI, language, font).unwrap();
            let mouse_settings = mouse_settings_screen(GUI, language, font, &defaults).unwrap();
            let placed: Vec<(String, GuiRect)> = pause
                .iter()
                .chain(&options[1..])
                .chain(&video[1..])
                .chain(&accessibility[1..])
                .chain(&controls)
                .chain(&mouse_settings)
                .map(|widget| (widget.caption.clone(), widget.rect()))
                .collect();
            let expected = [
                ("Game Menu", GuiRect::new(187, 40, 52, 9)),
                ("Back to Game", GuiRect::new(111, 80, 204, 20)),
                ("Options...", GuiRect::new(111, 104, 98, 20)),
                ("Save and Quit to Title", GuiRect::new(111, 128, 204, 20)),
                ("FOV: Normal", GuiRect::new(138, 29, 150, 20)),
                ("Video Settings...", GuiRect::new(59, 91, 150, 20)),
                ("Controls...", GuiRect::new(217, 91, 150, 20)),
                ("Accessibility Settings...", GuiRect::new(59, 115, 150, 20)),
                ("Done", GuiRect::new(113, 214, 200, 20)),
                ("", GuiRect::new(0, 33, 427, 174)),
                ("Display", GuiRect::new(192, 37, 43, 17)),
                ("Max Framerate: 120 FPS", GuiRect::new(58, 55, 150, 20)),
                ("VSync: OFF", GuiRect::new(218, 55, 150, 20)),
                ("GUI Scale: Auto", GuiRect::new(58, 80, 150, 20)),
                ("Fullscreen: OFF", GuiRect::new(218, 80, 150, 20)),
                ("Brightness: Default", GuiRect::new(58, 105, 150, 20)),
                ("Quality & Performance", GuiRect::new(153, 148, 120, 17)),
                ("Render Distance: 96 Chunks", GuiRect::new(58, 166, 150, 20)),
                ("Smooth Lighting: ON", GuiRect::new(58, 191, 150, 20)),
                ("Clouds: Fancy", GuiRect::new(218, 191, 150, 20)),
                ("Improved Transparency: OFF", GuiRect::new(58, 216, 150, 20)),
                ("Done", GuiRect::new(113, 214, 200, 20)),
                ("", GuiRect::new(0, 33, 427, 174)),
                ("Controls...", GuiRect::new(58, 37, 150, 20)),
                ("FOV Effects: 100%", GuiRect::new(58, 62, 150, 20)),
                ("Done", GuiRect::new(138, 214, 150, 20)),
                ("Controls", GuiRect::new(192, 12, 43, 9)),
                ("", GuiRect::new(0, 33, 427, 174)),
                ("Mouse Settings...", GuiRect::new(58, 37, 150, 20)),
                ("Done", GuiRect::new(113, 214, 200, 20)),
                ("Mouse Settings", GuiRect::new(176, 12, 74, 9)),
                ("", GuiRect::new(0, 33, 427, 174)),
                ("Sensitivity: 100%", GuiRect::new(58, 37, 150, 20)),
                ("Done", GuiRect::new(113, 214, 200, 20)),
            ]
            .map(|(caption, rect)| (caption.to_owned(), rect));
            assert_eq!(placed, expected);
            let video_thumb = video[1].scrollbar().map(|scrollbar| scrollbar.thumb);
            assert_eq!(video_thumb, Some(GuiRect::new(376, 33, 6, 145)));
        }

        const VIDEO_BUTTON: (i32, i32) = (100, 100);
        const CONTROLS_BUTTON: (i32, i32) = (250, 100);
        const ACCESSIBILITY_BUTTON: (i32, i32) = (100, 120);
        const FIRST_ROW_BUTTON: (i32, i32) = (100, 40);
        const DONE_BUTTON: (i32, i32) = (200, 220);

        fn open_sub_screen(app: &mut App, path: &[(i32, i32)]) {
            tap_escape(app);
            click(app, 150, 110);
            for &(x, y) in path {
                click(app, x, y);
            }
        }

        fn hold_key(app: &mut App, key_code: KeyCode, logical_key: Key) {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }

        fn ctrl_wheel(app: &mut App, y: f32) {
            hold_key(app, KeyCode::ControlLeft, Key::Control);
            wheel(app, y);
        }

        fn wheel(app: &mut App, y: f32) {
            app.world_mut().write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y,
                window: Entity::PLACEHOLDER,
                phase: TouchPhase::Moved,
            });
            app.update();
        }

        fn resize_window(app: &mut App, width: u32, height: u32) {
            app.world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap()
                .resolution
                .set_physical_resolution(width, height);
        }

        fn gui_scale(app: &App) -> (u32, String) {
            (
                app.world().resource::<ClientOptions>().gui_scale,
                caption(app, video_settings_screen::GUI_SCALE),
            )
        }

        const VIDEO: &[(i32, i32)] = &[VIDEO_BUTTON];
        const ACCESSIBILITY: &[(i32, i32)] = &[ACCESSIBILITY_BUTTON];
        const MOUSE_SETTINGS: &[(i32, i32)] = &[CONTROLS_BUTTON, FIRST_ROW_BUTTON];

        type OptionChange = (
            &'static [(i32, i32)],
            &'static [(i32, i32)],
            fn(&mut ClientOptions),
            WidgetId,
            &'static str,
        );

        const OPTION_CHANGES: [OptionChange; 17] = [
            (
                VIDEO,
                &[(58, 60)],
                |o| o.max_framerate = 10,
                video_settings_screen::MAX_FRAMERATE,
                "Max Framerate: 10 FPS",
            ),
            (
                VIDEO,
                &[(207, 60)],
                |o| o.max_framerate = 260,
                video_settings_screen::MAX_FRAMERATE,
                "Max Framerate: Unlimited",
            ),
            (
                VIDEO,
                &[(58, 171)],
                |o| o.view_distance = Some(2),
                video_settings_screen::RENDER_DISTANCE,
                "Render Distance: 2 Chunks",
            ),
            (
                VIDEO,
                &[(58, 171), (207, 171)],
                |o| o.view_distance = Some(96),
                video_settings_screen::RENDER_DISTANCE,
                "Render Distance: 96 Chunks",
            ),
            (
                VIDEO,
                &[(260, 60)],
                |o| o.vsync = true,
                video_settings_screen::VSYNC,
                "VSync: ON",
            ),
            (
                VIDEO,
                &[(260, 85)],
                |o| o.fullscreen = true,
                video_settings_screen::FULLSCREEN,
                "Fullscreen: ON",
            ),
            (
                VIDEO,
                &[(58, 110)],
                |o| o.brightness = 0.0,
                video_settings_screen::BRIGHTNESS,
                "Brightness: Moody",
            ),
            (
                VIDEO,
                &[(207, 110)],
                |o| o.brightness = 1.0,
                video_settings_screen::BRIGHTNESS,
                "Brightness: Bright",
            ),
            (
                VIDEO,
                &[(100, 85)],
                |o| o.gui_scale = 1,
                video_settings_screen::GUI_SCALE,
                "GUI Scale: 1",
            ),
            (
                VIDEO,
                &[(100, 195)],
                |o| o.smooth_light = false,
                video_settings_screen::SMOOTH_LIGHTING,
                "Smooth Lighting: OFF",
            ),
            (
                VIDEO,
                &[(260, 195)],
                |o| o.clouds = false,
                video_settings_screen::CLOUDS,
                "Clouds: OFF",
            ),
            (
                ACCESSIBILITY,
                &[(58, 65)],
                |o| o.fov_effect_scale = 0.0,
                accessibility_settings_screen::FOV_EFFECTS,
                "FOV Effects: OFF",
            ),
            (
                ACCESSIBILITY,
                &[(133, 65)],
                |o| o.fov_effect_scale = 0.25,
                accessibility_settings_screen::FOV_EFFECTS,
                "FOV Effects: 25%",
            ),
            (
                ACCESSIBILITY,
                &[(58, 65), (207, 65)],
                |_| {},
                accessibility_settings_screen::FOV_EFFECTS,
                "FOV Effects: 100%",
            ),
            (
                MOUSE_SETTINGS,
                &[(58, 40)],
                |o| o.sensitivity = 0.0,
                mouse_settings_screen::SENSITIVITY,
                "Sensitivity: *yawn*",
            ),
            (
                MOUSE_SETTINGS,
                &[(207, 40)],
                |o| o.sensitivity = 1.0,
                mouse_settings_screen::SENSITIVITY,
                "Sensitivity: HYPERSPEED!!!",
            ),
            (
                MOUSE_SETTINGS,
                &[(63, 40)],
                |o| o.sensitivity = (1.0 / 142.0_f64) as f32,
                mouse_settings_screen::SENSITIVITY,
                "Sensitivity: 1%",
            ),
        ];

        #[test]
        fn each_option_widget_writes_its_option_and_shows_the_new_value() {
            for (sub_screen, clicks, change, widget, shown) in OPTION_CHANGES {
                let mut app = game_app();
                open_sub_screen(&mut app, sub_screen);
                for &(x, y) in clicks {
                    click(&mut app, x, y);
                }
                let mut expected = ClientOptions::default();
                change(&mut expected);
                let options = *app.world().resource::<ClientOptions>();
                assert_eq!((options, caption(&app, widget).as_str()), (expected, shown));
            }
        }

        #[test]
        fn improved_transparency_shows_after_the_list_scrolls_and_a_press_turns_it_on() {
            let mut app = game_app();
            open_sub_screen(&mut app, VIDEO);
            wheel(&mut app, -10.0);
            click(&mut app, 100, 190);
            assert_eq!(
                (
                    app.world()
                        .resource::<ClientOptions>()
                        .improved_transparency,
                    caption(&app, video_settings_screen::IMPROVED_TRANSPARENCY).as_str(),
                ),
                (true, "Improved Transparency: ON")
            );
        }

        #[test]
        fn the_gui_scale_values_follow_the_window_of_each_change() {
            let mut app = game_app();
            open_sub_screen(&mut app, &[VIDEO_BUTTON]);
            resize_window(&mut app, 854, 480);
            let activations = [(); 3].map(|()| {
                click(&mut app, 100, 85);
                gui_scale(&app)
            });
            assert_eq!(
                activations,
                [
                    (1, "GUI Scale: 1"),
                    (2, "GUI Scale: 2"),
                    (0, "GUI Scale: Auto")
                ]
                .map(|(value, text)| (value, text.to_owned()))
            );

            resize_window(&mut app, 1920, 1080);
            app.world_mut()
                .resource_mut::<GuiSize>()
                .set_if_neq(GuiSize {
                    width: GUI.width,
                    height: 150,
                    scale: 1,
                });
            let list_offset = |app: &App| {
                let menu = shown_menu(app.world()).unwrap();
                menu.widgets
                    .get(option_sub_screen::LIST)
                    .and_then(Widget::scroll_offset)
            };
            wheel(&mut app, -1.0);
            assert!(list_offset(&app).is_some_and(|offset| offset > 0.0));
            ctrl_wheel(&mut app, -1.0);
            assert_eq!(list_offset(&app), Some(0.0));
            ctrl_wheel(&mut app, 1.0);
            assert_eq!(gui_scale(&app), (4, "GUI Scale: 4".to_owned()));
            hold_key(&mut app, KeyCode::ShiftLeft, Key::Shift);
            click(&mut app, 100, 85);
            assert_eq!(gui_scale(&app), (3, "GUI Scale: 3".to_owned()));
        }

        #[test]
        fn a_new_gui_size_moves_the_widgets_and_keeps_the_focus() {
            let mut app = game_app();
            open_sub_screen(&mut app, &[VIDEO_BUTTON]);
            click(&mut app, 100, 85);
            app.world_mut()
                .resource_mut::<GuiSize>()
                .set_if_neq(GuiSize {
                    width: 854,
                    height: 480,
                    scale: 1,
                });
            app.update();
            let menu = shown_menu(app.world()).unwrap();
            let gui_scale = menu.widgets.get(video_settings_screen::GUI_SCALE).unwrap();
            assert_eq!(
                (
                    menu.widgets.focused(),
                    gui_scale.rect(),
                    gui_scale.caption.as_str()
                ),
                (
                    Some(video_settings_screen::GUI_SCALE),
                    GuiRect::new(272, 80, 150, 20),
                    "GUI Scale: 1"
                )
            );
        }

        #[test]
        fn controls_and_mouse_settings_close_to_the_screen_that_opened_them() {
            type Step = fn(&mut App);
            let open_mouse_settings: Step =
                |app| click(app, FIRST_ROW_BUTTON.0, FIRST_ROW_BUTTON.1);
            let done: Step = |app| click(app, DONE_BUTTON.0, DONE_BUTTON.1);
            let cases: [(&[(i32, i32)], _, _, _, Step); 2] = [
                (
                    &[CONTROLS_BUTTON],
                    ControlsParent::Options,
                    Screen::Options,
                    options_screen::CONTROLS,
                    tap_escape,
                ),
                (
                    &[ACCESSIBILITY_BUTTON, FIRST_ROW_BUTTON],
                    ControlsParent::AccessibilitySettings(AccessibilityParent::Options),
                    Screen::AccessibilitySettings(AccessibilityParent::Options),
                    accessibility_settings_screen::CONTROLS,
                    done,
                ),
            ];
            for (path, parent, opener, opener_button, close_controls) in cases {
                let mut app = game_app();
                open_sub_screen(&mut app, path);
                let shown = |app: &App| {
                    let menu = shown_menu(app.world()).unwrap();
                    (screen(app), menu.widgets.focused())
                };
                let mut seen = vec![shown(&app)];
                for step in [
                    open_mouse_settings,
                    tap_escape,
                    open_mouse_settings,
                    done,
                    close_controls,
                ] {
                    step(&mut app);
                    seen.push(shown(&app));
                }
                let mouse_settings = Some(crate::controls_screen::MOUSE_SETTINGS);
                assert_eq!(
                    seen,
                    [
                        (Screen::Controls(parent), None),
                        (Screen::MouseSettings(parent), None),
                        (Screen::Controls(parent), mouse_settings),
                        (Screen::MouseSettings(parent), None),
                        (Screen::Controls(parent), mouse_settings),
                        (opener, Some(opener_button)),
                    ]
                );
            }
        }

        #[test]
        fn the_fullscreen_button_shows_a_change_from_the_key_and_inverts_the_stored_value() {
            let mut app = game_app();
            open_sub_screen(&mut app, &[VIDEO_BUTTON]);
            app.world_mut()
                .resource_mut::<ClientOptions>()
                .map_unchanged(|resource| &mut resource.fullscreen)
                .set_if_neq(true);
            app.update();
            let shown = caption(&app, video_settings_screen::FULLSCREEN);
            click(&mut app, 260, 85);
            assert_eq!(
                (
                    shown.as_str(),
                    app.world().resource::<ClientOptions>().fullscreen,
                    caption(&app, video_settings_screen::FULLSCREEN).as_str()
                ),
                ("Fullscreen: ON", false, "Fullscreen: OFF")
            );
        }
    }
}
