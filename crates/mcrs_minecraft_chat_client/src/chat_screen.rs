use crate::click_mode::ClickMode;
use crate::closed::Closed;
use crate::command_input::{CommandInput, Context, Highlight, Hint, Request, RequestIds};
use crate::history::{History, Recall};
use crate::history_change::HistoryChange;
use crate::input_style::InputStyle;
use crate::key::Key;
use crate::outcome::Outcome;
use crate::outgoing::Outgoing;
use crate::signing::Signing;
use crate::style_click::StyleClick;
use crate::suggestion_menu::SuggestionMenu;
use crate::tab_direction::TabDirection;
use mcrs_command::Span;
use mcrs_minecraft_chat::{MAX_INPUT, normalize};
use mcrs_minecraft_client_widget::{
    Anchor, EditBox, EditBoxFrame, EditBoxLook, EditBoxPart, EditBoxRun, GuiRect, LengthUnit,
};
use mcrs_minecraft_command_argument_vanilla::VanillaLookup;
use mcrs_minecraft_protocol_game::CommandSuggestion;
use mcrs_minecraft_protocol_game::text::{ClickEvent, TextTypes};
use mcrs_minecraft_wire::utf16_len;
use std::ops::Range;

#[derive(Debug)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct ChatScreen {
    edit: EditBox,
    recall: Recall,
    draft: bool,
    commands: CommandInput,
    sent: String,
    request: Option<Request>,
}

impl Default for ChatScreen {
    fn default() -> Self {
        let mut edit = EditBox::new(EditBoxLook::Chat);
        edit.set_max_length(MAX_INPUT, LengthUnit::Characters);
        Self {
            edit,
            recall: Recall::default(),
            draft: false,
            commands: CommandInput::default(),
            sent: String::new(),
            request: None,
        }
    }
}

impl ChatScreen {
    #[must_use]
    pub fn with_request_ids(request_ids: RequestIds) -> Self {
        Self {
            commands: CommandInput::with_request_ids(request_ids),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn request_ids(&self) -> RequestIds {
        self.commands.request_ids()
    }

    pub fn open<L: VanillaLookup>(
        &mut self,
        initial: &str,
        style: InputStyle,
        now_ms: u64,
        cx: &Context<'_, L>,
    ) {
        self.edit.set(initial);
        self.edit.focus(now_ms);
        self.recall = Recall::default();
        self.draft = style == InputStyle::Draft;
        self.commands.auto = false;
        self.commands.hide_list();
        self.refresh(cx);
    }

    pub fn take_request(&mut self) -> Option<Request> {
        self.request.take()
    }

    pub fn input(&self) -> &str {
        self.edit.text()
    }

    pub fn selected_input(&self) -> &str {
        self.edit.selected()
    }

    pub fn next_blink_ms(&self, now_ms: u64) -> Option<u64> {
        self.edit.next_blink_ms(now_ms)
    }

    pub fn draw_input<'a, H>(
        &'a self,
        frame: EditBoxFrame<'a, H>,
        width: &impl Fn(&str) -> i32,
        runs: &[EditBoxRun],
        out: &mut impl FnMut(EditBoxPart<'a, H>),
    ) {
        self.edit.draw(frame, width, runs, out);
    }

    pub fn ghost_suggestion(&self) -> Option<&str> {
        self.commands
            .list()
            .and_then(|list| list.ghost(self.edit.text()))
    }

    pub fn suggestion_list(&self) -> Option<&SuggestionMenu> {
        self.commands.list()
    }

    pub fn scroll_suggestions(&mut self, step: isize) {
        if let Some(list) = self.commands.list_mut() {
            list.scroll(step);
        }
    }

    pub fn hover_suggestion(&mut self, index: usize) {
        if let Some(list) = self.commands.list_mut()
            && list.selected() != index
        {
            list.select(index as isize);
        }
    }

    pub fn click_suggestion<L: VanillaLookup>(
        &mut self,
        index: usize,
        cx: &Context<'_, L>,
    ) -> Outcome {
        match self.commands.list_mut() {
            Some(list) if index < list.len() => {
                list.select(index as isize);
                self.insert_suggestion(cx)
            }
            _ => Outcome::Ignored,
        }
    }

    pub fn reply_suggestions<L: VanillaLookup>(
        &mut self,
        id: i32,
        start: usize,
        length: usize,
        suggestions: &[CommandSuggestion<'_>],
        cx: &Context<'_, L>,
    ) -> bool {
        self.commands.reply(id, start, length, suggestions, cx)
    }

    pub fn hints(&self) -> &[Hint] {
        self.commands.hints()
    }

    pub fn hinted_input(&self) -> &str {
        self.commands.input()
    }

    pub fn usage_text(&self, range: Range<usize>) -> &str {
        self.commands.usage_text(range)
    }

    pub fn hint_start(&self) -> Option<usize> {
        self.commands
            .is_command()
            .then(|| self.commands.suggestions().range().start)
    }

    pub fn click_input(
        &mut self,
        rect: GuiRect,
        x: f64,
        anchor: Anchor,
        width: &impl Fn(&str) -> i32,
    ) {
        self.edit.click(rect, x, anchor, width);
    }

    pub fn select_input_word(&mut self, rect: GuiRect, x: f64, width: &impl Fn(&str) -> i32) {
        self.edit.select_word(rect, x, width);
    }

    pub fn drag_input(&mut self, rect: GuiRect, x: f64, width: &impl Fn(&str) -> i32) {
        self.edit.drag(rect, x, width);
    }

    pub fn scroll_input(&mut self, rect: GuiRect, width: &impl Fn(&str) -> i32) {
        self.edit.scroll(rect, width);
    }

    pub fn is_draft(&self) -> bool {
        self.draft
    }

    pub fn command_highlights(&self) -> Option<&[(Span, Highlight)]> {
        (self.commands.is_command() && self.commands.input() == self.edit.text())
            .then(|| self.commands.highlights())
    }

    fn refresh<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) {
        if let Some(request) = self
            .commands
            .refresh(self.edit.text(), self.edit.caret(), cx)
        {
            self.request = Some(request);
        }
    }

    fn changed<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) -> Outcome {
        self.draft = false;
        self.commands.auto = true;
        self.refresh(cx);
        Outcome::Handled
    }

    pub fn type_text<L: VanillaLookup>(&mut self, text: &str, cx: &Context<'_, L>) -> Outcome {
        self.edited(|edit| edit.insert(text), cx)
    }

    pub fn click_style<L: VanillaLookup, I: TextTypes>(
        &mut self,
        style: StyleClick<'_, I>,
        mode: ClickMode,
        cx: &Context<'_, L>,
    ) -> Outcome {
        match (mode, style.insertion, style.event) {
            (ClickMode::Shift, Some(insertion), _) => self.type_text(insertion, cx),
            (ClickMode::Plain, _, Some(ClickEvent::SuggestCommand { command })) => {
                self.edit.set(command);
                self.changed(cx)
            }
            _ => Outcome::Ignored,
        }
    }

    pub fn insert_suggestion<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) -> Outcome {
        let Some(list) = self.commands.list() else {
            return Outcome::Ignored;
        };
        let caret = list.result_caret();
        let selected = list.selected() as isize;
        self.sent.clear();
        self.sent.push_str(list.result());
        self.edit.set(&self.sent);
        self.edit.set_caret(caret, Anchor::Move);
        if let Some(request) =
            self.commands
                .refresh_after_insert(self.edit.text(), self.edit.caret(), cx)
        {
            self.request = Some(request);
        }
        if let Some(list) = self.commands.list_mut() {
            list.select(selected);
            list.cycle = true;
        }
        Outcome::Handled
    }

    fn list_key<L: VanillaLookup>(&mut self, key: Key, cx: &Context<'_, L>) -> Option<Outcome> {
        let list = self.commands.list_mut()?;
        match key {
            Key::Up => {
                list.step(-1);
                list.cycle = false;
            }
            Key::Down => {
                list.step(1);
                list.cycle = false;
            }
            Key::Tab { direction } => {
                if list.cycle {
                    list.step(match direction {
                        TabDirection::Forward => 1,
                        TabDirection::Backward => -1,
                    });
                }
                return Some(self.insert_suggestion(cx));
            }
            Key::Escape => self.commands.hide_list(),
            _ => return None,
        }
        Some(Outcome::Handled)
    }

    pub fn key<L: VanillaLookup>(
        &mut self,
        key: Key,
        history: &mut History,
        cx: &Context<'_, L>,
    ) -> Outcome {
        if let Some(outcome) = self.list_key(key, cx) {
            return outcome;
        }
        match key {
            Key::Tab { .. } => {
                if self.commands.show_list() {
                    Outcome::Handled
                } else {
                    Outcome::Ignored
                }
            }
            Key::Backspace { .. } if self.draft => {
                self.edit.set("");
                self.changed(cx)
            }
            Key::Escape => Outcome::Closed(Closed::Escape),
            Key::Backspace { step } => self.edited(|edit| edit.backspace(step), cx),
            Key::Delete { step } => self.edited(|edit| edit.delete(step), cx),
            Key::Cut => {
                let selected = self.edit.selected().to_owned();
                if self.edit.cut() {
                    self.changed(cx);
                    Outcome::Copy(selected)
                } else {
                    Outcome::Ignored
                }
            }
            Key::Copy if self.edit.selected().is_empty() => Outcome::Ignored,
            Key::Copy => Outcome::Copy(self.edit.selected().to_owned()),
            Key::Left { step, anchor } => self.moved(|edit| edit.left(step, anchor)),
            Key::Right { step, anchor } => self.moved(|edit| edit.right(step, anchor)),
            Key::Home { anchor } => self.moved(|edit| edit.home(anchor)),
            Key::End { anchor } => self.moved(|edit| edit.end(anchor)),
            Key::SelectAll => self.moved(EditBox::select_all),
            Key::Enter => self.enter(history, cx),
            Key::PageUp => Outcome::Page(1),
            Key::PageDown => Outcome::Page(-1),
            Key::Up => self.recall(-1, history, cx),
            Key::Down => self.recall(1, history, cx),
        }
    }

    fn edited<L: VanillaLookup>(
        &mut self,
        edit: impl FnOnce(&mut EditBox) -> bool,
        cx: &Context<'_, L>,
    ) -> Outcome {
        if edit(&mut self.edit) {
            self.changed(cx)
        } else {
            Outcome::Ignored
        }
    }

    fn moved(&mut self, edit: impl FnOnce(&mut EditBox)) -> Outcome {
        edit(&mut self.edit);
        Outcome::Handled
    }

    fn recall<L: VanillaLookup>(
        &mut self,
        delta: isize,
        history: &History,
        cx: &Context<'_, L>,
    ) -> Outcome {
        let Some(text) = self.recall.step(delta, history, self.edit.text()) else {
            return Outcome::Ignored;
        };
        self.edit.set(text);
        self.draft = false;
        self.commands.auto = false;
        self.refresh(cx);
        Outcome::Handled
    }

    fn blocked<L: VanillaLookup>(&self, cx: &Context<'_, L>) -> bool {
        let input = self.edit.text();
        if input.starts_with('/') {
            !cx.abilities.send_commands
                || (self.commands.has_message() && !cx.abilities.send_messages)
        } else {
            !input.trim().is_empty() && !cx.abilities.send_messages
        }
    }

    fn enter<L: VanillaLookup>(&mut self, history: &mut History, cx: &Context<'_, L>) -> Outcome {
        if self.blocked(cx) {
            return Outcome::Handled;
        }
        normalize(self.edit.text(), &mut self.sent);
        if self.sent.is_empty() {
            return Outcome::Closed(Closed::Sent {
                send: None,
                history: HistoryChange::Unchanged,
            });
        }
        if !self.sent.starts_with('/') && utf16_len(&self.sent) > MAX_INPUT {
            return Outcome::Handled;
        }
        let history = if history.add(&self.sent) {
            HistoryChange::Changed
        } else {
            HistoryChange::Unchanged
        };
        let send = match self.sent.strip_prefix('/') {
            Some(line) => Outgoing::Command {
                line: line.to_owned(),
                signing: if self.commands.line_has_message(line, cx) {
                    Signing::Signed
                } else {
                    Signing::Unsigned
                },
            },
            None => Outgoing::Chat(self.sent.clone()),
        };
        Outcome::Closed(Closed::Sent {
            send: Some(send),
            history,
        })
    }
}
