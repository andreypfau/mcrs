use crate::click_mode::ClickMode;
use crate::closed::Closed;
use crate::command_input::{CommandInput, Context, Highlight, Hint, MenuKey, Request, RequestIds};
use crate::entries::Tooltip;
use crate::history::{History, Recall};
use crate::history_change::HistoryChange;
use crate::input_style::InputStyle;
use crate::key::Key;
use crate::outcome::Outcome;
use crate::outgoing::Outgoing;
use crate::signing::Signing;
use crate::style_click::StyleClick;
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
    pub fn open<L: VanillaLookup>(
        &mut self,
        initial: &str,
        style: InputStyle,
        now_ms: u64,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) {
        self.edit.set(initial);
        self.edit.focus(now_ms);
        self.recall = Recall::default();
        self.draft = style == InputStyle::Draft;
        self.commands.hide_list();
        self.refresh_quiet(cx, request_ids);
    }

    pub fn take_request(&mut self) -> Option<Request> {
        self.request.take()
    }

    pub fn input(&self) -> &str {
        self.edit.text()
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
        self.commands.ghost(self.edit.text())
    }

    pub fn has_suggestions(&self) -> bool {
        self.commands.has_menu()
    }

    pub fn suggestion_len(&self) -> usize {
        self.commands.menu_len()
    }

    pub fn suggestion_offset(&self) -> usize {
        self.commands.menu_offset()
    }

    pub fn suggestion_start(&self) -> Option<usize> {
        self.commands.menu_start()
    }

    pub fn selected_suggestion(&self) -> Option<usize> {
        self.commands.menu_selected()
    }

    pub fn suggestion_texts(&self) -> impl Iterator<Item = &str> {
        self.commands.menu_texts()
    }

    pub fn suggestion_rows(&self) -> impl Iterator<Item = (usize, &str)> {
        self.commands.menu_rows()
    }

    pub fn suggestion_tooltip(&self) -> Option<&Tooltip> {
        self.commands.menu_tooltip()
    }

    pub fn scroll_suggestions(&mut self, step: isize) {
        self.commands.scroll_menu(step);
    }

    pub fn hover_suggestion(&mut self, index: usize) {
        self.commands.hover_menu(index);
    }

    pub fn click_suggestion<L: VanillaLookup>(
        &mut self,
        index: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        if self.commands.click_menu(index) {
            self.insert_suggestion(cx, request_ids)
        } else {
            Outcome::Ignored
        }
    }

    pub fn reply_suggestions<L: VanillaLookup>(
        &mut self,
        id: i32,
        start: usize,
        length: usize,
        suggestions: &[CommandSuggestion<'_>],
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> bool {
        self.commands
            .reply(id, start, length, suggestions, cx, request_ids)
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
        self.commands.hint_start()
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
        self.commands.highlights_for(self.edit.text())
    }

    fn note(&mut self, request: Option<Request>) {
        if let Some(request) = request {
            self.request = Some(request);
        }
    }

    fn refresh_typing<L: VanillaLookup>(
        &mut self,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) {
        let request =
            self.commands
                .refresh_typing(self.edit.text(), self.edit.caret(), cx, request_ids);
        self.note(request);
    }

    fn refresh_quiet<L: VanillaLookup>(
        &mut self,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) {
        let request =
            self.commands
                .refresh_quiet(self.edit.text(), self.edit.caret(), cx, request_ids);
        self.note(request);
    }

    fn changed<L: VanillaLookup>(
        &mut self,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        self.draft = false;
        self.refresh_typing(cx, request_ids);
        Outcome::Handled
    }

    pub fn type_text<L: VanillaLookup>(
        &mut self,
        text: &str,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        self.edited(|edit| edit.insert(text), cx, request_ids)
    }

    pub fn click_style<L: VanillaLookup, I: TextTypes>(
        &mut self,
        style: StyleClick<'_, I>,
        mode: ClickMode,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        match (mode, style.insertion, style.event) {
            (ClickMode::Shift, Some(insertion), _) => self.type_text(insertion, cx, request_ids),
            (ClickMode::Plain, _, Some(ClickEvent::SuggestCommand { command })) => {
                self.edit.set(command);
                self.changed(cx, request_ids)
            }
            _ => Outcome::Ignored,
        }
    }

    pub fn insert_suggestion<L: VanillaLookup>(
        &mut self,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        let Some(insertion) = self.commands.begin_insert(&mut self.sent) else {
            return Outcome::Ignored;
        };
        self.edit.set(&self.sent);
        self.edit.set_caret(insertion.caret, Anchor::Move);
        let request = self.commands.refresh_after_insert(
            self.edit.text(),
            self.edit.caret(),
            cx,
            request_ids,
        );
        self.note(request);
        self.commands.finish_insert(&insertion);
        Outcome::Handled
    }

    fn list_key<L: VanillaLookup>(
        &mut self,
        key: Key,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Option<Outcome> {
        match self.commands.menu_key(key) {
            MenuKey::Ignored => None,
            MenuKey::Handled => Some(Outcome::Handled),
            MenuKey::Insert => Some(self.insert_suggestion(cx, request_ids)),
        }
    }

    pub fn key<L: VanillaLookup>(
        &mut self,
        key: Key,
        history: &mut History,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        if let Some(outcome) = self.list_key(key, cx, request_ids) {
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
                self.changed(cx, request_ids)
            }
            Key::Escape => Outcome::Closed(Closed::Escape),
            Key::Backspace { step } => self.edited(|edit| edit.backspace(step), cx, request_ids),
            Key::Delete { step } => self.edited(|edit| edit.delete(step), cx, request_ids),
            Key::Cut => {
                let selected = self.edit.selected().to_owned();
                if self.edit.cut() {
                    self.changed(cx, request_ids);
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
            Key::Up => self.recall(-1, history, cx, request_ids),
            Key::Down => self.recall(1, history, cx, request_ids),
        }
    }

    fn edited<L: VanillaLookup>(
        &mut self,
        edit: impl FnOnce(&mut EditBox) -> bool,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Outcome {
        if edit(&mut self.edit) {
            self.changed(cx, request_ids)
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
        request_ids: &mut RequestIds,
    ) -> Outcome {
        let Some(text) = self.recall.step(delta, history, self.edit.text()) else {
            return Outcome::Ignored;
        };
        self.edit.set(text);
        self.draft = false;
        self.refresh_quiet(cx, request_ids);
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
