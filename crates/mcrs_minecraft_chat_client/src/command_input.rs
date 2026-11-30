use crate::abilities::ChatAbilities;
use crate::entries::{Entries, Tooltip, is_separator};
use crate::key::Key;
use crate::suggestion_menu::SuggestionMenu;
use mcrs_command::Span;
use mcrs_command::{
    ArgumentSet, Node, NodeId, NodeKind, ParseResult, ParseScratch, Presence, Suggestion,
    SuggestionBuilder, SuggestionList, SuggestionParent, SuggestionText, UsageDepth,
    starts_with_ignore_case,
};
use mcrs_minecraft_command::{Source, text_matches};
use mcrs_minecraft_command_argument_vanilla::{
    ArgumentError, ClientGraph, CommandSyntaxError, VanillaLookup,
};
use mcrs_minecraft_item::ItemHoverMap;
use mcrs_minecraft_protocol_game::CommandSuggestion;
use mcrs_minecraft_protocol_game::text::{RawText, Text};
use mcrs_minecraft_wire::utf16_byte_offset;
use std::mem;
use std::ops::Range;

pub struct Context<'a, L> {
    pub tree: &'a ClientGraph,
    pub source: &'a Source<'a, L>,
    pub abilities: ChatAbilities,
    pub auto_suggest: bool,
    pub completions: &'a [String],
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hint {
    Error(CommandSyntaxError),
    Usage(Range<usize>),
    Restriction(&'static str),
}

pub const ARGUMENT_COLOURS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Highlight {
    Argument(u8),
    Trailing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKey {
    Ignored,
    Handled,
    Insert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Insertion {
    pub caret: usize,
    selected: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: i32,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestIds {
    next: i32,
}

impl RequestIds {
    pub(crate) fn take(&mut self) -> i32 {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        id
    }

    pub(crate) fn reset(&mut self) {
        self.next = 0;
    }
}

#[derive(Debug, Default)]
pub struct CommandInput {
    scratch: ParseScratch<ArgumentError>,
    local: Vec<Suggestion<'static, &'static str>>,
    input: String,
    caret: usize,
    command: bool,
    cursor: usize,
    errors: Vec<CommandSyntaxError>,
    reported: Option<CommandSyntaxError>,
    highlights: Vec<(Span, Highlight)>,
    message: bool,
    parent: Option<NodeId>,
    entries: Entries,
    spare: Entries,
    ready: bool,
    single_child: bool,
    open: Option<i32>,
    list: Option<SuggestionMenu>,
    hints: Vec<Hint>,
    usage: String,
    auto: bool,
}

fn has_message<E: Copy>(tree: &ClientGraph, parse: &ParseResult<'_, '_, E>) -> bool {
    parse
        .contexts()
        .flat_map(|context| context.nodes())
        .any(|(node, _)| {
            tree.node(node)
                .and_then(Node::argument)
                .is_some_and(|argument| argument.message)
        })
}

fn server_text(raw: &RawText<'_>) -> Option<Text> {
    raw.to_text().ok()?.map(&ItemHoverMap).ok()
}

#[derive(PartialEq)]
enum TooltipRef<'a> {
    Key(&'static str),
    Text(&'a Text),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListOnRefresh {
    Rebuild,
    Keep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Suggest {
    Skip,
    Compute,
}

impl CommandInput {
    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn is_command(&self) -> bool {
        self.command
    }

    pub fn highlights(&self) -> &[(Span, Highlight)] {
        &self.highlights
    }

    pub fn has_message(&self) -> bool {
        self.message
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn suggestions(&self) -> &Entries {
        &self.entries
    }

    pub fn open_request(&self) -> Option<i32> {
        self.open
    }

    pub(crate) fn highlights_for(&self, text: &str) -> Option<&[(Span, Highlight)]> {
        (self.command && self.input == text).then_some(self.highlights.as_slice())
    }

    pub(crate) fn hint_start(&self) -> Option<usize> {
        self.command.then(|| self.entries.range().start)
    }

    pub(crate) fn has_menu(&self) -> bool {
        self.list.is_some()
    }

    pub(crate) fn ghost(&self, text: &str) -> Option<&str> {
        self.list.as_ref().and_then(|menu| menu.ghost(text))
    }

    pub(crate) fn menu_len(&self) -> usize {
        self.list.as_ref().map_or(0, SuggestionMenu::len)
    }

    pub(crate) fn menu_offset(&self) -> usize {
        self.list.as_ref().map_or(0, SuggestionMenu::offset)
    }

    pub(crate) fn menu_start(&self) -> Option<usize> {
        self.list.as_ref().map(SuggestionMenu::start)
    }

    pub(crate) fn menu_selected(&self) -> Option<usize> {
        self.list.as_ref().map(SuggestionMenu::selected)
    }

    pub(crate) fn menu_texts(&self) -> impl Iterator<Item = &str> {
        self.list.iter().flat_map(SuggestionMenu::texts)
    }

    pub(crate) fn menu_rows(&self) -> impl Iterator<Item = (usize, &str)> {
        self.list.iter().flat_map(SuggestionMenu::rows)
    }

    pub(crate) fn menu_tooltip(&self) -> Option<&Tooltip> {
        self.list
            .as_ref()
            .and_then(SuggestionMenu::selected_tooltip)
    }

    pub(crate) fn scroll_menu(&mut self, step: isize) {
        if let Some(menu) = self.list.as_mut() {
            menu.scroll(step);
        }
    }

    pub(crate) fn hover_menu(&mut self, index: usize) {
        if let Some(menu) = self.list.as_mut()
            && menu.selected() != index
        {
            menu.select(index as isize);
        }
    }

    pub(crate) fn click_menu(&mut self, index: usize) -> bool {
        match self.list.as_mut() {
            Some(menu) if index < menu.len() => {
                menu.select(index as isize);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn menu_key(&mut self, key: Key) -> MenuKey {
        let Some(menu) = self.list.as_mut() else {
            return MenuKey::Ignored;
        };
        match key {
            Key::Up => menu.walk(-1),
            Key::Down => menu.walk(1),
            Key::Tab { direction } => {
                menu.tab(direction);
                return MenuKey::Insert;
            }
            Key::Escape => self.list = None,
            _ => return MenuKey::Ignored,
        }
        MenuKey::Handled
    }

    pub(crate) fn begin_insert(&self, into: &mut String) -> Option<Insertion> {
        let menu = self.list.as_ref()?;
        into.clear();
        into.push_str(menu.result());
        Some(Insertion {
            caret: menu.result_caret(),
            selected: menu.selected(),
        })
    }

    pub(crate) fn finish_insert(&mut self, insertion: &Insertion) {
        if let Some(menu) = self.list.as_mut() {
            menu.resume(insertion.selected);
        }
    }

    pub(crate) fn refresh_typing<L: VanillaLookup>(
        &mut self,
        input: &str,
        caret: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Option<Request> {
        self.auto = true;
        self.refresh(input, caret, cx, request_ids)
    }

    pub(crate) fn refresh_quiet<L: VanillaLookup>(
        &mut self,
        input: &str,
        caret: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Option<Request> {
        self.auto = false;
        self.refresh(input, caret, cx, request_ids)
    }

    pub fn hide_list(&mut self) {
        self.list = None;
    }

    pub fn hints(&self) -> &[Hint] {
        if self.list.is_some() {
            &[]
        } else {
            &self.hints
        }
    }

    pub fn usage_text(&self, range: Range<usize>) -> &str {
        self.usage.get(range).unwrap_or_default()
    }

    pub fn show_list(&mut self) -> bool {
        if !self.ready || self.entries.is_empty() {
            return false;
        }
        self.list = Some(SuggestionMenu::new(&self.entries, &self.input));
        true
    }

    pub fn refresh<L: VanillaLookup>(
        &mut self,
        input: &str,
        caret: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Option<Request> {
        self.update(input, caret, cx, request_ids, ListOnRefresh::Rebuild)
    }

    pub fn refresh_after_insert<L: VanillaLookup>(
        &mut self,
        input: &str,
        caret: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> Option<Request> {
        self.update(input, caret, cx, request_ids, ListOnRefresh::Keep)
    }

    fn update<L: VanillaLookup>(
        &mut self,
        input: &str,
        caret: usize,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
        list: ListOnRefresh,
    ) -> Option<Request> {
        let keep_list = list == ListOnRefresh::Keep;
        self.input.clear();
        self.input.push_str(input);
        self.caret = caret.min(input.len());
        self.command = input.starts_with('/');
        self.cursor = input.len();
        self.errors.clear();
        self.reported = None;
        self.highlights.clear();
        self.message = false;
        self.parent = None;
        self.entries.clear();
        self.ready = false;
        self.hints.clear();
        self.usage.clear();
        if !keep_list {
            self.list = None;
        }
        if !self.command {
            self.open = None;
            if !keep_list {
                self.chat_suggestions(cx);
            }
            return None;
        }
        let suggest = if !keep_list && self.caret >= 1 {
            Suggest::Compute
        } else {
            Suggest::Skip
        };
        self.parse_and_suggest(cx, request_ids, suggest)
    }

    fn parse_and_suggest<L: VanillaLookup>(
        &mut self,
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
        suggest: Suggest,
    ) -> Option<Request> {
        let input = self.input.as_str();
        let parse = cx.tree.parse(input, 1, cx.source, &mut self.scratch);
        self.cursor = parse.cursor();
        self.errors.extend(parse.errors());
        self.reported = parse.check(cx.tree).err();
        self.message = has_message(cx.tree, &parse);
        if let Some(last) = parse.contexts().last() {
            let arguments = last
                .nodes()
                .filter(|&(node, _)| cx.tree.node(node).and_then(Node::argument).is_some());
            for (index, (_, span)) in arguments.enumerate() {
                self.highlights.push((
                    span,
                    Highlight::Argument((index % usize::from(ARGUMENT_COLOURS)) as u8),
                ));
            }
        }
        if self.cursor < input.len() {
            self.highlights
                .push((Span::new(self.cursor, input.len()), Highlight::Trailing));
        }
        if suggest == Suggest::Skip {
            return None;
        }
        let SuggestionParent {
            node: parent,
            start,
            context,
        } = parse.suggestion_parent_at(self.caret);
        self.parent = Some(parent);
        let truncated = input.get(..self.caret).unwrap_or_default();
        let children = cx
            .tree
            .node(parent)
            .map(|node| node.children())
            .unwrap_or_default();
        let mut local = mcrs_command::recycle(mem::take(&mut self.local));
        let mut needs_server = false;
        let mut builder = SuggestionBuilder::new(truncated, start, &mut local);
        for child in children.iter().filter_map(|&child| cx.tree.node(child)) {
            match child.kind() {
                NodeKind::Root => {}
                NodeKind::Literal(name) => {
                    builder.suggest_matching([&**name], starts_with_ignore_case)
                }
                NodeKind::Argument { argument, .. } => {
                    if argument.needs_server(cx.source.lookup) {
                        needs_server = true;
                    } else {
                        argument.suggest(cx.source, &context, &mut builder);
                    }
                }
            }
        }
        let request = if needs_server {
            for suggestion in &local {
                self.entries.push(
                    suggestion.start,
                    suggestion.text.chars(),
                    suggestion.tooltip.map(Tooltip::Key),
                );
            }
            self.single_child = children.len() == 1;
            let id = request_ids.take();
            self.open = Some(id);
            Some(Request {
                id,
                end: self.caret,
            })
        } else {
            self.open = None;
            let list = SuggestionList::build(truncated, &mut local);
            self.entries.fill(&list, |&key| Tooltip::Key(key));
            None
        };
        self.local = mcrs_command::recycle(local);
        if request.is_none() {
            self.finish(cx);
        }
        request
    }

    pub fn reply<L: VanillaLookup>(
        &mut self,
        id: i32,
        start: usize,
        length: usize,
        suggestions: &[CommandSuggestion<'_>],
        cx: &Context<'_, L>,
        request_ids: &mut RequestIds,
    ) -> bool {
        if self.open != Some(id) {
            return false;
        }
        request_ids.reset();
        self.open = None;
        let truncated = self.input.get(..self.caret).unwrap_or_default();
        let start = utf16_byte_offset(truncated, start);
        let end = start + utf16_byte_offset(truncated.get(start..).unwrap_or_default(), length);
        let tooltips: Vec<Option<Text>> = suggestions
            .iter()
            .map(|suggestion| suggestion.tooltip.as_ref().and_then(server_text))
            .collect();
        if self.single_child {
            self.entries.restart(Span::new(start, end));
            for (suggestion, tooltip) in suggestions.iter().zip(&tooltips) {
                self.entries.push(
                    start,
                    suggestion.text.chars(),
                    tooltip.clone().map(Tooltip::Text),
                );
            }
        } else {
            mem::swap(&mut self.entries, &mut self.spare);
            let pending = &self.spare;
            let mut all: Vec<Suggestion<'_, TooltipRef<'_>>> = pending
                .items()
                .map(|(item_start, text, tooltip)| {
                    let tooltip = match tooltip {
                        Some(Tooltip::Key(key)) => Some(TooltipRef::Key(key)),
                        Some(Tooltip::Text(value)) => Some(TooltipRef::Text(value)),
                        None => None,
                    };
                    Suggestion::new(item_start, SuggestionText::new(text), tooltip)
                })
                .chain(
                    suggestions
                        .iter()
                        .zip(&tooltips)
                        .map(|(suggestion, tooltip)| {
                            Suggestion::new(
                                start,
                                SuggestionText::new(&suggestion.text),
                                tooltip.as_ref().map(TooltipRef::Text),
                            )
                        }),
                )
                .collect();
            let list = SuggestionList::build(truncated, &mut all);
            self.entries.fill(&list, |tooltip| match tooltip {
                TooltipRef::Key(key) => Tooltip::Key(key),
                TooltipRef::Text(text) => Tooltip::Text((*text).clone()),
            });
        }
        self.finish(cx);
        true
    }

    fn finish<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) {
        self.entries.order_by_last_word(&self.input, self.caret);
        self.ready = true;
        self.build_hints(cx);
        self.list = None;
        if self.auto && cx.auto_suggest {
            self.show_list();
        }
    }

    fn build_hints<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) {
        self.hints.clear();
        self.usage.clear();
        let len = self.input.len();
        let mut trailing = false;
        if self.caret == len {
            if self.entries.is_empty() && !self.errors.is_empty() {
                self.hints
                    .extend(self.errors.iter().copied().map(Hint::Error));
            } else if self.cursor < len {
                trailing = true;
            }
        }
        if self.hints.is_empty()
            && let Some(parent) = self.parent.and_then(|parent| cx.tree.node(parent))
        {
            let presence = if parent.command().is_some() {
                Presence::Optional
            } else {
                Presence::Required
            };
            for &child in parent.children() {
                if cx
                    .tree
                    .node(child)
                    .is_none_or(|child| matches!(child.kind(), NodeKind::Literal(_)))
                {
                    continue;
                }
                let start = self.usage.len();
                if cx.tree.short_usage(
                    child,
                    cx.source,
                    presence,
                    UsageDepth::Children,
                    &mut self.usage,
                ) {
                    self.hints.push(Hint::Usage(start..self.usage.len()));
                }
            }
            if self.hints.is_empty()
                && trailing
                && let Some(reported) = self.reported
            {
                self.hints.push(Hint::Error(reported));
            }
        }
        if !cx.abilities.send_commands {
            self.hints
                .push(Hint::Restriction("chat_screen.commands_not_allowed"));
        }
        if self.message && !cx.abilities.send_messages {
            self.hints
                .push(Hint::Restriction("chat_screen.messages_not_allowed"));
        }
    }

    fn chat_suggestions<L: VanillaLookup>(&mut self, cx: &Context<'_, L>) {
        let input = self.input.as_str();
        if input.trim_matches(is_separator).is_empty() {
            return;
        }
        if !cx.abilities.send_messages {
            self.hints
                .push(Hint::Restriction("chat_screen.messages_not_allowed"));
        }
        let truncated = input.get(..self.caret).unwrap_or_default();
        let start = truncated.rfind(is_separator).map_or(0, |index| index + 1);
        let mut local = mcrs_command::recycle(mem::take(&mut self.local));
        let mut builder = SuggestionBuilder::new(truncated, start, &mut local);
        let names = cx
            .source
            .lookup
            .player_names()
            .chain(cx.completions.iter().map(String::as_str));
        builder.suggest_matching(names, text_matches);
        let list = SuggestionList::build(truncated, &mut local);
        self.entries.fill(&list, |&key| Tooltip::Key(key));
        self.local = mcrs_command::recycle(local);
        self.ready = true;
    }

    pub fn line_has_message<L: VanillaLookup>(&mut self, line: &str, cx: &Context<'_, L>) -> bool {
        let parse = cx.tree.parse(line, 0, cx.source, &mut self.scratch);
        has_message(cx.tree, &parse)
    }
}
