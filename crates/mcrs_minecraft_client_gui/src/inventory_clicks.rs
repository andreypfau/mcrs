use core::mem;
use core::time::Duration;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;
use mcrs_minecraft_gui_screen::ShowsFigure;
use std::collections::VecDeque;

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::common_conditions::input_just_pressed;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseWheel};
use bevy::math::DVec2;
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use mcrs_minecraft_client_world::joined_game::JoinedGame;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::screen::Screen;
use mcrs_minecraft_container_click::{Clicked, Gesture};
use mcrs_minecraft_container_gesture::{
    DragPreview, GestureClick, GestureFrame, MenuGesture, Modifiers, PointerMotion, Viewer,
};
use mcrs_minecraft_engine_inventory_click::{MenuTargetView, MenuTargets};
use mcrs_minecraft_engine_inventory_menu::{MenuParts, MenuTitle, Menus};
use mcrs_minecraft_engine_item::{SlotRef, Slots, Stacks};
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_inventory_client::CreativeScreen;
use mcrs_minecraft_inventory_client::{InventoryClientSet, MenuAction, MenuInput};
use mcrs_minecraft_inventory_menu::MenuLayout;
use mcrs_minecraft_item_component::ItemStack;
use mcrs_minecraft_item_table::ItemTable;
use mcrs_minecraft_menu_geometry::{CreativeHit, CreativeTabIndex, MenuGeometry};
use mcrs_minecraft_network::client::ClientNetworkSystems;
use mcrs_minecraft_player_holders::PlayerHolders;

use crate::close_menu_screen::close_menu_screen;
use crate::container_draw::{ContainerLayer, container_draw};
use crate::container_screen::{ContainerScreen, place_container_figure};
use crate::creative_clicks::CreativeClicks;
use crate::creative_grid::CreativeGrid;
use crate::creative_pointer::{self, CreativePointer};
use crate::creative_screen_edit::CreativeScreenEdit;
use crate::creative_screen_input::{self, ScrollDrag, SearchPress};
use crate::creative_screen_plugin::CreativeContentSystems;
use crate::cursor_grab;
use crate::draw_gate::slot_view_changed;
use crate::follow_open_menu::follow_open_menu;
use crate::gesture_input::{self, GestureInput, MenuStacksView};
use crate::hover::Hover;
use crate::item_key_codes;
use crate::menu_background::container_backgrounds;
use crate::menu_input;
use crate::menu_screen;
use crate::menu_screen_kind::{MenuScreenKind, MenuScreens};
use crate::menu_stacks::MenuStacks;
use crate::search_input::SearchInput;
use crate::shown_drag_preview::ShownDragPreview;
use crate::wheel_notches;
use mcrs_minecraft_gui_atlas::StitchRequests;
use mcrs_minecraft_gui_render::GuiBatch;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::spawn_layer;
use mcrs_minecraft_gui_screen::CHAT_KEY;
use mcrs_minecraft_gui_screen::ScreenStack;

const INVENTORY: KeyCode = KeyCode::KeyE;

pub struct InventoryClicksPlugin;

impl Plugin for InventoryClicksPlugin {
    fn build(&self, app: &mut App) {
        if let Err(error) = app
            .try_register_required_components_with::<CreativeScreen, ScreenEntry>(|| ScreenEntry {
                replace: ScreenReplace::All,
            })
            .and_then(|()| {
                app.try_register_required_components_with::<CreativeScreen, EscapeRule>(|| {
                    EscapeRule::Refuse
                })
            })
            .and_then(|()| app.try_register_required_components::<CreativeScreen, ShowsFigure>())
        {
            error!("the creative inventory does not require its screen entry: {error}");
        }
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
                    click_in_menu.run_if(
                        any_with_component::<ContainerScreen>
                            .or_else(any_with_component::<CreativeScreen>),
                    ),
                )
                    .chain()
                    .after(ClientNetworkSystems::Receive)
                    .after(CreativeContentSystems)
                    .before(InventoryClientSet::Predict),
            )
            .add_observer(close_menu_screen)
            .add_observer(restart_on_open)
            .add_observer(restart_on_close)
            .add_systems(
                PostUpdate,
                (
                    place_container_figure.run_if(
                        resource_exists::<GuiSize>.and_then(
                            any_match_filter::<Added<ContainerScreen>>
                                .or_else(resource_changed::<GuiSize>),
                        ),
                    ),
                    close_under_another_screen.before(GuiPhase::Draw).run_if(
                        (any_with_component::<ContainerScreen>
                            .or_else(any_with_component::<CreativeScreen>))
                        .and_then(not(resource_equals(Screen::None))),
                    ),
                    (
                        container_draw,
                        crate::menu_item_tooltip::request_menu_item_tooltip
                            .run_if(resource_exists::<ItemTable>)
                            .run_if(not(any_with_component::<CreativeScreen>)),
                    )
                        .chain()
                        .in_set(GuiPhase::Draw)
                        .run_if(
                            resource_exists::<GuiBatch>.and_then(
                                layer_stale::<ContainerLayer>()
                                    .or_else(any_match_filter::<Added<ContainerScreen>>)
                                    .or_else(any_component_removed::<ContainerScreen>)
                                    .or_else(slot_view_changed())
                                    .or_else(any_component_removed::<MenuTitle>),
                            ),
                        ),
                ),
            )
            .add_systems(Startup, spawn_layer::<ContainerLayer>);
    }
}

#[derive(Clone, Debug)]
pub(crate) enum ScreenEvent {
    Press(MouseButton),
    Release(MouseButton),
    Key(Gesture),
    SelectSearchTab,
    Search(SearchInput),
    Close,
}

#[derive(Clone, Debug)]
struct QueuedEvent {
    event: ScreenEvent,
    hover: Hover,
    modifiers: Modifiers,
    at: Duration,
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PendingInput {
    #[default]
    Stale,
    Live,
}

#[derive(Default)]
struct ClickState {
    pointer: Option<DVec2>,
    events: VecDeque<QueuedEvent>,
    sent: Vec<MenuInput>,
    clicks: Vec<GestureClick>,
    preview: DragPreview,
    gesture: MenuGesture<ItemStack>,
    scroll: ScrollDrag,
    search: SearchPress,
}

#[derive(Clone, Debug)]
enum FrameEnd {
    Open,
    Closed,
    TabReleased(CreativeTabIndex),
    Search(SearchInput),
}

#[derive(SystemParam)]
struct Gestures<'w, 's> {
    mouse: MessageReader<'w, 's, MouseButtonInput>,
    keyboard: MessageReader<'w, 's, KeyboardInput>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    time: Res<'w, Time<Real>>,
}

#[derive(SystemParam)]
struct ScreenPointer<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    size: Res<'w, GuiSize>,
    pointer: Res<'w, GuiPointer>,
}

impl ScreenPointer<'_, '_> {
    fn position(&self) -> DVec2 {
        self.pointer.at()
    }

    fn creative(&self) -> CreativePointer {
        creative_pointer::creative_pointer(*self.size, *self.pointer)
    }

    fn notches(&self, wheel: &MouseWheel) -> f64 {
        let scale = (self.window.single()).map_or(1.0, |window| window.scale_factor());
        f64::from(wheel.y) * wheel_notches::notches_per_unit(wheel.unit, scale)
    }

    fn hover(&self, geometry: Option<MenuGeometry>, creative: Option<CreativeGrid>) -> Hover {
        let outside = Hover::Menu(Clicked::Outside);
        let size = *self.size;
        let pointer = self.pointer.point();
        if let Some(creative) = creative {
            return Hover::Creative(creative.hit(size.width, size.height, pointer));
        }
        let Some(geometry) = geometry else {
            return outside;
        };
        let corner = geometry.window(size.width, size.height);
        if geometry.is_inventory()
            && menu_screen::recipe_book_button(corner).contains_point(pointer)
        {
            Hover::RecipeBookButton
        } else {
            Hover::Menu(geometry.clicked_at(corner, pointer))
        }
    }
}

#[derive(SystemParam)]
struct LocalStacks<'w, 's> {
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static PlayerHolders,
            &'static Menus,
            Option<&'static Abilities>,
        ),
        With<Player>,
    >,
    menus: Query<'w, 's, (&'static MenuLayout, &'static MenuParts)>,
    holders: Query<'w, 's, &'static Slots>,
    screens: MenuScreens<'w, 's>,
}

#[derive(Clone, Copy)]
struct OpenMenu<'a> {
    viewer: Entity,
    creative: bool,
    holders: &'a PlayerHolders,
    layout: &'a MenuLayout,
    parts: &'a MenuParts,
}

impl<'a> OpenMenu<'a> {
    fn cursor(self) -> SlotRef {
        SlotRef {
            holder: self.holders.cursor,
            index: 0,
        }
    }

    fn viewer<'w, 's>(
        self,
        stacks: &'a MenuStacks,
        targets: Option<&'a MenuTargetView<'a>>,
        items: Option<&'a mut Stacks<'w, 's>>,
    ) -> Viewer<MenuStacksView<'a, 'w, 's>> {
        Viewer {
            menu: MenuStacksView {
                stacks,
                targets,
                items,
            },
            creative: self.creative,
        }
    }
}

impl LocalStacks<'_, '_> {
    fn player(&self) -> Option<Entity> {
        self.player.single().ok().map(|(entity, ..)| entity)
    }

    fn shown(&self) -> Option<MenuScreenKind> {
        let (_, _, menus, _) = self.player.single().ok()?;
        self.screens.shown(menus)
    }

    fn close_screens(&self, mut commands: Commands) {
        for screen in self.screens.iter() {
            MenuScreenKind::close(commands.entity(screen));
        }
    }

    fn open_menu(&self) -> Option<OpenMenu<'_>> {
        let (viewer, holders, menus, abilities) = self.player.single().ok()?;
        let menu = menus.open()?;
        let (layout, parts) = self.menus.get(menu).ok()?;
        Some(OpenMenu {
            viewer,
            creative: abilities.is_some_and(|abilities| abilities.instant_build),
            holders,
            layout,
            parts,
        })
    }

    fn collect_stacks(&self, open: OpenMenu, stacks: &mut MenuStacks) {
        stacks.collect(open.layout, open.parts, open.holders.cursor, |slot| {
            self.holders
                .get(slot.holder)
                .ok()?
                .get(usize::from(slot.index))
        });
    }
}

fn key_event(key: KeyCode) -> Option<ScreenEvent> {
    match key {
        INVENTORY | KeyCode::Escape => Some(ScreenEvent::Close),
        _ => item_key_codes::key_gesture(key).map(ScreenEvent::Key),
    }
}

fn follow_pointer(
    scroll: ScrollDrag,
    search: SearchPress,
    at: CreativePointer,
    tabs: &mut CreativeScreenEdit,
) {
    if scroll == ScrollDrag::Dragging {
        tabs.drag_scroll(at.top, at.mouse.y);
    }
    if matches!(search, SearchPress::Held(_)) {
        tabs.edit_search(&SearchInput::Drag, at);
    }
}

impl ClickState {
    fn reset(&mut self, gestures: &mut Gestures) {
        gestures.mouse.clear();
        gestures.keyboard.clear();
        gestures.wheel.clear();
        self.events.clear();
        self.pointer = None;
        self.gesture = MenuGesture::default();
        self.scroll = ScrollDrag::Idle;
        self.search = SearchPress::None;
    }

    fn is_idle(&self, gestures: &Gestures) -> bool {
        gestures.mouse.is_empty()
            && gestures.keyboard.is_empty()
            && gestures.wheel.is_empty()
            && self.events.is_empty()
            && !self.gesture.is_dragging()
            && self.scroll == ScrollDrag::Idle
            && !matches!(self.search, SearchPress::Held(_))
    }

    fn scroll(
        &mut self,
        wheel: &mut MessageReader<MouseWheel>,
        pointer: &ScreenPointer,
        creative: bool,
        tabs: &mut CreativeScreenEdit,
    ) -> PointerMotion {
        let notches: f64 = wheel.read().map(|wheel| pointer.notches(wheel)).sum();
        if creative && notches != 0.0 {
            tabs.wheel(notches);
        }
        let position = Some(pointer.position());
        if mem::replace(&mut self.pointer, position) == position {
            return PointerMotion::Still;
        }
        if creative {
            follow_pointer(self.scroll, self.search, pointer.creative(), tabs);
        }
        PointerMotion::Moved
    }

    fn collect(&mut self, gestures: &mut Gestures, hover: Hover, creative: Option<CreativeGrid>) {
        let mut searches = creative.is_some_and(CreativeGrid::searches);
        let key_modifiers = menu_input::modifiers(&gestures.keys);
        let modifiers = Modifiers {
            shift: gestures.keys.any_pressed(item_key_codes::SHIFT),
            control: gestures.keys.any_pressed(item_key_codes::CONTROL),
        };
        let at = gestures.time.elapsed();
        for event in gestures.mouse.read() {
            if gesture_input::gesture_button(event.button).is_some() {
                self.events.push_back(QueuedEvent {
                    event: match event.state {
                        ButtonState::Pressed => ScreenEvent::Press(event.button),
                        ButtonState::Released => ScreenEvent::Release(event.button),
                    },
                    hover,
                    modifiers,
                    at,
                });
            }
        }
        for event in gestures.keyboard.read() {
            if event.state != ButtonState::Pressed {
                continue;
            }
            let screen_event = match event.key_code {
                KeyCode::Escape => ScreenEvent::Close,
                _ if searches => ScreenEvent::Search(SearchInput::Key {
                    input: event.clone(),
                    modifiers: key_modifiers,
                }),
                CHAT_KEY if creative.is_some() => {
                    searches = true;
                    ScreenEvent::SelectSearchTab
                }
                code => match key_event(code) {
                    Some(screen_event) => screen_event,
                    None => continue,
                },
            };
            self.events.push_back(QueuedEvent {
                event: screen_event,
                hover,
                modifiers,
                at,
            });
        }
    }
}

fn drain_without_menu(events: &mut VecDeque<QueuedEvent>) -> FrameEnd {
    if (events.drain(..)).any(|queued| matches!(queued.event, ScreenEvent::Close)) {
        FrameEnd::Closed
    } else {
        FrameEnd::Open
    }
}

fn play(
    frame: &mut GestureInput,
    events: &mut VecDeque<QueuedEvent>,
    scroll: &mut ScrollDrag,
    search: &mut SearchPress,
) -> FrameEnd {
    while let Some(queued) = events.pop_front() {
        let sent = frame.sent.len();
        let QueuedEvent {
            event,
            hover,
            modifiers,
            at,
        } = queued;
        if matches!(event, ScreenEvent::Release(MouseButton::Left)) {
            *scroll = ScrollDrag::Idle;
            if let SearchPress::Held(pressed) = *search {
                *search = SearchPress::Released(pressed);
            }
            if let Some(tab) = hover.tab() {
                return select_tab(frame, scroll, tab);
            }
        }
        match event {
            ScreenEvent::Close => {
                events.clear();
                return FrameEnd::Closed;
            }
            ScreenEvent::SelectSearchTab => {
                return select_tab(frame, scroll, CreativeTabIndex::SEARCH);
            }
            ScreenEvent::Press(button) => {
                if button == MouseButton::Left
                    && matches!(hover, Hover::Creative(CreativeHit::ScrollBar))
                    && frame.grid.is_some_and(CreativeGrid::can_scroll)
                {
                    *scroll = ScrollDrag::Dragging;
                }
                frame.press(button, at, hover, modifiers);
                if button == MouseButton::Left {
                    if matches!(hover, Hover::Creative(CreativeHit::SearchBox)) {
                        return FrameEnd::Search(creative_screen_input::search_press(
                            search, at, modifiers,
                        ));
                    }
                    *search = SearchPress::None;
                }
                if matches!(hover, Hover::Creative(CreativeHit::GridSlot(_)))
                    && frame.grid.is_some_and(CreativeGrid::searches)
                {
                    return FrameEnd::Search(SearchInput::SelectAll);
                }
            }
            ScreenEvent::Release(button) => {
                frame.release(button, hover, modifiers);
            }
            ScreenEvent::Key(gesture) => {
                frame.click(hover, gesture, modifiers);
            }
            ScreenEvent::Search(input) => {
                if !creative_screen_input::swaps_from_search(frame, &input, hover, modifiers) {
                    return FrameEnd::Search(input);
                }
            }
        }
        if frame.sent.len() > sent {
            break;
        }
    }
    FrameEnd::Open
}

fn select_tab(
    frame: &mut GestureInput,
    scroll: &mut ScrollDrag,
    tab: CreativeTabIndex,
) -> FrameEnd {
    *scroll = ScrollDrag::Idle;
    frame.skip_release();
    FrameEnd::TabReleased(tab)
}

fn restart_on_open(
    event: On<Add<(ContainerScreen, CreativeScreen)>>,
    kinds: Query<(Has<ContainerScreen>, Has<CreativeScreen>)>,
    mut input: ResMut<PendingInput>,
) {
    if kinds.get(event.entity) != Ok((true, true)) {
        input.set_if_neq(PendingInput::Stale);
    }
}

fn restart_on_close(
    event: On<Remove<(ContainerScreen, CreativeScreen)>>,
    kinds: Query<(Has<ContainerScreen>, Has<CreativeScreen>)>,
    mut input: ResMut<PendingInput>,
    mut drag_preview: ResMut<ShownDragPreview>,
) {
    if kinds.get(event.entity) != Ok((true, true)) {
        input.set_if_neq(PendingInput::Stale);
        drag_preview.set_if_neq(ShownDragPreview::default());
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

type Outputs<'w, 's> = (
    Commands<'w, 's>,
    Query<'w, 's, &'static mut CursorOptions, With<PrimaryWindow>>,
    MessageWriter<'w, MenuInput>,
    ResMut<'w, ShownDragPreview>,
    CreativeScreenEdit<'w>,
    ResMut<'w, PendingInput>,
);

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only when the player copies or cuts the selected search text"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(1))]
fn click_in_menu(
    mut gestures: Gestures,
    pointer: ScreenPointer,
    stacks: LocalStacks,
    mut items: Option<Stacks>,
    mut world_and_outputs: ParamSet<((Option<MenuTargets>, CreativeClicks), Outputs)>,
    mut state: Local<ClickState>,
    mut menu_stacks: Local<MenuStacks>,
) {
    let (_, _, _, mut drag_preview, _, mut input) = world_and_outputs.p1();
    let screen = stacks.shown();
    if *input == PendingInput::Stale || screen.is_none() {
        state.reset(&mut gestures);
        drag_preview.set_if_neq(ShownDragPreview::default());
        input.set_if_neq(PendingInput::Live);
        return;
    }
    if state.is_idle(&gestures) {
        return;
    }
    let open = stacks.open_menu();
    let geometry = open.and_then(|open| MenuGeometry::of_layout(open.layout));
    let shown = screen == Some(MenuScreenKind::Creative);
    let clicks = world_and_outputs.p0().1;
    let creative = clicks.grid().filter(|_| shown);
    let hover = pointer.hover(geometry, creative);
    state.collect(&mut gestures, hover, creative);
    let mut tabs = world_and_outputs.p1().4;
    let motion = state.scroll(&mut gestures.wheel, &pointer, shown, &mut tabs);
    let ClickState {
        events,
        sent,
        clicks,
        preview,
        gesture,
        scroll,
        search,
        ..
    } = &mut *state;
    sent.clear();
    let end = match open {
        Some(open) => {
            stacks.collect_stacks(open, &mut menu_stacks);
            let mut followed = false;
            loop {
                let (mut targets, creative) = world_and_outputs.p0();
                let view =
                    (targets.as_mut()).and_then(|targets| targets.read(open.viewer, open.cursor()));
                let mut frame = GestureInput {
                    frame: GestureFrame {
                        viewer: open.viewer(&menu_stacks, view.as_ref(), items.as_mut()),
                        gesture: &mut *gesture,
                        sent: &mut *clicks,
                    },
                    viewer: open.viewer,
                    grid: creative.grid().filter(|_| shown),
                    sent: &mut *sent,
                };
                if !mem::replace(&mut followed, true) {
                    frame.follow_pointer(hover, motion, preview);
                }
                let end = play(&mut frame, events, scroll, search);
                frame.project_preview(preview);
                let FrameEnd::Search(input) = end else {
                    break end;
                };
                (world_and_outputs.p1().4).edit_search(&input, pointer.creative());
                if !sent.is_empty() {
                    break FrameEnd::Open;
                }
            }
        }
        None => {
            *gesture = MenuGesture::default();
            preview.clear();
            drain_without_menu(events)
        }
    };
    let (mut commands, mut cursor, mut inputs, mut drag_preview, mut tabs, _) =
        world_and_outputs.p1();
    for input in sent.drain(..) {
        inputs.write(input);
    }
    if let FrameEnd::TabReleased(tab) = end {
        tabs.select(tab);
    }
    if matches!(end, FrameEnd::Closed) {
        *scroll = ScrollDrag::Idle;
        preview.clear();
        if let Some(player) = stacks.player() {
            inputs.write(MenuInput {
                viewer: player,
                action: MenuAction::Close,
            });
        }
        stacks.close_screens(commands.reborrow());
        if let Ok(mut cursor) = cursor.single_mut() {
            cursor_grab::grab(&mut cursor, true);
        }
        *gesture = MenuGesture::default();
    }
    if *drag_preview.preview() != *preview {
        drag_preview.show(preview);
    }
}

#[cfg(test)]
mod tests {
    use bevy::window::CursorGrabMode;
    use mcrs_minecraft_engine_inventory_menu::MenuOf;
    use mcrs_minecraft_game_mode::GameMode;
    use mcrs_minecraft_gui_screen::{EscapeRule, GuiScreenPlugin, TopScreen};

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
}
