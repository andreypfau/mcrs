use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use mcrs_minecraft_client_world::local_motion::LocalMotion;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::session::InSession;
use mcrs_minecraft_entity::entity_type_keys::EntityType;
use mcrs_minecraft_entity_render::{
    EntitySlotSystems, EntityViews, FigureFrame, FigureView, FramePosed,
};
use mcrs_minecraft_entity_visual::{
    EntityLight, HostLight, Living, Motion, Placement, SyncedData, host_living_entity,
};
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_network::join::ServerProfile;
use mcrs_minecraft_pose::Pose;
use mcrs_minecraft_protocol_game::clientbound::ClientboundLogin;
use uuid::Uuid;

use crate::container_screen::place_container_figure;
use crate::creative_screen_plugin::place_creative_figure;
use crate::figure_points::figure_points;
use crate::figure_projection;
use mcrs_minecraft_gui_primitives::point;
use mcrs_minecraft_gui_scene::GuiPointer;
use mcrs_minecraft_gui_scene::GuiSize;
use mcrs_minecraft_gui_scene::window_framebuffer;
use mcrs_minecraft_gui_screen::ShowsFigure;
use mcrs_minecraft_gui_screen::TopScreen;

const FULL_LIGHT: EntityLight = EntityLight { block: 15, sky: 15 };

pub struct InventoryFigurePlugin;

impl Plugin for InventoryFigurePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_inventory_figure).add_systems(
            PostUpdate,
            pose_inventory_figure
                .after(place_container_figure)
                .after(place_creative_figure)
                .before(EntitySlotSystems)
                .run_if(
                    resource_exists::<FigureView>.and_then(
                        any_match_filter::<Changed<ShowsFigure>>
                            .or_else(any_match_filter::<Added<TopScreen>>)
                            .or_else(any_component_removed::<ShowsFigure>)
                            .or_else(any_component_removed::<TopScreen>)
                            .or_else(
                                any_match_filter::<(With<TopScreen>, With<ShowsFigure>)>.and_then(
                                    resource_changed::<GuiPointer>
                                        .or_else(resource_changed::<GuiSize>)
                                        .or_else(
                                            any_match_filter::<(
                                                With<PrimaryWindow>,
                                                Changed<Window>,
                                            )>,
                                        )
                                        .or_else(
                                            any_match_filter::<(
                                                With<Player>,
                                                Or<(Changed<SyncedData>, Changed<LocalMotion>)>,
                                            )>,
                                        ),
                                ),
                            ),
                    ),
                ),
        );
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InventoryFigure;

#[must_use]
pub fn inventory_figure(uuid: Uuid) -> Option<impl Bundle> {
    let host = host_living_entity(EntityType::Player, uuid, Placement::default())?;
    Some((
        host,
        InventoryFigure,
        EntityViews::FIGURE,
        FramePosed,
        HostLight,
        FULL_LIGHT,
    ))
}

pub(crate) fn spawn_inventory_figure(
    event: On<Received<ClientboundLogin>>,
    profiles: Query<&ServerProfile>,
    figures: Query<(), With<InventoryFigure>>,
    mut commands: Commands,
) {
    if !figures.is_empty() {
        return;
    }
    let Some(figure) = profiles
        .get(event.entity)
        .ok()
        .and_then(|profile| inventory_figure(profile.id))
    else {
        return;
    };
    commands.spawn((figure, InSession(event.entity)));
}

pub(crate) fn pose_inventory_figure(
    top: Option<Single<&ShowsFigure, With<TopScreen>>>,
    size: Res<GuiSize>,
    pointer: Res<GuiPointer>,
    window: Single<&Window, With<PrimaryWindow>>,
    player: Query<(&SyncedData, Option<&LocalMotion>), With<Player>>,
    mut figures: Query<
        (&mut Living, &mut Motion, &mut SyncedData),
        (With<InventoryFigure>, Without<Player>),
    >,
    mut view: ResMut<FigureView>,
) {
    let shown = player.single().ok().and_then(|(data, motion)| {
        let placement = top.as_deref().and_then(|figure| figure.0)?;
        (!data.is_invisible()).then_some((placement, motion))
    });
    let Some((placement, motion)) = shown else {
        view.set_if_neq(FigureView(None));
        return;
    };
    let pose = motion.map_or(Pose::Standing, |motion| motion.0.pose);
    let points = figure_points(placement, pose.player_dimensions());
    let angles = figure_projection::figure_angles(points.eye, point(pointer.point()).as_vec2());
    let frame = FigureFrame {
        clip_from_figure: figure_projection::clip_from_figure(
            points.feet,
            angles.tilt,
            window_framebuffer(&window),
            size.scale,
            placement.units_per_block,
        ),
        lights: figure_projection::figure_lights(angles.tilt),
    };
    view.set_if_neq(FigureView(Some(frame)));

    let body_yaw = -angles.turn;
    let head_yaw = 2.0 * body_yaw;
    let pitch = -angles.tilt;
    for (mut living, motion, data) in &mut figures {
        data.map_unchanged(|data| &mut data.pose).set_if_neq(pose);
        if living.body_yaw != body_yaw || living.head_yaw != head_yaw {
            living.body_yaw = body_yaw;
            living.head_yaw = head_yaw;
        }
        motion
            .map_unchanged(|motion| &mut motion.current.pitch)
            .set_if_neq(pitch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container_screen::SURVIVAL_FIGURE;
    use crate::figure_points::placed_at;
    use mcrs_minecraft_gui_screen::{GuiScreenPlugin, ScreenEntry, ScreenReplace};

    #[test]
    fn the_figure_view_follows_the_figure_of_the_top_screen() {
        let mut app = App::new();
        app.add_plugins((GuiScreenPlugin, InventoryFigurePlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<FigureView>()
            .init_resource::<GuiPointer>()
            .insert_resource(GuiSize {
                width: 427,
                height: 240,
                scale: 1,
            });
        let world = app.world_mut();
        world.spawn((Window::default(), PrimaryWindow));
        world.spawn((Player, SyncedData::default()));
        let entry = ScreenEntry {
            replace: ScreenReplace::None,
        };
        let inventory = world
            .spawn((
                entry,
                ShowsFigure(Some(placed_at(SURVIVAL_FIGURE, IVec2::new(125, 37)))),
            ))
            .id();
        let shown = |app: &mut App| {
            app.update();
            app.world().resource::<FigureView>().0.is_some()
        };
        assert!(shown(&mut app), "the inventory on top");
        let chat = app.world_mut().spawn(entry).id();
        assert!(!shown(&mut app), "a screen without a figure on top");
        app.world_mut().despawn(chat);
        assert!(shown(&mut app), "the inventory on top again");
        app.world_mut().despawn(inventory);
        assert!(!shown(&mut app), "the inventory closed");
    }

    #[test]
    fn the_figure_of_a_session_ends_with_the_session() {
        let mut world = World::new();
        world.add_observer(spawn_inventory_figure);
        let session = world
            .spawn(ServerProfile {
                id: Uuid::nil(),
                username: "host".to_owned(),
            })
            .id();
        for _ in 0..2 {
            world.trigger(Received::<ClientboundLogin>::new(
                session,
                Vec::new().into(),
            ));
            world.flush();
        }
        let mut figures = world.query_filtered::<(), With<InventoryFigure>>();
        assert_eq!(figures.iter(&world).count(), 1, "a second login keeps it");
        world.despawn(session);
        assert_eq!(figures.iter(&world).count(), 0);
    }
}
