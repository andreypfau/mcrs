use crate::atlas_quad::AtlasQuad;
use crate::batch_glint::BatchGlint;
use crate::gui_batch::{GLINT_BIT, GUI_ATLAS_BIT, GuiBatch, GuiDraw, GuiDrawKind};
use crate::gui_layer_slot::LayerSlot;
use bevy::math::{IRect, IVec2};
use bevy::prelude::*;
use mcrs_minecraft_font::{Font, GlyphCache};
use mcrs_minecraft_gui_atlas::BLANK;
use mcrs_minecraft_gui_atlas::GuiAtlasLayout;
use mcrs_minecraft_gui_primitives::ItemIcons;
use mcrs_minecraft_gui_primitives::{CountLabel, Decorated, decorations};
use mcrs_minecraft_gui_scene::GuiBand;
use mcrs_minecraft_gui_scene::GuiFade;
use mcrs_minecraft_gui_scene::GuiLayer;
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::SceneIcon;
use mcrs_minecraft_gui_scene::WHITE;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_item_icon::{GuiVertex, IconLayer, IconMeshes, ItemIcon, Overlays};
use mcrs_minecraft_model::atlas::rgba;

pub(crate) fn push_quad(vertices: &mut Vec<GuiVertex>, quad: AtlasQuad, sprite: u32) {
    let AtlasQuad { rect, uv, colors } = quad;
    let corners = [
        [rect.min.x, rect.min.y, 0.0],
        [rect.max.x, rect.min.y, 0.0],
        [rect.max.x, rect.max.y, 0.0],
        [rect.min.x, rect.max.y, 0.0],
    ];
    let vertex = |pos: [f32; 3], uv: [f32; 2], color: u32| GuiVertex {
        pos,
        uv,
        color: rgba(color),
        sprite,
    };
    let [c0, c1, c2, c3] = corners;
    let [u0, u1, u2, u3] = uv;
    let [k0, k1, k2, k3] = colors;
    let (a, b, c, d) = (
        vertex(c0, u0, k0),
        vertex(c1, u1, k1),
        vertex(c2, u2, k2),
        vertex(c3, u3, k3),
    );
    push_triangles(vertices, [a, b, c, d]);
}

fn push_triangles(vertices: &mut Vec<GuiVertex>, [a, b, c, d]: [GuiVertex; 4]) {
    vertices.extend([a, b, c, a, c, d]);
}

pub(crate) fn build_gui_batch(
    layers: Query<(Entity, &GuiLayer, Option<&ChildOf>)>,
    stack: Option<Res<ScreenStack>>,
    size: Res<GuiSize>,
    atlas: Option<Res<GuiAtlasLayout>>,
    font: Option<Res<Font>>,
    icons: ItemIcons,
    fade: Res<GuiFade>,
    mut cache: ResMut<GlyphCache>,
    mut batch: ResMut<GuiBatch>,
    mut glint: ResMut<BatchGlint>,
    mut clips: Local<Vec<IRect>>,
    mut decorations_buffer: Local<Vec<GuiQuad>>,
    mut order: Local<Vec<LayerSlot>>,
) {
    let batch = &mut *batch;
    cache.begin_frame();
    clips.clear();
    batch.vertices.clear();
    batch.draws.clear();
    batch.scale = size.scale;
    let (Some(atlas), Some(font)) = (atlas.as_deref(), font.as_deref()) else {
        glint.set_if_neq(BatchGlint { has_glint: false });
        return;
    };
    let blank = atlas.uv(atlas.region(BLANK));
    order.clear();
    let stack = stack.as_deref();
    order.extend(
        layers
            .iter()
            .filter_map(|(entity, layer, parent)| layer_slot(entity, layer, parent, stack)),
    );
    order.sort_unstable();
    let mut emitter = BatchEmitter {
        batch,
        clips: &mut clips,
        cache: &mut cache,
        atlas,
        blank,
        meshes: icons.meshes(),
        fade: *fade,
        flat_start: None,
        has_glint: false,
    };
    for slot in order.iter() {
        let Ok((_, layer, _)) = layers.get(slot.entity) else {
            continue;
        };
        for (quad, icon) in layer.drawn() {
            emitter.emit(quad, icon);
            let GuiQuad::Icon { origin, .. } = quad else {
                continue;
            };
            let Some(entry) = icon else {
                continue;
            };
            let count = match entry.overlays {
                Overlays::Stack => CountLabel::Plain(entry.overlay.count),
                Overlays::Capped => CountLabel::Capped(entry.overlay.count),
                _ => continue,
            };
            let decorated = Decorated {
                count,
                damage: entry.overlay.durability,
            };
            decorations_buffer.clear();
            decorations(origin, &decorated, font, &mut *decorations_buffer);
            for &decoration in decorations_buffer.iter() {
                emitter.emit(decoration, None);
            }
        }
    }
    emitter.finish();
    let has_glint = emitter.has_glint;
    glint.set_if_neq(BatchGlint { has_glint });
}

fn layer_slot(
    entity: Entity,
    layer: &GuiLayer,
    parent: Option<&ChildOf>,
    stack: Option<&ScreenStack>,
) -> Option<LayerSlot> {
    let depth = match layer.band {
        GuiBand::Hud | GuiBand::Overlay => 0,
        GuiBand::Screen => screen_depth(entity, parent, stack)?,
    };
    Some(LayerSlot {
        band: layer.band,
        depth,
        part: layer.part,
        entity,
    })
}

fn screen_depth(
    entity: Entity,
    parent: Option<&ChildOf>,
    stack: Option<&ScreenStack>,
) -> Option<usize> {
    let Some(stack) = stack else {
        return Some(0);
    };
    let candidates = [Some(entity), parent.map(ChildOf::parent)];
    let Some(screen) = candidates
        .into_iter()
        .flatten()
        .find(|&candidate| stack.index_of(candidate).is_some())
    else {
        return Some(0);
    };
    if stack.top() == Some(screen) {
        stack.index_of(screen)
    } else {
        None
    }
}

struct BatchEmitter<'a> {
    batch: &'a mut GuiBatch,
    clips: &'a mut Vec<IRect>,
    cache: &'a mut GlyphCache,
    atlas: &'a GuiAtlasLayout,
    blank: [[f32; 2]; 4],
    meshes: Option<&'a IconMeshes>,
    fade: GuiFade,
    flat_start: Option<u32>,
    has_glint: bool,
}

impl BatchEmitter<'_> {
    fn finish(&mut self) {
        let end = self.batch.vertices.len() as u32;
        close_flat(&mut self.flat_start, end, &mut self.batch.draws);
    }

    fn emit(&mut self, mut quad: GuiQuad, icon: Option<&SceneIcon>) {
        self.fade.apply(&mut quad);
        let vertices = &mut self.batch.vertices;
        match quad {
            GuiQuad::Icon { origin, .. } => {
                let end = vertices.len() as u32;
                close_flat(&mut self.flat_start, end, &mut self.batch.draws);
                let (Some(entry), Some(meshes)) = (icon, self.meshes) else {
                    return;
                };
                self.has_glint |= entry.icon.foil();
                push_icon(vertices, &entry.icon, meshes, origin);
                push_item_draw(end, vertices, &mut self.batch.draws);
            }
            GuiQuad::Highlight { rect, invert } => {
                let end = vertices.len() as u32;
                close_flat(&mut self.flat_start, end, &mut self.batch.draws);
                let white = GuiQuad::Fill { rect, color: WHITE };
                push_flat_quad(
                    vertices,
                    self.atlas,
                    self.blank,
                    self.cache,
                    white,
                    self.clips.last().copied(),
                );
                let range = end..vertices.len() as u32;
                if range.is_empty() {
                    return;
                }
                if invert {
                    self.batch.draws.push(GuiDraw {
                        range: range.clone(),
                        kind: GuiDrawKind::InvertRedGreen,
                    });
                }
                self.batch.draws.push(GuiDraw {
                    range,
                    kind: GuiDrawKind::FullBlue,
                });
            }
            GuiQuad::InvertedSprite { rect, region } => {
                let end = vertices.len() as u32;
                close_flat(&mut self.flat_start, end, &mut self.batch.draws);
                let sprite = GuiQuad::Sprite {
                    rect,
                    region,
                    color: WHITE,
                };
                push_flat_quad(
                    vertices,
                    self.atlas,
                    self.blank,
                    self.cache,
                    sprite,
                    self.clips.last().copied(),
                );
                let range = end..vertices.len() as u32;
                if !range.is_empty() {
                    self.batch.draws.push(GuiDraw {
                        range,
                        kind: GuiDrawKind::Invert,
                    });
                }
            }
            GuiQuad::Clip { rect } => {
                let inner = self
                    .clips
                    .last()
                    .map_or(rect, |outer| outer.intersect(rect));
                self.clips.push(inner);
            }
            GuiQuad::EndClip => {
                self.clips.pop();
            }
            GuiQuad::Figure { rect } => {
                let rect = self.clips.last().map_or(rect, |clip| clip.intersect(rect));
                if rect.is_empty() {
                    return;
                }
                let end = vertices.len() as u32;
                close_flat(&mut self.flat_start, end, &mut self.batch.draws);
                self.batch.draws.push(GuiDraw {
                    range: end..end,
                    kind: GuiDrawKind::Figure { rect },
                });
            }
            flat => {
                if self.flat_start.is_none() {
                    self.flat_start = Some(vertices.len() as u32);
                }
                push_flat_quad(
                    vertices,
                    self.atlas,
                    self.blank,
                    self.cache,
                    flat,
                    self.clips.last().copied(),
                );
            }
        }
    }
}

fn close_flat(start: &mut Option<u32>, end: u32, draws: &mut Vec<GuiDraw>) {
    if let Some(begin) = start.take()
        && begin != end
    {
        draws.push(GuiDraw {
            range: begin..end,
            kind: GuiDrawKind::Flat,
        });
    }
}

fn push_item_draw(start: u32, vertices: &[GuiVertex], draws: &mut Vec<GuiDraw>) {
    let after = vertices.len() as u32;
    if after != start {
        draws.push(GuiDraw {
            range: start..after,
            kind: GuiDrawKind::Item,
        });
    }
}

fn push_icon(vertices: &mut Vec<GuiVertex>, icon: &ItemIcon, meshes: &IconMeshes, origin: IVec2) {
    let glint = if icon.foil() { GLINT_BIT } else { 0 };
    for IconLayer { model, tints } in icon.layers() {
        for quad in meshes.get(*model).into_iter().flatten() {
            push_item_quad(vertices, &quad.tinted(tints), origin, glint);
        }
    }
}

pub(crate) fn push_item_quad(
    vertices: &mut Vec<GuiVertex>,
    quad: &[GuiVertex; 4],
    origin: IVec2,
    glint: u32,
) {
    let shifted = |v: &GuiVertex| GuiVertex {
        pos: [
            v.pos[0] + origin.x as f32,
            v.pos[1] + origin.y as f32,
            v.pos[2],
        ],
        sprite: v.sprite | glint,
        ..*v
    };
    let [a, b, c, d] = quad.each_ref().map(shifted);
    push_triangles(vertices, [a, b, c, d]);
}

pub(crate) fn push_flat_quad(
    vertices: &mut Vec<GuiVertex>,
    atlas: &GuiAtlasLayout,
    blank: [[f32; 2]; 4],
    cache: &mut GlyphCache,
    quad: GuiQuad,
    clip: Option<IRect>,
) {
    let flat = match quad {
        GuiQuad::Sprite {
            rect,
            region,
            color,
        } => AtlasQuad {
            rect: rect.as_rect(),
            uv: atlas.uv(atlas.region(region)),
            colors: [color; 4],
        },
        GuiQuad::Fill { rect, color } => AtlasQuad {
            rect: rect.as_rect(),
            uv: blank,
            colors: [color; 4],
        },
        GuiQuad::Texels {
            rect,
            texels,
            color,
        } => AtlasQuad {
            rect: rect.as_rect(),
            uv: atlas.texel_uv(texels),
            colors: [color; 4],
        },
        GuiQuad::FillGradient { rect, top, bottom } => AtlasQuad {
            rect: rect.as_rect(),
            uv: blank,
            colors: [top, top, bottom, bottom],
        },
        GuiQuad::Glyph {
            pen,
            glyph,
            image,
            color,
            weight,
        } => {
            let Some(texels) = atlas.glyph_texels(image.source, glyph, cache) else {
                return;
            };
            AtlasQuad {
                rect: image.strike(pen, weight),
                uv: atlas.texel_uv(texels),
                colors: [color; 4],
            }
        }
        GuiQuad::Icon { .. }
        | GuiQuad::Highlight { .. }
        | GuiQuad::InvertedSprite { .. }
        | GuiQuad::Clip { .. }
        | GuiQuad::EndClip
        | GuiQuad::Figure { .. } => return,
    };
    let clipped = match clip {
        Some(clip) => flat.clip(clip),
        None => Some(flat),
    };
    if let Some(flat) = clipped {
        push_quad(vertices, flat, GUI_ATLAS_BIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use mcrs_minecraft_gui_scene::{inverted_sprite, sprite};
    use mcrs_minecraft_item_component::{Count, Kind};
    use mcrs_minecraft_item_icon::{IconSources, resolve};
    use mcrs_minecraft_item_stack::ItemStack;
    use mcrs_minecraft_item_stack::StackWithTable;
    use mcrs_minecraft_item_stack::{NameLookup, NameTable};
    use mcrs_minecraft_model::item_model_asset::DisplayContext;
    use mcrs_minecraft_model::item_model_context::ItemModelContext;
    use mcrs_minecraft_resource::ResourceLocation;
    use std::ops::Range;

    use mcrs_minecraft_gui_primitives::gui_test_assets::{ATLAS, MODELS, TABLE, corpus_font};
    use mcrs_minecraft_gui_screen::GuiScreenPlugin;
    use mcrs_minecraft_gui_screen::ScreenEntry;
    use mcrs_minecraft_item_icon::StackOverlay;

    fn insert_batch_inputs(world: &mut World) {
        world.insert_resource(GuiSize::default());
        world.insert_resource(ATLAS.layout.clone());
        world.insert_resource(corpus_font().clone());
        world.init_resource::<GuiFade>();
        world.init_resource::<GlyphCache>();
        world.init_resource::<GuiBatch>();
        world.init_resource::<BatchGlint>();
    }

    #[derive(Clone, Copy)]
    enum Owner {
        Startup,
        Screen(usize),
        ChildOf(usize),
    }

    struct Layer {
        band: GuiBand,
        part: u8,
        owner: Owner,
        x: i32,
    }

    struct Case<'a> {
        name: &'a str,
        layers: &'a [Layer],
        drawn: &'a [i32],
    }

    const fn layer(band: GuiBand, part: u8, owner: Owner, x: i32) -> Layer {
        Layer {
            band,
            part,
            owner,
            x,
        }
    }

    #[test]
    fn the_batch_takes_the_top_screen_and_sorts_by_band_depth_and_part() {
        use GuiBand::{Hud, Overlay, Screen};
        let cases = [
            Case {
                name: "a screen below the top is skipped and a startup screen layer stays at depth 0",
                layers: &[
                    layer(Overlay, 0, Owner::Startup, 4),
                    layer(Screen, 0, Owner::Screen(1), 3),
                    layer(Screen, 0, Owner::Screen(0), 2),
                    layer(Screen, 3, Owner::Startup, 5),
                    layer(Hud, 0, Owner::Startup, 1),
                ],
                drawn: &[1, 5, 3, 4],
            },
            Case {
                name: "a child part of the top screen sorts by its part",
                layers: &[
                    layer(Overlay, 1, Owner::Startup, 9),
                    layer(Screen, 1, Owner::Screen(1), 6),
                    layer(Screen, 0, Owner::ChildOf(0), 8),
                    layer(Overlay, 0, Owner::Startup, 10),
                    layer(Screen, 0, Owner::ChildOf(1), 7),
                ],
                drawn: &[7, 6, 10, 9],
            },
        ];
        for Case {
            name,
            layers,
            drawn,
        } in cases
        {
            let mut app = App::new();
            app.add_plugins(GuiScreenPlugin);
            let world = app.world_mut();
            let screens = [
                world.spawn(ScreenEntry::default()).id(),
                world.spawn(ScreenEntry::default()).id(),
            ];
            for spec in layers {
                let mut gui_layer = GuiLayer::new(spec.band, spec.part);
                gui_layer.push(GuiQuad::Fill {
                    rect: IRect::new(spec.x, 0, spec.x + 1, 1),
                    color: WHITE,
                });
                match spec.owner {
                    Owner::Startup => {
                        world.spawn(gui_layer);
                    }
                    Owner::Screen(index) => {
                        world.entity_mut(screens[index]).insert(gui_layer);
                    }
                    Owner::ChildOf(index) => {
                        world.spawn((gui_layer, ChildOf(screens[index])));
                    }
                }
            }
            insert_batch_inputs(world);
            world.run_system_once(build_gui_batch).unwrap();
            let left_edges: Vec<i32> = world
                .resource::<GuiBatch>()
                .vertices
                .iter()
                .step_by(6)
                .map(|vertex| vertex.pos[0] as i32)
                .collect();
            assert_eq!(left_edges, drawn, "{name}");
        }
    }

    #[test]
    fn a_stack_overlay_draws_the_count_beside_an_icon() {
        let location = ResourceLocation::read("minecraft:stone").unwrap();
        let kind = Kind(TABLE.id(NameTable::Item, location).unwrap());
        let stack = ItemStack::new(kind, Count::new(17).unwrap());
        let view = StackWithTable::new(&stack, &*TABLE);
        let sources = IconSources {
            models: &MODELS,
            registries: None,
        };
        let icon = resolve(view, &sources, &ItemModelContext::new(DisplayContext::Gui));
        for (overlays, glyph_vertices) in [(Overlays::Stack, 24), (Overlays::None, 0)] {
            let mut layer = GuiLayer::new(GuiBand::Hud, 0);
            ItemIcons::draw_icon(
                &mut layer,
                IVec2::ZERO,
                icon,
                StackOverlay::of(view),
                overlays,
            );
            let mut world = World::new();
            world.spawn(layer);
            insert_batch_inputs(&mut world);
            world.run_system_once(build_gui_batch).unwrap();
            let batch = world.resource::<GuiBatch>();
            let flat: usize = batch
                .draws
                .iter()
                .filter(|draw| draw.kind == GuiDrawKind::Flat)
                .map(|draw| draw.range.len())
                .sum();
            assert_eq!(
                flat, glyph_vertices,
                "{overlays:?}: two digits with their shadows, two triangles each"
            );
        }
    }

    #[test]
    fn an_inverted_sprite_draws_alone_in_its_place_between_flat_quads() {
        let mut layer = GuiLayer::new(GuiBand::Hud, 0);
        let size = IVec2::splat(15);
        layer.push(sprite(IVec2::ZERO, size, "hud/hotbar"));
        layer.push(inverted_sprite(IVec2::ONE, size, "hud/crosshair"));
        layer.push(inverted_sprite(IVec2::ONE, size, "hud/crosshair"));
        layer.push(sprite(IVec2::ZERO, size, "hud/hotbar"));
        let mut world = World::new();
        world.spawn(layer);
        insert_batch_inputs(&mut world);
        world.run_system_once(build_gui_batch).unwrap();
        let draws: Vec<(GuiDrawKind, Range<u32>)> = world
            .resource::<GuiBatch>()
            .draws
            .iter()
            .map(|draw| (draw.kind, draw.range.clone()))
            .collect();
        assert_eq!(
            draws,
            [
                (GuiDrawKind::Flat, 0..6),
                (GuiDrawKind::Invert, 6..12),
                (GuiDrawKind::Invert, 12..18),
                (GuiDrawKind::Flat, 18..24),
            ]
        );
    }
}
