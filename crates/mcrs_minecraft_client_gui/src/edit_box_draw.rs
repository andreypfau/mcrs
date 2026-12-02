use mcrs_minecraft_client_widget::{
    EditBox, EditBoxFrame, EditBoxHighlight, EditBoxPart, GuiPoint, Widget,
};

use crate::menu::Menu;
use mcrs_minecraft_font::{Font, Span};
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_atlas::GuiSpriteId;
use mcrs_minecraft_gui_primitives::draw_sprite;
use mcrs_minecraft_gui_primitives::{draw_str, draw_text};
use mcrs_minecraft_gui_primitives::{irect, point};
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::QuadSink;

const UNDERSCORE: &str = "_";

pub(crate) fn draw_edit_box(
    menu: &Menu,
    widget: &Widget,
    edit: &EditBox,
    now_ms: u64,
    atlas: &GuiAtlasLayout,
    font: &Font,
    out: &mut impl QuadSink,
) {
    let hint = menu
        .hints
        .iter()
        .find(|entry| entry.widget == widget.id())
        .map(|entry| entry.text.as_slice());
    let highlight = if menu.widgets.is_highlighted(widget) {
        EditBoxHighlight::On
    } else {
        EditBoxHighlight::Off
    };
    let frame = EditBoxFrame {
        hint,
        highlight,
        ..EditBoxFrame::new(widget.rect(), now_ms)
    };
    draw_edit_box_in(frame, edit, atlas, font, out);
}

pub(crate) fn draw_edit_box_in(
    frame: EditBoxFrame<'_, &[Span]>,
    edit: &EditBox,
    atlas: &GuiAtlasLayout,
    font: &Font,
    out: &mut impl QuadSink,
) {
    edit.draw(frame, &|text| font.str_width(text), &[], &mut |part| {
        draw_edit_box_part(atlas, font, part, out)
    });
}

pub(crate) fn draw_edit_box_part(
    atlas: &GuiAtlasLayout,
    font: &Font,
    part: EditBoxPart<'_, &[Span]>,
    out: &mut impl QuadSink,
) {
    match part {
        EditBoxPart::Frame { rect, highlighted } => {
            let id = if highlighted {
                GuiSpriteId::TextFieldHighlighted
            } else {
                GuiSpriteId::TextField
            };
            draw_sprite(&atlas.sprite(id), irect(rect), out);
        }
        EditBoxPart::Text {
            at, text, color, ..
        }
        | EditBoxPart::Suggestion { at, text, color } => {
            draw_run(font, at, text, color, out);
        }
        EditBoxPart::Hint { at, hint } => draw_text(font, point(at), hint, out),
        EditBoxPart::Selection { rect, invert } => out.push(GuiQuad::Highlight {
            rect: irect(rect),
            invert,
        }),
        EditBoxPart::CaretBar { rect, color } => out.push(GuiQuad::Fill {
            rect: irect(rect),
            color,
        }),
        EditBoxPart::CaretUnderscore { at, color } => draw_run(font, at, UNDERSCORE, color, out),
        _ => {}
    }
}

fn draw_run(font: &Font, at: GuiPoint, text: &str, color: u32, out: &mut impl QuadSink) {
    draw_str(font, point(at).as_vec2(), text, color, false, out);
}
