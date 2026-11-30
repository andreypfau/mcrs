use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_gui_scene::{DebugModifier, DebugOverlayToggle, GuiPhase, GuiPointerSystems};
use mcrs_minecraft_gui_screen::close_top_screen;
use mcrs_minecraft_gui_screen::despawn_without_entry;

use crate::click_state::InventoryClickSystems;
use crate::follow_pause_overlay::follow_pause_overlay;
use crate::follow_pause_screen::follow_pause_screen;
use crate::lay_out_widget_screen::lay_out_widget_screen;
use crate::lays_out::{lays_out, spawned_without_menu};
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
                        lay_out_widget_screen::<PauseScreen>.run_if(lays_out::<PauseScreen>()),
                        lay_out_widget_screen::<PauseOverlay>.run_if(lays_out::<PauseOverlay>()),
                    )
                        .after(GuiPointerSystems)
                        .before(MenuInputSystems),
                    (follow_pause_screen, follow_pause_overlay)
                        .run_if(on_message::<MenuEvent>)
                        .after(MenuInputSystems),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    lay_out_widget_screen::<PauseScreen>
                        .run_if(spawned_without_menu::<PauseScreen>()),
                    lay_out_widget_screen::<PauseOverlay>
                        .run_if(spawned_without_menu::<PauseOverlay>()),
                )
                    .before(GuiPhase::Draw),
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
        use mcrs_minecraft_gui_scene::GuiLayer;
        use mcrs_minecraft_gui_screen::ScreenStack;

        use super::super::*;
        use crate::menu_test_app::{
            Stacked, add_backdrop, backdrop_quads, game_app, grab_mode, shown_menu, stacked,
            tap_escape,
        };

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

        fn press_escape(app: &mut App, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Escape,
                logical_key: Key::Escape,
                state,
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
                add_backdrop(&mut app);
                if local {
                    app.insert_resource(LocalServer {
                        phase: LocalServerPhase::Running,
                        origin: LocalWorldOrigin::Opened,
                    });
                }
                hold_f3(&mut app);
                press_escape(&mut app, ButtonState::Pressed);
                let top = app.world().resource::<ScreenStack>().top().unwrap();
                let drawn = app.world().get::<GuiLayer>(top).unwrap().quads();
                assert!(
                    shown_menu(app.world())
                        .unwrap()
                        .widgets
                        .iter()
                        .next()
                        .is_some()
                        && !drawn.is_empty(),
                    "the screen is laid out and drawn in the frame it opens, local {local}"
                );
                press_escape(&mut app, ButtonState::Released);
                assert_eq!(stacked(&app), [kind], "local {local}");
                assert!(modifier_used(&mut app), "local {local}");
                let backdrop = backdrop_quads(&mut app);
                if !local {
                    assert!(!backdrop.is_empty(), "the pause menu draws its background");
                    continue;
                }
                assert!(backdrop.is_empty(), "the overlay leaves the world visible");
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
