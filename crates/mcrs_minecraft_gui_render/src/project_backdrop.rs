use bevy::math::{IRect, IVec2};
use bevy::prelude::*;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_atlas::GuiTextureId;
use mcrs_minecraft_gui_primitives::tile_texture;
use mcrs_minecraft_gui_primitives::{DIM_BOTTOM, DIM_TOP};
use mcrs_minecraft_gui_scene::GuiBand;
use mcrs_minecraft_gui_scene::GuiLayer;
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::QuadSink;
use mcrs_minecraft_gui_screen::Backdrop;
use mcrs_minecraft_gui_screen::BackdropInset;
use mcrs_minecraft_gui_screen::TopScreen;
use mcrs_minecraft_gui_screen::WorldShown;
use mcrs_minecraft_render::{PanoramaDraw, PanoramaView};

const BACKGROUND_TILE: i32 = 32;

#[derive(Component, Default)]
#[require(GuiLayer = GuiLayer::new(GuiBand::Screen, 0))]
pub struct BackdropLayer;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BackdropQuad {
    None,
    Texture(GuiTextureId),
    Gradient { top: u32, bottom: u32 },
}

fn world_texture(world: WorldShown) -> GuiTextureId {
    match world {
        WorldShown::Hidden => GuiTextureId::MenuBackground,
        WorldShown::Shown => GuiTextureId::InworldMenuBackground,
    }
}

fn panorama_draw(backdrop: Backdrop, world: WorldShown) -> PanoramaDraw {
    match backdrop {
        Backdrop::Default => match world {
            WorldShown::Hidden => PanoramaDraw::Blurred,
            WorldShown::Shown => PanoramaDraw::Hidden,
        },
        Backdrop::Panorama => PanoramaDraw::Plain,
        Backdrop::PanoramaOverWorld => PanoramaDraw::Blurred,
        Backdrop::InGameGradient | Backdrop::Gradient { .. } | Backdrop::None => {
            PanoramaDraw::Hidden
        }
    }
}

fn backdrop_quad(backdrop: Backdrop, world: WorldShown) -> BackdropQuad {
    match backdrop {
        Backdrop::Default | Backdrop::PanoramaOverWorld => {
            BackdropQuad::Texture(world_texture(world))
        }
        Backdrop::InGameGradient => BackdropQuad::Gradient {
            top: DIM_TOP,
            bottom: DIM_BOTTOM,
        },
        Backdrop::Gradient { top, bottom } => BackdropQuad::Gradient { top, bottom },
        Backdrop::Panorama | Backdrop::None => BackdropQuad::None,
    }
}

fn draw_backdrop(quad: BackdropQuad, rect: IRect, atlas: &GuiAtlasLayout, out: &mut impl QuadSink) {
    match quad {
        BackdropQuad::None => {}
        BackdropQuad::Texture(texture) => {
            let tile = IVec2::splat(BACKGROUND_TILE);
            tile_texture(atlas, texture, rect, IVec2::ZERO, tile, out);
        }
        BackdropQuad::Gradient { top, bottom } => {
            out.push(GuiQuad::FillGradient { rect, top, bottom });
        }
    }
}

pub fn project_backdrop(
    top: Option<
        Single<(Entity, &Backdrop, Option<&BackdropInset>, Option<&Children>), With<TopScreen>>,
    >,
    mut layers: Query<(&mut GuiLayer, &ChildOf), With<BackdropLayer>>,
    world: Res<WorldShown>,
    size: Res<GuiSize>,
    atlas: Option<Res<GuiAtlasLayout>>,
    view: ResMut<PanoramaView>,
    mut commands: Commands,
) {
    let mut draw = view.map_unchanged(|view| &mut view.draw);
    let shown = top.as_ref().map(|top| top.0);
    for (mut layer, parent) in &mut layers {
        if Some(parent.parent()) != shown && !layer.is_empty() {
            layer.redraw();
        }
    }
    let Some(top) = top else {
        draw.set_if_neq(PanoramaDraw::Hidden);
        return;
    };
    let (screen, &backdrop, inset, children) = top.into_inner();
    draw.set_if_neq(panorama_draw(backdrop, *world));
    let Some(atlas) = atlas else {
        return;
    };
    let quad = backdrop_quad(backdrop, *world);
    let top_edge = inset.map_or(0, |inset| inset.0);
    let rect = IRect::new(0, top_edge, size.width, size.height);
    let child = children
        .into_iter()
        .flat_map(|children| children.iter())
        .find(|&child| layers.contains(child));
    if let Some((mut layer, _)) = child.and_then(|child| layers.get_mut(child).ok()) {
        draw_backdrop(quad, rect, &atlas, &mut layer.redraw());
        return;
    }
    if quad == BackdropQuad::None {
        return;
    }
    let mut layer = GuiLayer::new(GuiBand::Screen, 0);
    draw_backdrop(quad, rect, &atlas, &mut layer.redraw());
    commands.spawn((BackdropLayer, layer, ChildOf(screen)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcrs_minecraft_gui_primitives::gui_test_assets::ATLAS;
    use mcrs_minecraft_gui_screen::GuiScreenPlugin;
    use mcrs_minecraft_gui_screen::ScreenEntry;

    const SIZE: GuiSize = GuiSize {
        width: 427,
        height: 240,
        scale: 1,
    };

    fn backdrop_app(world: WorldShown) -> App {
        let mut app = App::new();
        app.add_plugins(GuiScreenPlugin)
            .insert_resource(world)
            .insert_resource(SIZE)
            .insert_resource(ATLAS.layout.clone())
            .init_resource::<PanoramaView>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, project_backdrop);
        app
    }

    fn texture(texture: GuiTextureId, top: i32) -> Vec<GuiQuad> {
        let mut out = Vec::new();
        let rect = IRect::new(0, top, SIZE.width, SIZE.height);
        tile_texture(
            &ATLAS.layout,
            texture,
            rect,
            IVec2::ZERO,
            IVec2::splat(32),
            &mut out,
        );
        out
    }

    fn gradient(top: u32, bottom: u32) -> Vec<GuiQuad> {
        let rect = IRect::new(0, 0, SIZE.width, SIZE.height);
        vec![GuiQuad::FillGradient { rect, top, bottom }]
    }

    fn drawn_under(app: &mut App, screen: Entity) -> Option<Vec<GuiQuad>> {
        let world = app.world_mut();
        world
            .query_filtered::<(&ChildOf, &GuiLayer), With<BackdropLayer>>()
            .iter(world)
            .find(|(parent, _)| parent.parent() == screen)
            .map(|(_, layer)| {
                assert_eq!(
                    layer.order(),
                    (GuiBand::Screen, 0),
                    "the background is part 0"
                );
                layer.quads().to_vec()
            })
    }

    #[test]
    fn the_backdrop_of_the_top_screen_selects_the_panorama_and_the_background_quad() {
        use GuiTextureId::{InworldMenuBackground, MenuBackground};
        let error = Backdrop::Gradient {
            top: 0xFF40_2020,
            bottom: 0xFF50_1010,
        };
        let cases = [
            (
                Backdrop::Default,
                WorldShown::Hidden,
                None,
                PanoramaDraw::Blurred,
                Some(texture(MenuBackground, 0)),
            ),
            (
                Backdrop::Default,
                WorldShown::Shown,
                None,
                PanoramaDraw::Hidden,
                Some(texture(InworldMenuBackground, 0)),
            ),
            (
                Backdrop::Default,
                WorldShown::Hidden,
                Some(24),
                PanoramaDraw::Blurred,
                Some(texture(MenuBackground, 24)),
            ),
            (
                Backdrop::Panorama,
                WorldShown::Hidden,
                None,
                PanoramaDraw::Plain,
                None,
            ),
            (
                Backdrop::PanoramaOverWorld,
                WorldShown::Shown,
                None,
                PanoramaDraw::Blurred,
                Some(texture(InworldMenuBackground, 0)),
            ),
            (
                Backdrop::InGameGradient,
                WorldShown::Shown,
                None,
                PanoramaDraw::Hidden,
                Some(gradient(0xC010_1010, 0xD010_1010)),
            ),
            (
                error,
                WorldShown::Hidden,
                None,
                PanoramaDraw::Hidden,
                Some(gradient(0xFF40_2020, 0xFF50_1010)),
            ),
            (
                Backdrop::None,
                WorldShown::Shown,
                None,
                PanoramaDraw::Hidden,
                None,
            ),
        ];
        for (backdrop, world, inset, panorama, quads) in cases {
            let mut app = backdrop_app(world);
            let mut screen = app.world_mut().spawn((ScreenEntry::default(), backdrop));
            if let Some(top) = inset {
                screen.insert(BackdropInset(top));
            }
            let screen = screen.id();
            app.update();
            app.update();
            let view = app.world().resource::<PanoramaView>().draw;
            assert_eq!(
                (view, drawn_under(&mut app, screen)),
                (panorama, quads),
                "{backdrop:?} in a world: {world:?}, inset {inset:?}"
            );
        }
    }

    #[test]
    fn a_screen_that_leaves_the_stack_and_stays_spawned_draws_no_background() {
        let mut app = backdrop_app(WorldShown::Shown);
        let screen = app
            .world_mut()
            .spawn((ScreenEntry::default(), Backdrop::InGameGradient))
            .id();
        app.update();
        app.update();
        app.world_mut()
            .entity_mut(screen)
            .remove::<(ScreenEntry, TopScreen)>();
        app.update();
        assert_eq!(drawn_under(&mut app, screen), Some(Vec::new()));
    }

    #[test]
    fn the_panorama_hides_when_the_last_screen_leaves() {
        let mut app = backdrop_app(WorldShown::Hidden);
        let screen = app.world_mut().spawn(ScreenEntry::default()).id();
        app.update();
        app.world_mut().entity_mut(screen).despawn();
        app.update();
        assert_eq!(
            app.world().resource::<PanoramaView>().draw,
            PanoramaDraw::Hidden
        );
    }
}
