use bevy::prelude::*;
use mcrs_minecraft_client_world::local_player::LocalPlayerTick;
use mcrs_minecraft_client_world::player::Player;
use mcrs_minecraft_client_world::previous_position::PreviousPosition;
use mcrs_minecraft_client_world::session::InSession;
use mcrs_minecraft_engine_world::entity::physics::Transform as PhysicsTransform;
use mcrs_minecraft_entity::entity_type_keys::EntityType;
use mcrs_minecraft_entity_render::{EntitySlotSystems, EntityViews, FramePosed};
use mcrs_minecraft_entity_visual::{
    CameraEntity, CameraMode, ClientEntityTick, Living, Motion, PacketPath, Placement, Rotation,
    SyncedData, host_living_entity,
};
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_network::join::ServerProfile;
use mcrs_minecraft_pose::Pose;
use mcrs_minecraft_protocol_game::clientbound::ClientboundLogin;

pub struct LocalPlayerBodyPlugin;

impl Plugin for LocalPlayerBodyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_local_player_body)
            .add_systems(
                FixedUpdate,
                feed_local_player_tick
                    .after(LocalPlayerTick)
                    .before(ClientEntityTick),
            )
            .add_systems(
                PostUpdate,
                place_local_player_body.before(EntitySlotSystems),
            );
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalPlayerBody;

fn spawn_local_player_body(
    event: On<Received<ClientboundLogin>>,
    profiles: Query<&ServerProfile>,
    bodies: Query<(), With<LocalPlayerBody>>,
    mut commands: Commands,
) {
    if !bodies.is_empty() {
        return;
    }
    let Some(host) = profiles.get(event.entity).ok().and_then(|profile| {
        host_living_entity(EntityType::Player, profile.id, Placement::default())
    }) else {
        return;
    };
    commands.spawn((
        host,
        LocalPlayerBody,
        CameraEntity,
        EntityViews(0),
        FramePosed,
        InSession(event.entity),
    ));
}

#[must_use]
fn views_of(mode: CameraMode, data: &SyncedData, game_mode: GameMode) -> EntityViews {
    let drawn = !mode.is_first_person() || data.pose == Pose::Sleeping;
    let hidden = data.is_invisible() && game_mode != GameMode::Spectator;
    if !drawn || hidden {
        EntityViews(0)
    } else {
        EntityViews::WORLD
    }
}

fn feed_local_player_tick(
    player: Single<(&PhysicsTransform, &PreviousPosition), With<Player>>,
    body: Single<(&mut Motion, &mut Living), (With<LocalPlayerBody>, Without<Player>)>,
) {
    let (transform, previous) = player.into_inner();
    let (mut motion, mut living) = body.into_inner();
    let yaw = transform.rotation.yaw();
    let pitch = transform.rotation.pitch();
    motion.snap(Placement::new(**previous, yaw, pitch));
    motion.start(
        Some(PacketPath::Linear(transform.translation)),
        Some(Rotation { yaw, pitch }),
        1,
    );
    if living.head_yaw != yaw {
        living.head_yaw = yaw;
    }
}

fn place_local_player_body(
    time: Res<Time<Fixed>>,
    mode: Res<CameraMode>,
    player: Single<
        (
            &PhysicsTransform,
            &PreviousPosition,
            &SyncedData,
            Option<&PlayerGameMode>,
        ),
        With<Player>,
    >,
    body: Single<
        (&mut Motion, &mut SyncedData, &mut EntityViews),
        (With<LocalPlayerBody>, Without<Player>),
    >,
) {
    let (transform, previous, source, game_mode) = player.into_inner();
    let (mut motion, mut data, mut views) = body.into_inner();
    let yaw = transform.rotation.yaw();
    let placement = Placement::new(
        previous.lerp(transform.translation, time.overstep_fraction_f64()),
        yaw,
        transform.rotation.pitch(),
    );
    if motion.current != placement {
        motion.current = placement;
    }
    data.reborrow()
        .map_unchanged(|data| &mut data.pose)
        .set_if_neq(source.pose);
    views.set_if_neq(views_of(
        *mode,
        source,
        game_mode.map(|mode| mode.0).unwrap_or_default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::DVec3;
    use mcrs_minecraft_client_world::column_store::ColumnStore;
    use mcrs_minecraft_client_world::player_at::player_at;
    use mcrs_minecraft_entity_visual::EntityTickPlugin;

    fn app_with_body() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time<Fixed>>()
            .init_resource::<CameraMode>()
            .add_plugins(EntityTickPlugin::<ColumnStore>::default())
            .add_systems(FixedUpdate, feed_local_player_tick.before(ClientEntityTick))
            .add_systems(PostUpdate, place_local_player_body);
        let player = app
            .world_mut()
            .spawn((
                player_at(DVec3::new(10.0, 64.0, -3.0), 90.0, 15.0),
                SyncedData::default(),
            ))
            .id();
        let body = app
            .world_mut()
            .spawn((
                host_living_entity(EntityType::Player, Default::default(), Placement::default())
                    .unwrap(),
                LocalPlayerBody,
                EntityViews(0),
            ))
            .id();
        (app, player, body)
    }

    #[test]
    fn the_body_draws_in_third_person_at_the_player_and_hides_in_first_person() {
        let (mut app, _, body) = app_with_body();
        let views = |app: &App| app.world().get::<EntityViews>(body).copied();
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(views(&app), Some(EntityViews(0)));
        for (mode, expected) in [
            (CameraMode::ThirdPersonBack, EntityViews::WORLD),
            (CameraMode::ThirdPersonFront, EntityViews::WORLD),
            (CameraMode::FirstPerson, EntityViews(0)),
        ] {
            *app.world_mut().resource_mut::<CameraMode>() = mode;
            app.update();
            assert_eq!(views(&app), Some(expected), "{mode:?}");
        }
        let motion = app.world().get::<Motion>(body).unwrap();
        assert_eq!(motion.current.position, DVec3::new(10.0, 64.0, -3.0));
        assert_eq!(motion.current.yaw, 90.0);
        assert_eq!(motion.current.pitch, 15.0);
        assert_eq!(app.world().get::<Living>(body).unwrap().head_yaw, 90.0);
    }

    #[test]
    fn the_body_walks_with_the_player_and_its_yaw_lags_behind_the_head() {
        let (mut app, player, body) = app_with_body();
        let walk_speed = |app: &App| app.world().get::<Living>(body).unwrap().walk.speed;
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(walk_speed(&app), 0.0);
        let mut from = DVec3::new(10.0, 64.0, -3.0);
        for _ in 0..4 {
            app.world_mut().despawn(player);
            let next = app
                .world_mut()
                .spawn((player_at(from, 90.0, 15.0), SyncedData::default()))
                .id();
            from += DVec3::X * 0.2;
            app.world_mut()
                .get_mut::<PhysicsTransform>(next)
                .unwrap()
                .translation = from;
            app.world_mut().run_schedule(FixedUpdate);
        }
        let living = app.world().get::<Living>(body).unwrap();
        assert!(living.walk.speed > 0.0);
        assert!(living.walk.position > 0.0);
        assert!((living.body_yaw - 90.0).abs() <= 50.0);
        assert_eq!(living.head_yaw, 90.0);
        assert_ne!(living.body_yaw, living.head_yaw);
    }

    #[test]
    fn the_body_draws_by_the_mode_the_sleep_the_invisibility_and_the_game_mode() {
        use CameraMode::{FirstPerson, ThirdPersonBack};
        let cases = [
            (
                ThirdPersonBack,
                0x20,
                Pose::Standing,
                GameMode::Survival,
                false,
            ),
            (
                ThirdPersonBack,
                0x20,
                Pose::Standing,
                GameMode::Spectator,
                true,
            ),
            (ThirdPersonBack, 0, Pose::Standing, GameMode::Survival, true),
            (FirstPerson, 0, Pose::Standing, GameMode::Survival, false),
            (FirstPerson, 0, Pose::Sleeping, GameMode::Survival, true),
            (FirstPerson, 0x20, Pose::Sleeping, GameMode::Survival, false),
        ];
        for (mode, flags, pose, game_mode, drawn) in cases {
            let (mut app, player, body) = app_with_body();
            *app.world_mut().resource_mut::<CameraMode>() = mode;
            app.world_mut()
                .entity_mut(player)
                .insert(PlayerGameMode(game_mode));
            let mut data = app.world_mut().get_mut::<SyncedData>(player).unwrap();
            data.shared_flags = flags;
            data.pose = pose;
            app.update();
            let expected = if drawn {
                EntityViews::WORLD
            } else {
                EntityViews(0)
            };
            assert_eq!(
                app.world().get::<EntityViews>(body),
                Some(&expected),
                "{mode:?} {flags:#x} {pose:?} {game_mode:?}"
            );
        }
    }
}
