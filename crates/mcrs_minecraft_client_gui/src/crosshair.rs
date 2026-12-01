use bevy::math::{DVec3, IRect, IVec2};
use bevy::prelude::*;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_client_world::GuiTick;
use mcrs_minecraft_client_world::block_target::Target;
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_client_world::frame_target::{FrameTarget, FrameTargetSystems};
use mcrs_minecraft_client_world::local_motion::{LocalMotion, eye_height};
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_damage::AttackCounter;
use mcrs_minecraft_damage::attack_delay;
use mcrs_minecraft_engine_item::{Selected, Slots, Stacks};
use mcrs_minecraft_engine_world::entity::physics::Transform as PhysicsTransform;
use mcrs_minecraft_entity::entity_type_keys::EntityType;
use mcrs_minecraft_entity_attribute::AttributeInstances;
use mcrs_minecraft_entity_attribute::attribute_keys::Attribute;
use mcrs_minecraft_entity_visual::{
    CameraMode, ClientEntity, Living, Motion, SyncedData, dimensions,
};
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_item_component::AttackRange;
use mcrs_minecraft_physics::Aabb;
use mcrs_minecraft_volume::BlockVolume;
use mcrs_voxel::{BlockPos, BlockStateId};

use mcrs_minecraft_gui_scene::DebugOverlay;
use mcrs_minecraft_gui_scene::GuiBand;
use mcrs_minecraft_gui_scene::GuiPhase;
use mcrs_minecraft_gui_scene::GuiQuad;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::inverted_sprite;
use mcrs_minecraft_gui_scene::layer_stale;
use mcrs_minecraft_gui_scene::{GuiLayer, spawn_layer};

use crate::hud_visibility::{HudVisibility, hud_hidden};
use crate::level_loading_screen::LevelLoadingScreen;
use crate::spectator_blocks::SpectatorBlocks;

const CROSSHAIR: IVec2 = IVec2::splat(15);
const INDICATOR_FULL: IVec2 = IVec2::splat(16);
const INDICATOR_BAR: IVec2 = IVec2::new(16, 4);
const INDICATOR_LEFT_OF_CENTRE: i32 = 8;
const INDICATOR_BELOW_CENTRE: i32 = 9;
const PROGRESS_STEPS: f32 = 17.0;
const FULL_SPRITE_DELAY_LIMIT: f32 = 5.0;

const CHEST_BOAT_SUFFIX: &str = "_chest_boat";
const CHEST_RAFT_SUFFIX: &str = "_chest_raft";

const FULLY_CHARGED: AttackCharge = AttackCharge {
    counter: u32::MAX,
    delay: FULL_SPRITE_DELAY_LIMIT,
};

pub struct CrosshairPlugin;

impl Plugin for CrosshairPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CrosshairAim>()
            .init_resource::<SpectatorBlocks>()
            .add_systems(Startup, spawn_layer::<CrosshairLayer>)
            .add_systems(
                PostUpdate,
                (
                    index_spectator_blocks.run_if(resource_exists_and_changed::<Blocks>),
                    aim_crosshair.run_if(
                        any_with_component::<FrameTarget>
                            .or_else(not(resource_equals(CrosshairAim::default()))),
                    ),
                )
                    .chain()
                    .after(FrameTargetSystems),
            )
            .add_systems(
                PostUpdate,
                draw_crosshair
                    .run_if(
                        layer_stale::<CrosshairLayer>()
                            .or_else(any_match_filter::<Added<LevelLoadingScreen>>)
                            .or_else(any_component_removed::<LevelLoadingScreen>)
                            .or_else(resource_exists_and_changed::<DebugOverlay>)
                            .or_else(resource_exists_and_changed::<HudVisibility>)
                            .or_else(resource_exists_and_changed::<CameraMode>)
                            .or_else(resource_changed::<CrosshairAim>)
                            .or_else(any_match_filter::<Added<Player>>)
                            .or_else(
                                any_match_filter::<(
                                    With<Player>,
                                    Or<(
                                        Changed<PlayerGameMode>,
                                        Changed<AttackCounter>,
                                        Changed<AttributeInstances>,
                                    )>,
                                )>,
                            )
                            .or_else(resource_changed::<GuiTick>.and_then(charging))
                            .or_else(any_component_removed::<Player>)
                            .or_else(any_component_removed::<PlayerGameMode>)
                            .or_else(any_component_removed::<AttackCounter>)
                            .or_else(any_component_removed::<AttributeInstances>),
                    )
                    .after(aim_crosshair)
                    .in_set(GuiPhase::Draw),
            );
    }
}

#[derive(Component, Default)]
#[require(GuiLayer = GuiLayer::new(GuiBand::Hud, 0))]
pub struct CrosshairLayer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CrosshairView {
    level_loading: bool,
    hud_hidden: bool,
    first_person: bool,
    game_mode: GameMode,
    spectator_target: bool,
    crosshair_3d: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the client options do not store the option \"Attack Indicator\" yet"
    )
)]
enum AttackIndicatorOption {
    Off,
    Crosshair,
    Hotbar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AttackCharge {
    counter: u32,
    delay: f32,
}

impl AttackCharge {
    fn of(
        counter: Option<&AttackCounter>,
        attributes: Option<&AttributeInstances>,
        tick: Option<&GuiTick>,
    ) -> AttackCharge {
        let speed = attributes.and_then(|attributes| attributes.value(Attribute::AttackSpeed));
        let (Some(counter), Some(speed)) = (counter, speed) else {
            return FULLY_CHARGED;
        };
        AttackCharge {
            counter: counter.ticks(tick.map_or(0, |tick| tick.0)),
            delay: attack_delay(speed),
        }
    }

    fn charge(self) -> f32 {
        (self.counter as f32 / self.delay).clamp(0.0, 1.0)
    }

    fn charged_a_tick_ago(self) -> bool {
        AttackCharge {
            counter: self.counter.saturating_sub(1),
            ..self
        }
        .charge()
            >= 1.0
    }
}

fn charging(
    players: Query<(Option<&AttackCounter>, Option<&AttributeInstances>), With<Player>>,
    tick: Option<Res<GuiTick>>,
) -> bool {
    players.iter().any(|(counter, attributes)| {
        !AttackCharge::of(counter, attributes, tick.as_deref()).charged_a_tick_ago()
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Aim {
    #[default]
    Other,
    LivingInReach,
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CrosshairAim {
    spectator_target: bool,
    aim: Aim,
}

fn index_spectator_blocks(blocks: Res<Blocks>, mut table: ResMut<SpectatorBlocks>) {
    *table = SpectatorBlocks::of(&blocks.0);
}

fn aim_crosshair(
    player: Query<
        (
            &FrameTarget,
            &PlayerGameMode,
            &PhysicsTransform,
            Option<&LocalMotion>,
            Option<&Slots>,
            Option<&Selected>,
        ),
        With<Player>,
    >,
    entities: Query<(&ClientEntity, &SyncedData, Has<Living>)>,
    cats: Query<(&ClientEntity, &SyncedData, &Motion)>,
    mut stacks: Option<Stacks>,
    blocks: Option<Res<Blocks>>,
    store: Option<Res<ColumnStore>>,
    table: Res<SpectatorBlocks>,
    mut aim: ResMut<CrosshairAim>,
) {
    let Ok((FrameTarget(target), PlayerGameMode(mode), transform, motion, slots, selected)) =
        player.single()
    else {
        aim.set_if_neq(CrosshairAim::default());
        return;
    };
    let entity = match target {
        Some(Target::Entity(hit)) => entities.get(hit.entity).ok(),
        _ => None,
    };
    let in_reach = match target {
        Some(Target::Entity(hit)) => {
            let held = slots
                .zip(selected)
                .filter(|_| *mode != GameMode::Spectator)
                .and_then(|(slots, selected)| slots.get(usize::from(selected.0)));
            let range = held.and_then(|stack| stacks.as_mut()?.get::<AttackRange>(stack));
            let eye = transform.translation + DVec3::Y * f64::from(eye_height(motion));
            in_attack_reach(range, *mode, eye.distance(hit.point))
        }
        _ => true,
    };
    let living = in_reach && entity.is_some_and(|(_, data, living)| living && data.health > 0.0);
    let spectator_target = *mode == GameMode::Spectator
        && match (target, entity) {
            (Some(Target::Entity(_)), Some((client, ..))) => carries_chest(client.kind),
            (Some(Target::Block(hit)), _) => blocks.zip(store).is_some_and(|(blocks, store)| {
                let block_at = |pos| store.block(pos).unwrap_or(BlockStateId::AIR);
                let sitting_cat_above = |pos: BlockPos| sitting_cat_in_box_above(&cats, pos);
                table.is_target(&blocks.0, hit.pos, block_at, sitting_cat_above)
            }),
            _ => false,
        };
    aim.set_if_neq(CrosshairAim {
        spectator_target,
        aim: if living {
            Aim::LivingInReach
        } else {
            Aim::Other
        },
    });
}

fn sitting_cat_in_box_above(
    cats: &Query<(&ClientEntity, &SyncedData, &Motion)>,
    pos: BlockPos,
) -> bool {
    let above = DVec3::new(f64::from(pos.x), f64::from(pos.y + 1), f64::from(pos.z));
    let lid_box = Aabb::new(above, above + DVec3::ONE);
    cats.iter().any(|(client, data, motion)| {
        client.kind == EntityType::Cat
            && data.is_sitting()
            && dimensions(client, data).is_some_and(|size| {
                Aabb::of_body(motion.current.position, size.width, size.height).intersects(&lid_box)
            })
    })
}

fn in_attack_reach(range: Option<&AttackRange>, mode: GameMode, distance: f64) -> bool {
    let Some(range) = range else {
        return true;
    };
    let (min, max) = if mode == GameMode::Creative {
        (range.min_creative_reach, range.max_creative_reach)
    } else {
        (range.min_reach, range.max_reach)
    };
    let margin = f64::from(range.hitbox_margin);
    (f64::from(min) - margin..=f64::from(max) + margin).contains(&distance)
}

fn carries_chest(kind: EntityType) -> bool {
    let id = kind.as_static_str();
    matches!(kind, EntityType::ChestMinecart | EntityType::HopperMinecart)
        || id.ends_with(CHEST_BOAT_SUFFIX)
        || id.ends_with(CHEST_RAFT_SUFFIX)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Indicator {
    Hidden,
    Full,
    Bar { progress: i32 },
}

fn crosshair_shows(view: CrosshairView) -> bool {
    !view.level_loading
        && !view.hud_hidden
        && view.first_person
        && (view.game_mode != GameMode::Spectator || view.spectator_target)
        && !view.crosshair_3d
}

fn attack_indicator(option: AttackIndicatorOption, attack: AttackCharge, aim: Aim) -> Indicator {
    if option != AttackIndicatorOption::Crosshair {
        return Indicator::Hidden;
    }
    let charge = attack.charge();
    let charged = charge >= 1.0;
    if charged && aim == Aim::LivingInReach && attack.delay > FULL_SPRITE_DELAY_LIMIT {
        Indicator::Full
    } else if charged {
        Indicator::Hidden
    } else {
        Indicator::Bar {
            progress: (charge * PROGRESS_STEPS).floor() as i32,
        }
    }
}

fn push_crosshair(size: GuiSize, indicator: Indicator, quads: &mut Vec<GuiQuad>) {
    let crosshair_at = IVec2::new(
        (size.width - CROSSHAIR.x).div_euclid(2),
        (size.height - CROSSHAIR.y).div_euclid(2),
    );
    quads.push(inverted_sprite(crosshair_at, CROSSHAIR, "hud/crosshair"));
    let at = IVec2::new(
        size.width.div_euclid(2) - INDICATOR_LEFT_OF_CENTRE,
        size.height.div_euclid(2) + INDICATOR_BELOW_CENTRE,
    );
    match indicator {
        Indicator::Hidden => {}
        Indicator::Full => quads.push(inverted_sprite(
            at,
            INDICATOR_FULL,
            "hud/crosshair_attack_indicator_full",
        )),
        Indicator::Bar { progress } => {
            quads.push(inverted_sprite(
                at,
                INDICATOR_BAR,
                "hud/crosshair_attack_indicator_background",
            ));
            if progress > 0 {
                quads.push(GuiQuad::Clip {
                    rect: IRect::from_corners(at, at + IVec2::new(progress, INDICATOR_BAR.y)),
                });
                quads.push(inverted_sprite(
                    at,
                    INDICATOR_BAR,
                    "hud/crosshair_attack_indicator_progress",
                ));
                quads.push(GuiQuad::EndClip);
            }
        }
    }
}

fn draw_crosshair(
    player: Query<
        (
            &PlayerGameMode,
            Option<&AttackCounter>,
            Option<&AttributeInstances>,
        ),
        With<Player>,
    >,
    tick: Option<Res<GuiTick>>,
    aim: Res<CrosshairAim>,
    level_loading: Query<(), With<LevelLoadingScreen>>,
    overlay: Option<Res<DebugOverlay>>,
    hud: Option<Res<HudVisibility>>,
    mode: Option<Res<CameraMode>>,
    size: Res<GuiSize>,
    mut layer: Single<&mut GuiLayer, With<CrosshairLayer>>,
) {
    let out = layer.redraw();
    let Ok((PlayerGameMode(game_mode), counter, attributes)) = player.single() else {
        return;
    };
    let view = CrosshairView {
        level_loading: !level_loading.is_empty(),
        hud_hidden: hud_hidden(hud.as_deref()),
        first_person: mode.is_none_or(|mode| mode.is_first_person()),
        game_mode: *game_mode,
        spectator_target: aim.spectator_target,
        crosshair_3d: overlay.is_some_and(|overlay| overlay.0),
    };
    if !crosshair_shows(view) {
        return;
    }
    let attack = AttackCharge::of(counter, attributes, tick.as_deref());
    let indicator = attack_indicator(AttackIndicatorOption::Crosshair, attack, aim.aim);
    push_crosshair(*size, indicator, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use mcrs_minecraft_entity::attribute_bases;
    use mcrs_minecraft_entity::entity_type_keys::EntityType;
    use mcrs_minecraft_entity_attribute::InstanceEdit;
    use mcrs_minecraft_entity_visual::Placement;

    use mcrs_minecraft_client_world::block_target::EntityHit;

    use crate::hud_visibility::HudVisibilityPlugin;

    const SHOWN: CrosshairView = CrosshairView {
        level_loading: false,
        hud_hidden: false,
        first_person: true,
        game_mode: GameMode::Survival,
        spectator_target: false,
        crosshair_3d: false,
    };

    #[test]
    fn the_crosshair_shows_only_when_every_condition_holds() {
        let cases: [(&str, CrosshairView, bool); 10] = [
            ("survival with a miss", SHOWN, true),
            (
                "creative",
                CrosshairView {
                    game_mode: GameMode::Creative,
                    ..SHOWN
                },
                true,
            ),
            (
                "adventure",
                CrosshairView {
                    game_mode: GameMode::Adventure,
                    ..SHOWN
                },
                true,
            ),
            (
                "the level loading screen",
                CrosshairView {
                    level_loading: true,
                    ..SHOWN
                },
                false,
            ),
            (
                "the hidden HUD",
                CrosshairView {
                    hud_hidden: true,
                    ..SHOWN
                },
                false,
            ),
            (
                "third person",
                CrosshairView {
                    first_person: false,
                    ..SHOWN
                },
                false,
            ),
            (
                "spectator without a spectator target",
                CrosshairView {
                    game_mode: GameMode::Spectator,
                    ..SHOWN
                },
                false,
            ),
            (
                "spectator on a spectator target",
                CrosshairView {
                    game_mode: GameMode::Spectator,
                    spectator_target: true,
                    ..SHOWN
                },
                true,
            ),
            (
                "the 3D crosshair entry",
                CrosshairView {
                    crosshair_3d: true,
                    ..SHOWN
                },
                false,
            ),
            (
                "a spectator target with the 3D crosshair entry",
                CrosshairView {
                    game_mode: GameMode::Spectator,
                    spectator_target: true,
                    crosshair_3d: true,
                    ..SHOWN
                },
                false,
            ),
        ];
        for (name, view, shows) in cases {
            assert_eq!(crosshair_shows(view), shows, "{name}");
        }
    }

    const SWORD: f32 = 12.5;
    const HAND: f32 = 5.0;

    #[test]
    fn the_indicator_follows_the_option_the_charge_and_the_aim() {
        use AttackIndicatorOption::*;
        let attack = |counter, delay| AttackCharge { counter, delay };
        let cases: [(&str, AttackIndicatorOption, AttackCharge, Aim, Indicator); 9] = [
            ("off", Off, attack(6, SWORD), Aim::Other, Indicator::Hidden),
            (
                "hotbar",
                Hotbar,
                attack(6, SWORD),
                Aim::Other,
                Indicator::Hidden,
            ),
            (
                "an empty bar after a reset",
                Crosshair,
                attack(0, SWORD),
                Aim::Other,
                Indicator::Bar { progress: 0 },
            ),
            (
                "half a sword",
                Crosshair,
                attack(6, SWORD),
                Aim::Other,
                Indicator::Bar { progress: 8 },
            ),
            (
                "a sword one tick before the charge",
                Crosshair,
                attack(12, SWORD),
                Aim::LivingInReach,
                Indicator::Bar { progress: 16 },
            ),
            (
                "a hand at 0.8",
                Crosshair,
                attack(4, HAND),
                Aim::Other,
                Indicator::Bar { progress: 13 },
            ),
            (
                "a charged hand on a living entity",
                Crosshair,
                attack(5, HAND),
                Aim::LivingInReach,
                Indicator::Hidden,
            ),
            (
                "a charged sword on a living entity",
                Crosshair,
                attack(13, SWORD),
                Aim::LivingInReach,
                Indicator::Full,
            ),
            (
                "a charged sword with a miss",
                Crosshair,
                attack(13, SWORD),
                Aim::Other,
                Indicator::Hidden,
            ),
        ];
        for (name, option, attack, aim, expected) in cases {
            assert_eq!(attack_indicator(option, attack, aim), expected, "{name}");
        }
    }

    fn crosshair_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(CrosshairPlugin)
            .insert_resource(GuiSize {
                width: 480,
                height: 270,
                scale: 1,
            })
            .insert_resource(GuiTick(0))
            .init_resource::<Time<Real>>();
        let mut attributes = AttributeInstances::new(attribute_bases(EntityType::Player).unwrap());
        let _ = attributes.apply(Attribute::AttackSpeed, &InstanceEdit::SetBase(1.6));
        let player = app
            .world_mut()
            .spawn((
                Player,
                PlayerGameMode(GameMode::Survival),
                PhysicsTransform::from_translation(DVec3::ZERO),
                attributes,
            ))
            .id();
        (app, player)
    }

    fn shown(app: &mut App) -> Vec<GuiQuad> {
        let mut layer = app
            .world_mut()
            .query_filtered::<&GuiLayer, With<CrosshairLayer>>();
        layer.single(app.world()).unwrap().quads().to_vec()
    }

    #[test]
    fn chr_src_004_the_indicator_shows_the_charge_of_the_client_attack_counter() {
        let (mut app, player) = crosshair_app();
        app.update();
        assert_eq!(
            shown(&mut app),
            drawn(480, 270, Indicator::Bar { progress: 0 })
        );

        app.world_mut().resource_mut::<GuiTick>().0 = 6;
        app.update();
        assert_eq!(
            shown(&mut app),
            drawn(480, 270, Indicator::Bar { progress: 8 })
        );

        app.world_mut().resource_mut::<GuiTick>().0 = 13;
        app.update();
        assert_eq!(shown(&mut app), drawn(480, 270, Indicator::Hidden));

        app.world_mut()
            .get_mut::<AttackCounter>(player)
            .unwrap()
            .reset_at = 13;
        app.update();
        assert_eq!(
            shown(&mut app),
            drawn(480, 270, Indicator::Bar { progress: 0 })
        );
    }

    fn aim_at(app: &mut App, player: Entity, kind: EntityType, health: Option<f32>) {
        let mut target = app.world_mut().spawn((
            ClientEntity {
                network_id: 1,
                uuid: mcrs_minecraft_protocol::uuid::Uuid::from_u128(1),
                kind,
            },
            SyncedData {
                health: health.unwrap_or(1.0),
                ..SyncedData::default()
            },
        ));
        if health.is_some() {
            target.insert(Living::default());
        }
        let entity = target.id();
        app.world_mut().get_mut::<FrameTarget>(player).unwrap().0 =
            Some(Target::Entity(EntityHit {
                entity,
                point: bevy::math::DVec3::ZERO,
            }));
    }

    #[test]
    fn chr_atk_002_the_full_sprite_shows_on_a_living_entity_with_health() {
        let cases = [
            (
                "a pig with health",
                EntityType::Pig,
                Some(10.0),
                Indicator::Full,
            ),
            ("a dead pig", EntityType::Pig, Some(0.0), Indicator::Hidden),
            ("a boat", EntityType::OakBoat, None, Indicator::Hidden),
        ];
        for (name, kind, health, expected) in cases {
            let (mut app, player) = crosshair_app();
            app.world_mut().resource_mut::<GuiTick>().0 = 13;
            aim_at(&mut app, player, kind, health);
            app.update();
            assert_eq!(shown(&mut app), drawn(480, 270, expected), "{name}");
        }
    }

    const SPEAR: AttackRange = AttackRange {
        min_reach: 2.0,
        max_reach: 4.5,
        min_creative_reach: 2.0,
        max_creative_reach: 6.5,
        hitbox_margin: 0.125,
        mob_factor: 0.5,
    };

    #[test]
    fn chr_atk_002_the_full_sprite_needs_the_hit_point_in_the_attack_range_of_the_held_item() {
        use GameMode::*;
        use Indicator::*;
        use mcrs_minecraft_engine_item::{HolderCommandsExt, ItemPlugin};
        use mcrs_minecraft_engine_registries::test_item_table;
        use mcrs_minecraft_item_component::{Count, Kind};
        use mcrs_minecraft_item_stack::ItemStack;

        let spear = Some(SPEAR);
        let cases = [
            ("no component", None, Survival, 1.5, Full),
            ("no component far", None, Survival, 9.0, Full),
            ("inside", spear, Survival, 3.0, Full),
            ("too close", spear, Survival, 1.5, Hidden),
            ("too far", spear, Survival, 5.0, Hidden),
            ("near edge", spear, Survival, 1.875, Full),
            ("far edge", spear, Adventure, 4.625, Full),
            ("past the far edge", spear, Adventure, 4.7, Hidden),
            ("creative far", spear, Creative, 6.0, Full),
            ("survival same", spear, Survival, 6.0, Hidden),
        ];
        let table = test_item_table();
        let eye = f64::from(eye_height(None));
        for (name, range, mode, distance, expected) in cases {
            let (mut app, player) = crosshair_app();
            app.add_plugins(ItemPlugin::default())
                .insert_resource(test_item_table());
            let mut stack = ItemStack::new(Kind(1), Count::new(1).unwrap());
            if let Some(range) = range {
                stack = stack.set(range, &table);
            }
            let world = app.world_mut();
            world.entity_mut(player).insert(Selected(0));
            world
                .commands()
                .entity(player)
                .load_inventory(vec![Some(stack)]);
            world.flush();
            world.resource_mut::<GuiTick>().0 = 13;
            world.get_mut::<PlayerGameMode>(player).unwrap().0 = mode;
            aim_at(&mut app, player, EntityType::Pig, Some(10.0));
            let mut target = app.world_mut().get_mut::<FrameTarget>(player).unwrap();
            if let Some(Target::Entity(hit)) = &mut target.0 {
                hit.point = DVec3::new(0.0, eye, distance);
            }
            app.update();
            assert_eq!(shown(&mut app), drawn(480, 270, expected), "{name}");
        }
    }

    #[test]
    fn chr_show_002_a_spectator_sees_the_crosshair_on_an_entity_with_a_chest() {
        let cases = [
            (EntityType::ChestMinecart, true),
            (EntityType::HopperMinecart, true),
            (EntityType::OakChestBoat, true),
            (EntityType::BambooChestRaft, true),
            (EntityType::OakBoat, false),
            (EntityType::Minecart, false),
        ];
        for (kind, shows) in cases {
            let (mut app, player) = crosshair_app();
            app.world_mut().resource_mut::<GuiTick>().0 = 13;
            app.world_mut().get_mut::<PlayerGameMode>(player).unwrap().0 = GameMode::Spectator;
            aim_at(&mut app, player, kind, None);
            app.update();
            assert_eq!(!shown(&mut app).is_empty(), shows, "{kind:?}");
        }
    }

    #[test]
    fn chr_show_002_a_sitting_cat_in_the_box_above_blocks_the_lid() {
        let lid = BlockPos::new(0, 0, 0);
        let cases = [
            ("sitting cat above", true, DVec3::new(0.5, 1.0, 0.5), true),
            (
                "standing cat above",
                false,
                DVec3::new(0.5, 1.0, 0.5),
                false,
            ),
            (
                "sitting cat touching the top",
                true,
                DVec3::new(0.5, 2.0, 0.5),
                false,
            ),
            (
                "sitting cat touching the side",
                true,
                DVec3::new(1.0 + f64::from(0.6_f32 / 2.0), 1.0, 0.5),
                false,
            ),
            (
                "sitting cat beside the chest",
                true,
                DVec3::new(0.5, 0.0, 0.5),
                false,
            ),
        ];
        for (name, sitting, position, expected) in cases {
            let mut world = World::new();
            world.spawn((
                ClientEntity {
                    network_id: 1,
                    uuid: mcrs_minecraft_protocol::uuid::Uuid::from_u128(1),
                    kind: EntityType::Cat,
                },
                SyncedData {
                    tame_flags: u8::from(sitting),
                    ..SyncedData::default()
                },
                Motion::new(Placement::new(position, 0.0, 0.0), DVec3::ZERO),
            ));
            let found = world
                .run_system_once(move |cats: Query<(&ClientEntity, &SyncedData, &Motion)>| {
                    sitting_cat_in_box_above(&cats, lid)
                })
                .unwrap();
            assert_eq!(found, expected, "{name}");
        }
    }

    fn press_f1(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::F1);
        keys.press(KeyCode::F1);
        app.update();
    }

    #[test]
    fn chr_show_001_the_key_f1_hides_the_crosshair_and_shows_it_again() {
        let (mut app, _) = crosshair_app();
        app.add_plugins(HudVisibilityPlugin)
            .init_resource::<ButtonInput<KeyCode>>();
        app.world_mut().resource_mut::<GuiTick>().0 = 13;
        app.update();
        let shown_crosshair = drawn(480, 270, Indicator::Hidden);
        assert_eq!(shown(&mut app), shown_crosshair);

        press_f1(&mut app);
        assert_eq!(shown(&mut app), []);

        press_f1(&mut app);
        assert_eq!(shown(&mut app), shown_crosshair);
    }

    #[test]
    fn chr_show_001_the_crosshair_hides_in_third_person() {
        let (mut app, _) = crosshair_app();
        app.insert_resource(CameraMode::FirstPerson);
        app.world_mut().resource_mut::<GuiTick>().0 = 13;
        app.update();
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(shown(&mut app), drawn(480, 270, Indicator::Hidden));

        app.insert_resource(CameraMode::ThirdPersonBack);
        app.update();
        assert_eq!(shown(&mut app), []);
    }

    fn drawn(width: i32, height: i32, indicator: Indicator) -> Vec<GuiQuad> {
        let size = GuiSize {
            width,
            height,
            scale: 1,
        };
        let mut quads = Vec::new();
        push_crosshair(size, indicator, &mut quads);
        quads
    }

    fn at(x: i32, y: i32, size: IVec2, region: &'static str) -> GuiQuad {
        inverted_sprite(IVec2::new(x, y), size, region)
    }

    #[test]
    fn the_crosshair_and_the_indicator_sit_at_the_centre() {
        let crosshair = |x, y| at(x, y, CROSSHAIR, "hud/crosshair");
        let background = at(
            232,
            144,
            INDICATOR_BAR,
            "hud/crosshair_attack_indicator_background",
        );
        let cases = [
            (480, 270, Indicator::Hidden, vec![crosshair(232, 127)]),
            (
                481,
                271,
                Indicator::Full,
                vec![
                    crosshair(233, 128),
                    at(
                        232,
                        144,
                        INDICATOR_FULL,
                        "hud/crosshair_attack_indicator_full",
                    ),
                ],
            ),
            (
                480,
                270,
                Indicator::Bar { progress: 0 },
                vec![crosshair(232, 127), background],
            ),
            (
                480,
                270,
                Indicator::Bar { progress: 8 },
                vec![
                    crosshair(232, 127),
                    background,
                    GuiQuad::Clip {
                        rect: IRect::new(232, 144, 240, 148),
                    },
                    at(
                        232,
                        144,
                        INDICATOR_BAR,
                        "hud/crosshair_attack_indicator_progress",
                    ),
                    GuiQuad::EndClip,
                ],
            ),
        ];
        for (width, height, indicator, expected) in cases {
            assert_eq!(
                drawn(width, height, indicator),
                expected,
                "{width}x{height} {indicator:?}"
            );
        }
    }
}
