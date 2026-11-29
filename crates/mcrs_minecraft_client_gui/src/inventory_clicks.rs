use core::convert::Infallible;

use bevy::input::common_conditions::input_just_pressed;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use mcrs_minecraft_client_world::joined_game::JoinedGame;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_engine_inventory_click::MenuTargets;
use mcrs_minecraft_engine_inventory_menu::{MenuTitle, Menus};
use mcrs_minecraft_engine_item::Stacks;
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_inventory_client::InventoryClientSet;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_network::client::ClientNetworkSystems;

use crate::click_state::{
    ClickOutputs, ClickState, FrameEnd, Gestures, INVENTORY, InventoryClickSystems, LocalStacks,
    OpenMenu, PendingInput, ScreenEvent, ScreenPointer, key_event, play_screen_event,
};
use crate::close_menu_screen::close_menu_screen;
use crate::container_draw::{ContainerLayer, container_draw};
use crate::container_screen::{ContainerScreen, place_container_figure};
use crate::cursor_grab;
use crate::draw_gate::slot_view_changed;
use crate::follow_open_menu::follow_open_menu;
use crate::gesture_input::{GestureInput, MenuStacksView};
use crate::menu_background::container_backgrounds;
use crate::menu_screen_kind::{self, MenuScreenKind, MenuScreenMarkers, MenuScreens};
use crate::menu_stacks::MenuStacks;
use crate::shown_drag_preview::ShownDragPreview;
use mcrs_minecraft_gui_atlas::StitchRequests;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::spawn_layer;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_gui_screen::TopScreen;

pub struct InventoryClicksPlugin;

impl Plugin for InventoryClicksPlugin {
    fn build(&self, app: &mut App) {
        MenuScreenKind::require_screen_entries(app);
        app.world_mut()
            .get_resource_or_init::<StitchRequests>()
            .extend(container_backgrounds());
        app.init_resource::<ShownDragPreview>()
            .init_resource::<PendingInput>()
            .add_systems(
                Update,
                (
                    open_inventory.run_if(input_just_pressed(INVENTORY)),
                    follow_open_menu,
                    follow_game_mode,
                    click_in_menu.run_if(menu_screen_kind::any_menu_screen),
                )
                    .chain()
                    .in_set(InventoryClickSystems)
                    .after(ClientNetworkSystems::Receive)
                    .before(InventoryClientSet::Predict),
            )
            .add_observer(close_menu_screen)
            .add_observer(menu_screen_kind::leave_stack_with_kind)
            .add_observer(menu_screen_kind::lose_kind_with_entry)
            .add_observer(restart_on_open)
            .add_observer(restart_on_close)
            .add_observer(restart_when_covered)
            .add_systems(
                PostUpdate,
                (
                    place_container_figure.before(GuiPhase::Draw).run_if(
                        resource_exists::<GuiSize>.and_then(
                            any_match_filter::<Added<ContainerScreen>>
                                .or_else(resource_changed::<GuiSize>),
                        ),
                    ),
                    close_under_another_screen.before(GuiPhase::Draw).run_if(
                        menu_screen_kind::any_menu_screen
                            .and_then(not(resource_equals(Screen::None))),
                    ),
                    (
                        container_draw,
                        crate::menu_item_tooltip::request_menu_item_tooltip
                            .run_if(resource_exists::<ItemTable>)
                            .run_if(not(MenuScreenKind::Creative.on_any_menu())),
                    )
                        .chain()
                        .in_set(GuiPhase::Draw)
                        .run_if(
                            layer_stale::<ContainerLayer>()
                                .or_else(any_match_filter::<Added<ContainerScreen>>)
                                .or_else(any_component_removed::<ContainerScreen>)
                                .or_else(any_match_filter::<Added<TopScreen>>)
                                .or_else(any_component_removed::<TopScreen>)
                                .or_else(any_match_filter::<Changed<ShowsFigure>>)
                                .or_else(slot_view_changed())
                                .or_else(any_component_removed::<MenuTitle>),
                        ),
                ),
            )
            .add_systems(Startup, spawn_layer::<ContainerLayer>);
    }
}

fn restart_on_open(
    event: On<Add<MenuScreenMarkers>>,
    screens: MenuScreens,
    mut input: ResMut<PendingInput>,
) {
    if !screens.swaps(event.entity) {
        input.set_if_neq(PendingInput::Stale);
    }
}

fn restart_on_close(
    event: On<Remove<MenuScreenMarkers>>,
    screens: MenuScreens,
    mut input: ResMut<PendingInput>,
    mut drag_preview: ResMut<ShownDragPreview>,
) {
    if !screens.swaps(event.entity) {
        input.set_if_neq(PendingInput::Stale);
    }
    drag_preview.set_if_neq(ShownDragPreview::default());
}

fn restart_when_covered(
    event: On<Remove<TopScreen>>,
    screens: MenuScreens,
    mut input: ResMut<PendingInput>,
) {
    if screens.contains(event.entity) {
        input.set_if_neq(PendingInput::Stale);
    }
}

fn open_inventory(
    screen: Res<Screen>,
    stack: Res<ScreenStack>,
    joined: Query<(), With<JoinedGame>>,
    player: Query<(&Menus, Option<&Abilities>), With<Player>>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    if *screen != Screen::None || !stack.is_empty() || joined.is_empty() {
        return;
    }
    let Ok((menus, abilities)) = player.single() else {
        return;
    };
    let Some(menu) = menus.open() else {
        return;
    };
    MenuScreenKind::of(menus, abilities).open(commands.entity(menu));
    cursor_grab::grab(&mut cursor, false);
}

fn follow_game_mode(
    players: Populated<(&Menus, &Abilities), (With<Player>, Changed<Abilities>)>,
    screens: MenuScreens,
    mut commands: Commands,
) {
    for (menus, abilities) in &players {
        let (Some(shown), Some(menu)) = (screens.shown(menus), menus.open()) else {
            continue;
        };
        let wanted = MenuScreenKind::of(menus, Some(abilities));
        if shown != wanted {
            wanted.swap_to(commands.entity(menu));
        }
    }
}

fn close_under_another_screen(screens: MenuScreens, mut commands: Commands) {
    for screen in screens.iter() {
        MenuScreenKind::close(commands.entity(screen));
    }
}

fn click_in_menu(
    mut gestures: Gestures,
    pointer: ScreenPointer,
    stacks: LocalStacks,
    mut items: Option<Stacks>,
    mut world_and_outputs: ParamSet<(Option<MenuTargets>, ClickOutputs)>,
    mut state: Local<ClickState<ScreenEvent>>,
    mut menu_stacks: Local<MenuStacks>,
) {
    match stacks.clicked() {
        Some(MenuScreenKind::Container) => {}
        Some(MenuScreenKind::Creative) => {
            state.reset(&mut gestures);
            return;
        }
        None => {
            state.reset(&mut gestures);
            return;
        }
    }
    if state.restart_if_stale(&mut gestures, &mut world_and_outputs.p1()) {
        return;
    }
    if state.is_idle(&gestures) {
        return;
    }
    let open = stacks.open_menu();
    let hover = pointer.hover(open.and_then(OpenMenu::geometry));
    state.collect(&mut gestures, hover, |input| key_event(input.key_code));
    gestures.skip_wheel();
    let motion = state.move_pointer(&pointer);
    let end: FrameEnd<Infallible> = match open {
        Some(open) => {
            stacks.collect_stacks(open, &mut menu_stacks);
            let mut targets = world_and_outputs.p0();
            let view = open.read_targets(targets.as_mut());
            let menu = MenuStacksView {
                stacks: &menu_stacks,
                targets: view.as_ref(),
                items: items.as_mut(),
            };
            state.run_frame(
                open,
                menu,
                |frame, viewer, sent| GestureInput {
                    frame,
                    viewer,
                    grid: None,
                    sent,
                },
                hover,
                Some(motion),
                play_screen_event,
            )
        }
        None => state.drain_without_menu(),
    };
    state.finish(end, &stacks, &mut world_and_outputs.p1());
}

#[cfg(test)]
mod tests {
    use bevy::input::keyboard::KeyboardInput;
    use bevy::input::mouse::{MouseButtonInput, MouseWheel};
    use bevy::time::Real;
    use bevy::window::CursorGrabMode;
    use mcrs_minecraft_engine_inventory_menu::MenuOf;
    use mcrs_minecraft_game_mode::GameMode;
    use mcrs_minecraft_gui_scene::GuiPointer;
    use mcrs_minecraft_gui_screen::{EscapeRule, GuiScreenPlugin, ScreenEntry, ScreenReplace};
    use mcrs_minecraft_inventory_client::MenuInput;
    use mcrs_minecraft_player_holders::PlayerHolders;

    use super::*;

    fn key_app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Screen>()
            .add_plugins(GuiScreenPlugin)
            .add_systems(Update, (open_inventory, follow_game_mode).chain());
        app.world_mut().spawn(JoinedGame {
            player_id: 1,
            dimensions: Vec::new(),
        });
        app.world_mut().spawn((
            PrimaryWindow,
            CursorOptions {
                grab_mode: CursorGrabMode::Locked,
                ..default()
            },
        ));
        let player = (app.world_mut())
            .spawn((Player, Abilities::new(GameMode::Survival)))
            .id();
        app.world_mut().spawn(MenuOf(player));
        app
    }

    fn click_app() -> App {
        let mut app = key_app();
        app.init_resource::<PendingInput>()
            .init_resource::<ShownDragPreview>()
            .init_resource::<GuiSize>()
            .init_resource::<GuiPointer>()
            .init_resource::<Time<Real>>()
            .add_message::<MouseButtonInput>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseWheel>()
            .add_message::<MenuInput>()
            .add_observer(restart_on_open)
            .add_observer(restart_on_close)
            .add_observer(restart_when_covered)
            .add_systems(Update, click_in_menu.after(follow_game_mode));
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(player).insert(PlayerHolders {
            cursor: Entity::PLACEHOLDER,
            craft_grid: Entity::PLACEHOLDER,
            craft_result: Entity::PLACEHOLDER,
        });
        app
    }

    fn clicked(app: &mut App) -> Option<MenuScreenKind> {
        app.world_mut()
            .run_system_cached(|stacks: LocalStacks| stacks.clicked())
            .unwrap()
    }

    fn shown(app: &mut App) -> Option<MenuScreenKind> {
        app.world_mut()
            .run_system_cached(
                |players: Query<&Menus, With<Player>>, screens: MenuScreens| {
                    screens.shown(players.single().ok()?)
                },
            )
            .unwrap()
    }

    fn press(app: &mut App, key: KeyCode) -> (Option<MenuScreenKind>, CursorGrabMode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release(key);
        input.clear();
        let grab_mode = app
            .world_mut()
            .query::<&CursorOptions>()
            .single(app.world())
            .unwrap()
            .grab_mode;
        (shown(app), grab_mode)
    }

    #[test]
    fn e_opens_the_inventory() {
        let mut app = key_app();
        assert_eq!(
            press(&mut app, KeyCode::KeyE),
            (Some(MenuScreenKind::Container), CursorGrabMode::None)
        );
    }

    #[test]
    fn e_does_nothing_before_the_join() {
        let mut app = key_app();
        let joined = app
            .world_mut()
            .query_filtered::<Entity, With<JoinedGame>>()
            .single(app.world())
            .unwrap();
        app.world_mut().despawn(joined);
        assert_eq!(
            press(&mut app, KeyCode::KeyE),
            (None, CursorGrabMode::Locked)
        );
    }

    #[test]
    fn the_open_inventory_follows_a_game_mode_change() {
        let mut app = key_app();
        press(&mut app, KeyCode::KeyE);
        let (player, menu) = app
            .world_mut()
            .query_filtered::<(Entity, &Menus), With<Player>>()
            .single(app.world())
            .map(|(player, menus)| (player, menus.open().unwrap()))
            .unwrap();
        for (mode, kind) in [
            (GameMode::Creative, MenuScreenKind::Creative),
            (GameMode::Survival, MenuScreenKind::Container),
        ] {
            app.world_mut()
                .entity_mut(player)
                .insert(Abilities::new(mode));
            app.update();
            assert_eq!(shown(&mut app), Some(kind), "{mode:?}");
            let stack: Vec<Entity> = app.world().resource::<ScreenStack>().iter().collect();
            assert_eq!(stack, [menu], "the swap keeps one entry of the menu");
            let screen = app.world().entity(menu);
            assert!(screen.contains::<TopScreen>(), "the menu stays on top");
            assert_eq!(screen.get::<EscapeRule>(), Some(&EscapeRule::Refuse));
        }
    }

    #[test]
    fn a_replaced_or_closed_inventory_leaves_the_stack_and_keeps_its_menu() {
        enum Close {
            Replace,
            Kind,
        }
        for (case, close) in [("replace", Close::Replace), ("close", Close::Kind)] {
            let mut app = key_app();
            app.add_observer(menu_screen_kind::leave_stack_with_kind)
                .add_observer(menu_screen_kind::lose_kind_with_entry);
            press(&mut app, KeyCode::KeyE);
            let menu = app.world().resource::<ScreenStack>().top().unwrap();
            match close {
                Close::Replace => {
                    app.world_mut().spawn(ScreenEntry {
                        replace: ScreenReplace::All,
                    });
                }
                Close::Kind => {
                    MenuScreenKind::close(app.world_mut().commands().entity(menu));
                    app.world_mut().flush();
                }
            }
            let screen = app.world().entity(menu);
            assert!(!screen.contains::<ContainerScreen>(), "{case}: the kind");
            assert!(!screen.contains::<ScreenEntry>(), "{case}: the entry");
            assert!(!screen.contains::<ShowsFigure>(), "{case}: the figure");
            let stack = app.world().resource::<ScreenStack>();
            assert_eq!(stack.index_of(menu), None, "{case}: the stack");
        }
    }

    #[test]
    fn a_covered_inventory_takes_no_clicks_and_restarts_its_input_when_it_returns() {
        let mut app = click_app();
        press(&mut app, KeyCode::KeyE);
        let pending = |app: &App| *app.world().resource::<PendingInput>();
        assert_eq!(clicked(&mut app), Some(MenuScreenKind::Container));
        assert_eq!(pending(&app), PendingInput::Live, "the open inventory");
        let cover = app.world_mut().spawn(ScreenEntry::default()).id();
        app.update();
        assert_eq!(clicked(&mut app), None, "the covered inventory");
        assert_eq!(pending(&app), PendingInput::Stale, "the covered inventory");
        app.world_mut().despawn(cover);
        assert_eq!(clicked(&mut app), Some(MenuScreenKind::Container));
        assert_eq!(pending(&app), PendingInput::Stale, "the returned inventory");
        app.update();
        assert_eq!(pending(&app), PendingInput::Live, "after one frame on top");
    }
}
