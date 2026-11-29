use bevy::math::{IRect, IVec2};
use mcrs_minecraft_client_widget::{SelectionList, Widget, WidgetKind, WidgetPlacement};

use crate::leaf_draw::draw_leaf;
use crate::menu::Menu;
use mcrs_minecraft_font::Font;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_atlas::GuiSpriteId;
use mcrs_minecraft_gui_atlas::GuiTextureId;
use mcrs_minecraft_gui_primitives::BLACK;
use mcrs_minecraft_gui_primitives::draw_sprite;
use mcrs_minecraft_gui_primitives::draw_text;
use mcrs_minecraft_gui_primitives::tile_texture;
use mcrs_minecraft_gui_primitives::{irect, point};
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_screen::WorldShown;

const BACKGROUND_TILE: i32 = 32;
const ROW_INSET: i32 = 2;

pub(crate) fn draw_scroll_area(
    menu: &Menu,
    world: WorldShown,
    widget: &Widget,
    now_ms: u64,
    atlas: &GuiAtlasLayout,
    font: &Font,
    out: &mut Vec<GuiQuad>,
) -> bool {
    let rect = irect(widget.rect());
    let frame = widget.list_frame();
    let mut scrolls = false;
    let (background, header, footer) = match world {
        WorldShown(false) => (
            GuiTextureId::MenuListBackground,
            GuiTextureId::HeaderSeparator,
            GuiTextureId::FooterSeparator,
        ),
        WorldShown(true) => (
            GuiTextureId::InworldMenuListBackground,
            GuiTextureId::InworldHeaderSeparator,
            GuiTextureId::InworldFooterSeparator,
        ),
    };
    if let Some(frame) = frame {
        let start = rect.min.saturating_sub(point(frame.background_origin));
        let tile = IVec2::splat(BACKGROUND_TILE);
        tile_texture(atlas, background, rect, start, tile, out);
    }
    out.push(GuiQuad::Clip { rect });
    if let WidgetKind::SelectionList(list) = widget.kind() {
        draw_rows(menu, widget, list, atlas, font, out);
    }
    let members = menu.widgets.iter().filter(|member| {
        member.visible && member.area().is_some_and(|slot| slot.area == widget.id())
    });
    for member in members {
        if let WidgetPlacement::Area { shift, .. } = menu.widgets.placement(member) {
            let start = out.len();
            scrolls |= draw_leaf(menu, member, now_ms, atlas, font, out);
            if let Some(quads) = out.get_mut(start..) {
                shift_up(quads, shift);
            }
        }
    }
    out.push(GuiQuad::EndClip);
    if let Some(frame) = frame {
        for (texture, separator) in [
            (header, frame.header_separator),
            (footer, frame.footer_separator),
        ] {
            let separator = irect(separator);
            let tile = IVec2::new(BACKGROUND_TILE, separator.height());
            tile_texture(atlas, texture, separator, separator.min, tile, out);
        }
    }
    if let Some(scrollbar) = widget.scrollbar() {
        let track = atlas.sprite(GuiSpriteId::ScrollerBackground);
        draw_sprite(&track, irect(scrollbar.track), out);
        draw_sprite(
            &atlas.sprite(GuiSpriteId::Scroller),
            irect(scrollbar.thumb),
            out,
        );
    }
    scrolls
}

fn draw_rows(
    menu: &Menu,
    widget: &Widget,
    list: &SelectionList,
    atlas: &GuiAtlasLayout,
    font: &Font,
    out: &mut Vec<GuiQuad>,
) {
    let area = irect(widget.rect());
    let shift = widget
        .scroll_offset()
        .map_or(0, |offset| offset.floor() as i32);
    let shown = |row: usize| {
        let bounds = irect(list.row_rect(widget.rect(), row)?);
        let bounds = IRect::from_corners(
            bounds.min.saturating_sub(IVec2::new(0, shift)),
            bounds.max.saturating_sub(IVec2::new(0, shift)),
        );
        (bounds.max.y >= area.min.y && bounds.min.y <= area.max.y).then_some(bounds)
    };
    for row in 0..list.rows() {
        if let Some(color) = menu.widgets.row_outline(widget, row)
            && let Some(bounds) = shown(row)
        {
            out.push(GuiQuad::Fill {
                rect: bounds,
                color,
            });
            out.push(GuiQuad::Fill {
                rect: bounds.inflate(-1),
                color: BLACK,
            });
        }
    }
    let contents = menu
        .rows
        .iter()
        .filter(|content| content.list == widget.id());
    for content in contents {
        let Some(bounds) = shown(content.row) else {
            continue;
        };
        let inner = bounds.inflate(-ROW_INSET);
        if let Some(region) = content.icon.and_then(|icon| atlas.texture(icon)) {
            let side = inner.height();
            out.push(GuiQuad::Texels {
                rect: IRect::new(
                    inner.min.x,
                    inner.min.y,
                    inner.min.x.saturating_add(side),
                    inner.max.y,
                ),
                texels: region.as_rect(),
                color: WHITE,
            });
        }
        for line in &content.lines {
            draw_text(
                font,
                inner.min.saturating_add(line.offset),
                &line.spans,
                out,
            );
        }
    }
}

fn shift_up(quads: &mut [GuiQuad], shift: i32) {
    let offset = IVec2::new(0, shift);
    for quad in quads {
        match quad {
            GuiQuad::Sprite { rect, .. }
            | GuiQuad::Fill { rect, .. }
            | GuiQuad::FillGradient { rect, .. }
            | GuiQuad::Texels { rect, .. }
            | GuiQuad::Highlight { rect, .. }
            | GuiQuad::Clip { rect }
            | GuiQuad::Figure { rect } => {
                rect.min = rect.min.saturating_sub(offset);
                rect.max = rect.max.saturating_sub(offset);
            }
            GuiQuad::Glyph { pen, .. } => *pen -= offset.as_vec2(),
            GuiQuad::Icon { origin, .. } => {
                *origin = origin.saturating_sub(offset);
            }
            GuiQuad::EndClip => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod jar {

        use mcrs_minecraft_client_widget::{
            AreaSlot, GuiExtent, GuiInput, GuiPoint, GuiRect, KeyModifiers, PointerButton,
            PointerPress, WidgetId, WidgetList, Widgets,
        };

        use super::*;
        use crate::menu::MenuBackground;
        use crate::menu_draw::draw_menu;
        use crate::menu_test_app::ATLAS;
        use mcrs_minecraft_gui_primitives::gui_test_assets::corpus_font;
        use mcrs_minecraft_gui_scene::GuiSize;

        const GUI: GuiSize = GuiSize {
            width: 427,
            height: 240,
            scale: 2,
        };
        const LIST: WidgetId = WidgetId(1);

        fn screen() -> Widgets {
            let extent = GuiExtent::new(GUI.width, GUI.height);
            Widgets::new(extent, GuiInput::new(GuiPoint::new(-100, -100)))
        }

        fn quads(widgets: Widgets) -> Vec<GuiQuad> {
            let mut quads = Vec::new();
            let menu = Menu::new(widgets, MenuBackground::None);
            draw_menu(
                &menu,
                WorldShown(false),
                0,
                GUI,
                &ATLAS.layout,
                corpus_font(),
                &mut quads,
            );
            quads
        }

        fn sprite_run(id: GuiSpriteId, rect: IRect) -> Vec<GuiQuad> {
            let mut run = Vec::new();
            draw_sprite(&ATLAS.layout.sprite(id), rect, &mut run);
            run
        }

        fn run_at(quads: &[GuiQuad], run: &[GuiQuad]) -> Option<usize> {
            quads.windows(run.len()).position(|window| window == run)
        }

        #[test]
        fn an_option_list_draws_the_rows_in_its_clip_then_the_thumb_of_its_offset() {
            let area = GuiRect::new(0, 33, 427, 70);
            let mut list = WidgetList::options();
            for _ in 0..4 {
                list.push_row(25);
            }
            let cases = [
                ("at the top", 0.0, [true, true, true, false], 0, 33),
                ("one notch down", -1.0, [true, true, true, true], 12, 41),
            ];
            for (case, wheel, shown, shift, thumb_top) in cases {
                let mut widgets = screen();
                let rows = list.clone();
                let kind = WidgetKind::WidgetList(rows);
                widgets
                    .push(Widget::new(LIST, area, String::new(), kind))
                    .unwrap();
                for row in 0..4 {
                    let bounds = list.row_rect(area, row).unwrap();
                    let origin = WidgetList::option_origin(GUI.width, bounds, 0);
                    let rect = GuiRect::new(origin.x, origin.y, 150, 20);
                    let id = WidgetId(10 + u32::try_from(row).unwrap());
                    let button = Widget::new(id, rect, String::new(), WidgetKind::Button)
                        .in_area(AreaSlot { area: LIST, row });
                    widgets.push(button).unwrap();
                }
                widgets.mouse_wheel(200.0, 50.0, wheel, &mut Vec::new());
                let quads = quads(widgets);

                let clip = run_at(&quads, &[GuiQuad::Clip { rect: irect(area) }]).unwrap();
                let end = quads
                    .iter()
                    .rposition(|quad| *quad == GuiQuad::EndClip)
                    .unwrap();
                for (row, shown) in (0..).zip(shown) {
                    let top = 37 + 25 * row - shift;
                    let button =
                        sprite_run(GuiSpriteId::Button, IRect::new(58, top, 208, top + 20));
                    let at = run_at(&quads, &button);
                    assert_eq!(at.is_some(), shown, "{case}: row {row}");
                    assert!(
                        at.is_none_or(|at| clip < at && at < end),
                        "{case}: row {row}"
                    );
                }
                let mut scrollbar = sprite_run(
                    GuiSpriteId::ScrollerBackground,
                    IRect::new(376, 33, 382, 103),
                );
                scrollbar.extend(sprite_run(
                    GuiSpriteId::Scroller,
                    IRect::new(376, thumb_top, 382, thumb_top + 47),
                ));
                assert!(quads.ends_with(&scrollbar), "{case}");
            }
        }

        #[test]
        fn selected_row_outline_is_white_while_focused_then_grey() {
            let mut widgets = screen();
            let area = GuiRect::new(0, 38, 427, 150);
            let kind = WidgetKind::SelectionList(SelectionList::new(3, 36));
            widgets
                .push(Widget::new(LIST, area, String::new(), kind))
                .unwrap();
            let other = GuiRect::new(10, 200, 50, 20);
            widgets
                .push(Widget::new(
                    WidgetId(2),
                    other,
                    String::new(),
                    WidgetKind::Button,
                ))
                .unwrap();
            let press = |widgets: &mut Widgets, x: i32, y: i32| {
                widgets.mouse_move(GuiPoint::new(x, y));
                let (x, y) = (f64::from(x), f64::from(y));
                let modifiers = KeyModifiers::NONE;
                let width = |_: &str| 0;
                widgets.mouse_press(
                    PointerPress {
                        x,
                        y,
                        button: PointerButton::Left,
                        modifiers,
                        now_ms: 0,
                    },
                    &width,
                    &mut Vec::new(),
                );
                widgets.mouse_release(PointerButton::Left);
            };
            let outline = |color: u32| {
                [
                    GuiQuad::Fill {
                        rect: IRect::new(103, 40, 323, 76),
                        color,
                    },
                    GuiQuad::Fill {
                        rect: IRect::new(104, 41, 322, 75),
                        color: BLACK,
                    },
                ]
            };

            press(&mut widgets, 150, 50);
            assert_eq!(widgets.focused(), Some(LIST));
            let focused = quads(widgets.clone());
            press(&mut widgets, 20, 205);
            let unfocused = quads(widgets);

            assert!(run_at(&focused, &outline(0xFFFF_FFFF)).is_some());
            assert!(run_at(&unfocused, &outline(0xFF80_8080)).is_some());
        }
    }
}
