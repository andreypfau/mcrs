use std::hash::{BuildHasher, RandomState};

use bevy::math::{IRect, Rect, Vec2};
use bevy::prelude::*;
use bevy::time::Real;
use mcrs_minecraft_client_widget::GuiExtent;

use crate::menu::Menu;
use crate::title_screen::{TitleScreen, TitleText, notice_lines, version_text};
use mcrs_minecraft_font::Font;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_atlas::GuiTextureId;
use mcrs_minecraft_gui_primitives::draw_str;
use mcrs_minecraft_gui_scene::GuiBand;
use mcrs_minecraft_gui_scene::GuiFade;
use mcrs_minecraft_gui_scene::GuiLayer;
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::QuadSink;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_scene::gui_clock;
use mcrs_minecraft_gui_screen::TopScreen;

const MINCERAFT_ONE_IN: u64 = 10_000;

#[derive(Component, Default)]
#[require(GuiLayer = GuiLayer::new(GuiBand::Screen, 2))]
pub struct TitleLayer;

#[derive(Default)]
pub(crate) struct TitleTexts {
    screen: Option<GuiExtent>,
    lines: Vec<TitleText>,
}

#[cfg_attr(mcrs_lint, mcrs::alloc_sites(8))]
pub(crate) fn draw(
    atlas: Option<Res<GuiAtlasLayout>>,
    font: Option<Res<Font>>,
    size: Res<GuiSize>,
    mut layer: Single<&mut GuiLayer, With<TitleLayer>>,
    mut texts: Local<TitleTexts>,
    mut logo: Local<Option<GuiTextureId>>,
) {
    let mut out = layer.redraw();
    let (Some(atlas), Some(font)) = (atlas, font) else {
        return;
    };
    let screen = GuiExtent::new(size.width, size.height);
    if texts.screen != Some(screen) {
        texts.lines = notice_lines(screen, &font);
        texts.lines.push(version_text(screen, &font));
        texts.screen = Some(screen);
    }
    let logo = *logo.get_or_insert_with(|| {
        if RandomState::new()
            .hash_one(0u8)
            .is_multiple_of(MINCERAFT_ONE_IN)
        {
            GuiTextureId::TitleMinceraft
        } else {
            GuiTextureId::TitleLogo
        }
    });
    let centre = screen.width / 2;
    draw_top(
        &atlas,
        logo,
        IRect::new(centre - 128, 30, centre + 128, 74),
        44.0 / 64.0,
        &mut out,
    );
    let edition = IRect::new(centre - 64, 67, centre + 64, 81);
    draw_top(
        &atlas,
        GuiTextureId::TitleEdition,
        edition,
        14.0 / 16.0,
        &mut out,
    );
    for TitleText { text, at } in &texts.lines {
        let origin = Vec2::new(at.x as f32, at.y as f32);
        draw_str(&font, origin, text, WHITE, false, &mut out);
    }
}

pub(crate) fn project_title_fade(
    mut titles: Query<&mut TitleScreen, (With<TopScreen>, With<Menu>)>,
    time: Res<Time<Real>>,
    mut fade: ResMut<GuiFade>,
) {
    let alpha = match titles.single_mut() {
        Ok(title) => {
            let now = gui_clock(&time);
            let mut state = title.map_unchanged(TitleScreen::state_mut);
            let next = state.at(now);
            state.set_if_neq(next);
            GuiFade::new(next.alpha(now))
        }
        Err(_) => GuiFade::OPAQUE,
    };
    fade.set_if_neq(alpha);
}

fn draw_top(
    atlas: &GuiAtlasLayout,
    texture: GuiTextureId,
    rect: IRect,
    share: f32,
    out: &mut impl QuadSink,
) {
    let Some(region) = atlas.texture(texture) else {
        return;
    };
    let region = region.as_rect();
    let texels = Rect::new(
        region.min.x,
        region.min.y,
        region.max.x,
        region.min.y + region.height() * share,
    );
    out.push(GuiQuad::Texels {
        rect,
        texels,
        color: WHITE,
    });
}

#[cfg(test)]
mod tests {
    mod jar {
        use mcrs_minecraft_gui_screen::ScreenStack;

        use super::super::*;
        use mcrs_minecraft_client_world::player::Player;

        use crate::menu_test_app::{Stacked, advance, game_app, stacked};

        fn fade(app: &App) -> GuiFade {
            *app.world().resource::<GuiFade>()
        }

        #[test]
        fn only_the_first_title_screen_of_a_run_fades_in_once_its_assets_load() {
            let mut app = game_app();
            let atlas = app.world_mut().remove_resource::<GuiAtlasLayout>().unwrap();
            let player = app
                .world_mut()
                .query_filtered::<Entity, With<Player>>()
                .single(app.world())
                .unwrap();
            app.world_mut().despawn(player);
            advance(&mut app, 0);
            advance(&mut app, 3000);
            let waiting = (stacked(&app), fade(&app));
            app.insert_resource(atlas);
            advance(&mut app, 0);
            let loaded = fade(&app);
            advance(&mut app, 1500);
            let first = fade(&app);
            let title = app.world().resource::<ScreenStack>().top().unwrap();
            app.world_mut().despawn(title);
            app.update();
            assert_eq!(
                (waiting, loaded, first, stacked(&app), fade(&app)),
                (
                    (vec![Stacked::Title], GuiFade::OPAQUE),
                    GuiFade::new(0),
                    GuiFade::new(128),
                    vec![Stacked::Title],
                    GuiFade::OPAQUE
                )
            );
        }
    }
}
