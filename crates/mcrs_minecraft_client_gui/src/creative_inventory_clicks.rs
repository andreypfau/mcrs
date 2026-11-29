use core::time::Duration;

use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use mcrs_minecraft_client_widget::KeyModifiers;
use mcrs_minecraft_container_click::Clicked;
use mcrs_minecraft_container_gesture::{Modifiers, PointerMotion};
use mcrs_minecraft_engine_inventory_click::MenuTargets;
use mcrs_minecraft_engine_item::Stacks;
use mcrs_minecraft_gui_screen::CHAT_KEY;
use mcrs_minecraft_inventory_client::InventoryClientSet;
use mcrs_minecraft_menu_geometry::{CreativeHit, CreativeTabIndex};

use crate::click_state::{
    self, ClickOutputs, ClickState, FrameEnd, Gestures, InventoryClickSystems, LocalStacks,
    PendingInput, ScreenEvent, ScreenInput, ScreenPointer,
};
use crate::creative_clicks::CreativeClicks;
use crate::creative_grid::CreativeGrid;
use crate::creative_pointer::{self, CreativePointer};
use crate::creative_screen_edit::CreativeScreenEdit;
use crate::creative_screen_input::{self, ScrollDrag, SearchPress};
use crate::gesture_input::{GestureInput, MenuStacksView};
use crate::hover::Hover;
use crate::menu_screen_kind::{self, MenuScreenKind};
use crate::menu_stacks::MenuStacks;
use crate::search_input::SearchInput;

pub(crate) struct CreativeInventoryClicksPlugin;

impl Plugin for CreativeInventoryClicksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            click_in_creative_menu
                .run_if(resource_exists::<PendingInput>)
                .run_if(menu_screen_kind::any_menu_screen)
                .after(InventoryClickSystems)
                .before(InventoryClientSet::Predict),
        );
    }
}

#[derive(Clone, Debug)]
enum CreativeEvent {
    Screen(ScreenEvent),
    SelectSearchTab,
    Search(SearchInput),
}

impl From<ScreenEvent> for CreativeEvent {
    fn from(event: ScreenEvent) -> Self {
        Self::Screen(event)
    }
}

impl ScreenInput for CreativeEvent {
    fn closes(&self) -> bool {
        matches!(self, Self::Screen(ScreenEvent::Close))
    }
}

#[derive(Clone, Debug)]
enum CreativeEnd {
    TabReleased(CreativeTabIndex),
    Search(SearchInput),
}

#[derive(Clone, Copy, Debug, Default)]
struct CreativePress {
    scroll: ScrollDrag,
    search: SearchPress,
}

impl CreativePress {
    fn is_idle(self) -> bool {
        self.scroll == ScrollDrag::Idle && !matches!(self.search, SearchPress::Held(_))
    }

    fn close(&mut self) {
        self.scroll = ScrollDrag::Idle;
    }

    fn follow_pointer(self, at: CreativePointer, tabs: &mut CreativeScreenEdit) {
        if self.scroll == ScrollDrag::Dragging {
            tabs.drag_scroll(at.top, at.mouse.y);
        }
        if matches!(self.search, SearchPress::Held(_)) {
            tabs.edit_search(&SearchInput::Drag, at);
        }
    }

    fn select_tab(
        &mut self,
        frame: &mut GestureInput,
        tab: CreativeTabIndex,
    ) -> FrameEnd<CreativeEnd> {
        self.scroll = ScrollDrag::Idle;
        frame.skip_release();
        FrameEnd::Other(CreativeEnd::TabReleased(tab))
    }

    fn play(
        &mut self,
        frame: &mut GestureInput,
        event: CreativeEvent,
        hover: Hover,
        modifiers: Modifiers,
        at: Duration,
    ) -> Option<FrameEnd<CreativeEnd>> {
        if matches!(
            event,
            CreativeEvent::Screen(ScreenEvent::Release(MouseButton::Left))
        ) {
            self.scroll = ScrollDrag::Idle;
            if let SearchPress::Held(pressed) = self.search {
                self.search = SearchPress::Released(pressed);
            }
            if let Some(tab) = hover.tab() {
                return Some(self.select_tab(frame, tab));
            }
        }
        match event {
            CreativeEvent::SelectSearchTab => {
                Some(self.select_tab(frame, CreativeTabIndex::SEARCH))
            }
            CreativeEvent::Screen(ScreenEvent::Press(button)) => {
                self.press(frame, button, hover, modifiers, at)
            }
            CreativeEvent::Screen(event) => {
                click_state::play_screen_event(frame, event, hover, modifiers, at)
            }
            CreativeEvent::Search(input) => {
                (!creative_screen_input::swaps_from_search(frame, &input, hover, modifiers))
                    .then_some(FrameEnd::Other(CreativeEnd::Search(input)))
            }
        }
    }

    fn press(
        &mut self,
        frame: &mut GestureInput,
        button: MouseButton,
        hover: Hover,
        modifiers: Modifiers,
        at: Duration,
    ) -> Option<FrameEnd<CreativeEnd>> {
        if button == MouseButton::Left
            && matches!(hover, Hover::Creative(CreativeHit::ScrollBar))
            && frame.grid.is_some_and(CreativeGrid::can_scroll)
        {
            self.scroll = ScrollDrag::Dragging;
        }
        frame.press(button, at, hover, modifiers);
        if button == MouseButton::Left {
            if matches!(hover, Hover::Creative(CreativeHit::SearchBox)) {
                return Some(FrameEnd::Other(CreativeEnd::Search(
                    creative_screen_input::search_press(&mut self.search, at, modifiers),
                )));
            }
            self.search = SearchPress::None;
        }
        (matches!(hover, Hover::Creative(CreativeHit::GridSlot(_)))
            && frame.grid.is_some_and(CreativeGrid::searches))
        .then_some(FrameEnd::Other(CreativeEnd::Search(SearchInput::SelectAll)))
    }
}

fn creative_key(
    input: &KeyboardInput,
    searches: &mut bool,
    modifiers: KeyModifiers,
) -> Option<CreativeEvent> {
    match input.key_code {
        KeyCode::Escape => Some(CreativeEvent::Screen(ScreenEvent::Close)),
        _ if *searches => Some(CreativeEvent::Search(SearchInput::Key {
            input: input.clone(),
            modifiers,
        })),
        CHAT_KEY => {
            *searches = true;
            Some(CreativeEvent::SelectSearchTab)
        }
        code => click_state::key_event(code).map(CreativeEvent::Screen),
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates the copied or cut search text and the search query of the creative screen"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(4))]
fn click_in_creative_menu(
    mut gestures: Gestures,
    pointer: ScreenPointer,
    stacks: LocalStacks,
    mut items: Option<Stacks>,
    mut world_and_outputs: ParamSet<(
        (Option<MenuTargets>, CreativeClicks),
        (ClickOutputs, CreativeScreenEdit),
    )>,
    mut state: Local<ClickState<CreativeEvent>>,
    mut press: Local<CreativePress>,
    mut menu_stacks: Local<MenuStacks>,
) {
    if stacks.clicked() != Some(MenuScreenKind::Creative) {
        state.reset(&mut gestures);
        *press = CreativePress::default();
        return;
    }
    if state.restart_if_stale(&mut gestures, &mut world_and_outputs.p1().0) {
        *press = CreativePress::default();
        return;
    }
    if state.is_idle(&gestures) && press.is_idle() {
        return;
    }
    let open = stacks.open_menu();
    let (size, gui_pointer) = (pointer.size(), pointer.gui_pointer());
    let at = creative_pointer::creative_pointer(size, gui_pointer);
    let clicks = world_and_outputs.p0().1;
    let grid = clicks.grid();
    let hover = match grid {
        Some(grid) => Hover::Creative(grid.hit(size.width, size.height, gui_pointer.point())),
        None => Hover::Menu(Clicked::Outside),
    };
    let mut searches = grid.is_some_and(CreativeGrid::searches);
    let key_modifiers = gestures.key_modifiers();
    state.collect(&mut gestures, hover, |input| {
        creative_key(input, &mut searches, key_modifiers)
    });
    let notches = gestures.wheel_notches(&pointer);
    let mut tabs = world_and_outputs.p1().1;
    if notches != 0.0 {
        tabs.wheel(notches);
    }
    let motion = state.move_pointer(&pointer);
    if motion == PointerMotion::Moved {
        press.follow_pointer(at, &mut tabs);
    }
    let end = match open {
        Some(open) => {
            stacks.collect_stacks(open, &mut menu_stacks);
            let mut motion = Some(motion);
            loop {
                let (mut targets, clicks) = world_and_outputs.p0();
                let view = open.read_targets(targets.as_mut());
                let menu = MenuStacksView {
                    stacks: &menu_stacks,
                    targets: view.as_ref(),
                    items: items.as_mut(),
                };
                let grid = clicks.grid();
                let end = state.run_frame(
                    open,
                    menu,
                    |frame, viewer, sent| GestureInput {
                        frame,
                        viewer,
                        grid,
                        sent,
                    },
                    hover,
                    motion.take(),
                    |frame, event, hover, modifiers, at| {
                        press.play(frame, event, hover, modifiers, at)
                    },
                );
                let FrameEnd::Other(CreativeEnd::Search(input)) = end else {
                    break end;
                };
                (world_and_outputs.p1().1).edit_search(&input, at);
                if state.has_sent() {
                    break FrameEnd::Open;
                }
            }
        }
        None => state.drain_without_menu(),
    };
    if matches!(end, FrameEnd::Closed) {
        press.close();
    }
    let (mut outputs, mut tabs) = world_and_outputs.p1();
    if let Some(CreativeEnd::TabReleased(tab)) = state.finish(end, &stacks, &mut outputs) {
        tabs.select(tab);
    }
}
