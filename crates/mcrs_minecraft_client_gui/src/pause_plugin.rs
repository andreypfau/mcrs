use bevy::input::InputSystems;
use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_font::ClientLanguage;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::{DebugModifier, DebugOverlayToggle};
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::close_top_screen;
use mcrs_minecraft_gui_screen::despawn_without_entry;

use crate::click_state::InventoryClickSystems;
use crate::follow_pause_overlay::follow_pause_overlay;
use crate::follow_pause_screen::follow_pause_screen;
use crate::lay_out_pause_overlay::lay_out_pause_overlay;
use crate::lay_out_pause_screen::lay_out_pause_screen;
use crate::menu::Menu;
use crate::menu_event::MenuEvent;
use crate::menu_input_systems::MenuInputSystems;
use crate::open_pause_screen::open_pause_screen;
use crate::pause_overlay::PauseOverlay;
use crate::pause_screen::PauseScreen;

pub(crate) struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugModifier>()
            .add_observer(despawn_without_entry::<PauseScreen>)
            .add_observer(despawn_without_entry::<PauseOverlay>)
            .add_systems(
                PreUpdate,
                (
                    (
                        lay_out_pause_screen.run_if(lays_out::<PauseScreen>()),
                        lay_out_pause_overlay.run_if(lays_out::<PauseOverlay>()),
                    )
                        .after(InputSystems)
                        .before(MenuInputSystems),
                    (follow_pause_screen, follow_pause_overlay)
                        .run_if(on_message::<MenuEvent>)
                        .after(MenuInputSystems),
                ),
            )
            .add_systems(
                Update,
                open_pause_screen
                    .run_if(
                        input_just_pressed(KeyCode::Escape).and_then(any_with_component::<Player>),
                    )
                    .after_ignore_deferred(close_top_screen)
                    .before_ignore_deferred(InventoryClickSystems)
                    .before(DebugOverlayToggle),
            );
    }
}

fn lays_out<K: Component>() -> impl SystemCondition<()> {
    resource_exists::<GuiAtlasLayout>
        .and_then(resource_exists::<ClientLanguage>)
        .and_then(
            any_match_filter::<(With<K>, Or<(Without<Menu>, Added<TopScreen>)>)>
                .or_else(resource_changed::<GuiSize>)
                .or_else(resource_changed::<ClientLanguage>),
        )
}

#[cfg(test)]
mod tests {
    mod jar {
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::window::CursorGrabMode;
        use mcrs_minecraft_client_widget::GuiRect;
        use mcrs_minecraft_client_world::session::{
            LocalServer, LocalServerPhase, LocalWorldOrigin,
        };
        use mcrs_minecraft_gui_screen::Backdrop;
        use mcrs_minecraft_gui_screen::ScreenStack;

        use super::super::*;
        use crate::menu_test_app::{Stacked, game_app, grab_mode, shown_menu, stacked, tap_escape};

        fn hold_f3(app: &mut App) {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::F3,
                logical_key: Key::F3,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
        }

        fn modifier_used(app: &mut App) -> bool {
            std::mem::take(&mut app.world_mut().resource_mut::<DebugModifier>().used)
        }

        #[test]
        fn the_chord_pauses_a_local_world_with_no_menu_and_opens_the_menu_elsewhere() {
            for (local, kind) in [(true, Stacked::PauseOverlay), (false, Stacked::Pause)] {
                let mut app = game_app();
                if local {
                    app.insert_resource(LocalServer {
                        phase: LocalServerPhase::Running,
                        origin: LocalWorldOrigin::Opened,
                    });
                }
                hold_f3(&mut app);
                tap_escape(&mut app);
                assert_eq!(stacked(&app), [kind], "local {local}");
                assert!(modifier_used(&mut app), "local {local}");
                if !local {
                    continue;
                }
                let top = app.world().resource::<ScreenStack>().top().unwrap();
                assert_eq!(app.world().get::<Backdrop>(top), Some(&Backdrop::None));
                let menu = shown_menu(app.world()).unwrap();
                let placed: Vec<(&str, GuiRect)> = menu
                    .widgets
                    .iter()
                    .map(|widget| (widget.caption.as_str(), widget.rect()))
                    .collect();
                assert_eq!(placed, [("Game Paused", GuiRect::new(181, 10, 64, 9))]);
                assert_eq!(grab_mode(&mut app), CursorGrabMode::None);

                tap_escape(&mut app);
                assert!(stacked(&app).is_empty());
                assert!(modifier_used(&mut app));
                assert_eq!(grab_mode(&mut app), CursorGrabMode::Locked);
            }
        }
    }
}
