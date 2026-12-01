use crate::camera_distance::{self, ThirdPerson, View, VisualShapes};
use crate::input;
use bevy::camera::CameraUpdateSystems;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::common_conditions::input_just_pressed;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::Msaa;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_client_options::{ClientOptions, VIEW_DISTANCE_DEFAULT};
use mcrs_minecraft_client_world::local_motion::{self, LocalMotion};
use mcrs_minecraft_client_world::local_player::{LocalPlayerTick, Sprint};
use mcrs_minecraft_client_world::player::{Player, look_direction};
use mcrs_minecraft_client_world::player_view::{ChunkCacheRadius, RequestedViewDistance};
use mcrs_minecraft_client_world::previous_position::PreviousPosition;
use mcrs_minecraft_engine_world::entity::physics::Transform as PhysicsTransform;
use mcrs_minecraft_entity_attribute::AttributeInstances;
use mcrs_minecraft_entity_visual::CameraMode;
use mcrs_minecraft_game_mode::Abilities;
use mcrs_minecraft_render::{CameraOrigin, RenderDistance};

const DEFAULT_WALKING_SPEED: f32 = 0.1;
const BASE_MOVEMENT_SPEED: f32 = 0.1;
const SPRINT_SPEED_MODIFIER: f32 = 0.3;
const MIN_MOVEMENT_SPEED: f64 = 0.0;
const MAX_MOVEMENT_SPEED: f64 = 1024.0;
const FLYING_MODIFIER: f32 = 1.1;
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 1.5;
const NEAR_PLANE: f32 = 0.05;
const BLOCKS_PER_CHUNK_OF_RENDER_DISTANCE: f32 = 64.0;
const CLOUD_RANGE: u8 = 128;
const BLOCKS_PER_CHUNK_OF_CLOUD_RANGE: f32 = 16.0;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FovOptions>()
            .init_resource::<VisualShapes>()
            .init_resource::<CameraMode>()
            .init_resource::<PerspectivePresses>()
            .insert_resource(RenderDistance(VIEW_DISTANCE_DEFAULT))
            .register_required_components::<Player, Transform>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                (
                    count_perspective_press
                        .run_if(input_just_pressed(KeyCode::F5))
                        .run_if(input::cursor_grabbed_without_screen),
                    discard_perspective_presses
                        .run_if(presses_counted)
                        .run_if(not(input::cursor_grabbed_without_screen)),
                ),
            )
            .add_systems(
                FixedUpdate,
                (
                    apply_perspective_presses.run_if(presses_counted),
                    tick_camera,
                )
                    .chain()
                    .before(LocalPlayerTick),
            )
            .add_systems(
                PostUpdate,
                (
                    camera_distance::index_visual_shapes
                        .run_if(resource_exists_and_changed::<Blocks>),
                    place_camera,
                    project_render_distance.run_if(
                        resource_exists_and_changed::<RequestedViewDistance>
                            .or_else(any_match_filter::<Changed<ChunkCacheRadius>>),
                    ),
                    follow_render_distance.run_if(resource_changed::<RenderDistance>),
                )
                    .chain()
                    .before(TransformSystems::Propagate)
                    .before(CameraUpdateSystems),
            );
    }
}

#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PlayerCamera;

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct FovOptions {
    pub fov: u8,
    pub effect_scale: f32,
}

impl Default for FovOptions {
    fn default() -> Self {
        let options = ClientOptions::default();
        Self {
            fov: options.fov,
            effect_scale: options.fov_effect_scale,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Smoothed {
    current: f32,
    previous: f32,
}

impl Smoothed {
    fn settled(value: f32) -> Self {
        Self {
            current: value,
            previous: value,
        }
    }

    fn approach(&mut self, target: f32) {
        self.previous = self.current;
        self.current += (target - self.current) * 0.5;
    }

    fn clamp(&mut self, min: f32, max: f32) {
        self.current = self.current.clamp(min, max);
    }

    #[must_use]
    fn at(self, partial_tick: f32) -> f32 {
        self.previous + (self.current - self.previous) * partial_tick
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ViewFilters {
    eye: Smoothed,
    zoom: Smoothed,
}

impl ViewFilters {
    fn tick(&mut self, eye_height: f32, target_zoom: f32) {
        self.eye.approach(eye_height);
        self.zoom.approach(target_zoom);
        self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

#[derive(Component, Debug, Default)]
struct CameraFilters(Option<ViewFilters>);

impl CameraFilters {
    fn get_or_settle(&mut self, eye_height: f32, target_zoom: f32) -> &mut ViewFilters {
        self.0.get_or_insert(ViewFilters {
            eye: Smoothed::settled(eye_height),
            zoom: Smoothed::settled(target_zoom),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Motion {
    flying: bool,
    sprinting: bool,
}

#[must_use]
fn movement_speed(sprinting: bool) -> f32 {
    let mut speed = f64::from(BASE_MOVEMENT_SPEED);
    if sprinting {
        speed *= 1.0 + f64::from(SPRINT_SPEED_MODIFIER);
    }
    speed.clamp(MIN_MOVEMENT_SPEED, MAX_MOVEMENT_SPEED) as f32
}

#[must_use]
fn target_zoom(motion: Motion, walking_speed: f32, effect_scale: f32) -> f32 {
    let mut modifier = 1.0;
    if motion.flying {
        modifier *= FLYING_MODIFIER;
    }
    if walking_speed != 0.0 {
        modifier *= (movement_speed(motion.sprinting) / walking_speed + 1.0) / 2.0;
    }
    1.0 + (modifier - 1.0) * effect_scale
}

#[must_use]
fn field_of_view(options: FovOptions, zoom: Smoothed, partial_tick: f32) -> f32 {
    f32::from(options.fov) * zoom.at(partial_tick)
}

#[must_use]
fn orientation(yaw: f32, pitch: f32) -> Quat {
    Transform::IDENTITY
        .looking_to(
            look_direction(yaw, pitch),
            look_direction(yaw, pitch - 90.0),
        )
        .rotation
}

#[must_use]
fn render_distance(requested: u8, server_radius: i32) -> u8 {
    match u8::try_from(server_radius) {
        Ok(radius) if radius > 0 => requested.min(radius),
        _ => requested,
    }
}

#[must_use]
fn far_plane(render_distance: u8) -> f32 {
    (f32::from(render_distance) * BLOCKS_PER_CHUNK_OF_RENDER_DISTANCE)
        .max(f32::from(CLOUD_RANGE) * BLOCKS_PER_CHUNK_OF_CLOUD_RANGE)
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        PlayerCamera,
        CameraFilters::default(),
        Camera3d {
            depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING)
                .into(),
            ..default()
        },
        Msaa::Off,
        Tonemapping::None,
        Projection::Perspective(PerspectiveProjection {
            fov: f32::from(FovOptions::default().fov).to_radians(),
            near: NEAR_PLANE,
            near_clip_plane: Vec4::new(0.0, 0.0, -1.0, -NEAR_PLANE),
            far: far_plane(VIEW_DISTANCE_DEFAULT),
            ..default()
        }),
    ));
}

fn project_render_distance(
    requested: Option<Res<RequestedViewDistance>>,
    server: Option<Single<&ChunkCacheRadius>>,
    mut distance: ResMut<RenderDistance>,
) {
    let Some(requested) = requested else {
        return;
    };
    distance.set_if_neq(RenderDistance(render_distance(
        requested.0,
        server.map_or(0, |radius| radius.0),
    )));
}

fn follow_render_distance(
    distance: Res<RenderDistance>,
    mut projection: Single<&mut Projection, With<PlayerCamera>>,
) {
    let far = far_plane(distance.0);
    if let Projection::Perspective(perspective) = projection.as_ref()
        && perspective.far != far
        && let Projection::Perspective(perspective) = projection.as_mut()
    {
        perspective.far = far;
    }
}

fn flies(motion: Option<&LocalMotion>) -> bool {
    motion.is_some_and(|motion| motion.0.flight0)
}

fn walking_speed(abilities: Option<&Abilities>) -> f32 {
    abilities.map_or(DEFAULT_WALKING_SPEED, |abilities| abilities.walking_speed)
}

#[derive(Resource, Default, PartialEq, Eq)]
struct PerspectivePresses(u32);

fn presses_counted(presses: Res<PerspectivePresses>) -> bool {
    presses.0 > 0
}

fn count_perspective_press(mut presses: ResMut<PerspectivePresses>) {
    let counted = PerspectivePresses(presses.0.saturating_add(1));
    presses.set_if_neq(counted);
}

fn discard_perspective_presses(mut presses: ResMut<PerspectivePresses>) {
    presses.set_if_neq(PerspectivePresses(0));
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::missed_set_if_neq,
        reason = "each counted press moves the mode one step, so the mode changes"
    )
)]
fn apply_perspective_presses(
    mut presses: ResMut<PerspectivePresses>,
    mut mode: ResMut<CameraMode>,
) {
    let count = presses.0;
    presses.set_if_neq(PerspectivePresses(0));
    for _ in 0..count {
        *mode = mode.next();
    }
}

fn tick_camera(
    options: Res<FovOptions>,
    player: Single<(Option<&LocalMotion>, Option<&Abilities>, &Sprint), With<Player>>,
    mut filters: Single<&mut CameraFilters, With<PlayerCamera>>,
) {
    let (motion, abilities, sprint) = *player;
    let eye = local_motion::eye_height(motion);
    let flight = Motion {
        flying: flies(motion),
        sprinting: sprint.active,
    };
    let zoom = target_zoom(flight, walking_speed(abilities), options.effect_scale);
    filters.get_or_settle(eye, zoom).tick(eye, zoom);
}

fn place_camera(
    time: Res<Time<Fixed>>,
    options: Res<FovOptions>,
    player: Single<
        (
            &PhysicsTransform,
            &PreviousPosition,
            Option<&LocalMotion>,
            Option<&Abilities>,
            &Sprint,
            Option<&AttributeInstances>,
            &mut Transform,
        ),
        With<Player>,
    >,
    third_person: ThirdPerson,
    camera: Single<
        (&mut CameraFilters, &mut Transform, &mut Projection),
        (With<PlayerCamera>, Without<Player>),
    >,
    origin: Option<ResMut<CameraOrigin>>,
) {
    let (current, previous, motion, abilities, sprint, instances, mut body) = player.into_inner();
    let (mut filters, mut camera, mut projection) = camera.into_inner();
    let flight = Motion {
        flying: flies(motion),
        sprinting: sprint.active,
    };
    let filters = *filters.get_or_settle(
        local_motion::eye_height(motion),
        target_zoom(flight, walking_speed(abilities), options.effect_scale),
    );
    let partial_tick = time.overstep_fraction();

    let frame_position = previous.lerp(current.translation, time.overstep_fraction_f64());
    let eye = frame_position + DVec3::Y * f64::from(filters.eye.at(partial_tick));
    let fov_degrees = field_of_view(*options, filters.zoom, partial_tick);
    let mode = third_person.mode();
    let (yaw, pitch) =
        camera_distance::view_angles(mode, current.rotation.yaw(), current.rotation.pitch());
    let position = if mode.is_first_person() {
        eye
    } else {
        let direction = look_direction(yaw, pitch).as_dvec3().normalize();
        let view = View {
            position: eye,
            direction,
        };
        let distance = third_person.distance(instances, view);
        eye - direction * f64::from(distance)
    };
    let placed = Transform {
        translation: position.as_vec3(),
        rotation: orientation(yaw, pitch),
        ..Transform::IDENTITY
    };
    camera.set_if_neq(placed);
    body.set_if_neq(Transform::from_translation(frame_position.as_vec3()));
    if let Some(mut origin) = origin {
        origin.set_if_neq(CameraOrigin::of(position));
    }

    let fov = fov_degrees.to_radians();
    if let Projection::Perspective(perspective) = projection.as_ref()
        && perspective.fov != fov
        && let Projection::Perspective(perspective) = projection.as_mut()
    {
        perspective.fov = fov;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::ClientOptionsPlugin;
    use mcrs_minecraft_engine_world::entity::physics::Rotation;
    use mcrs_minecraft_physics::PlayerState;
    use mcrs_minecraft_pose::Pose;

    fn camera_far(app: &mut App) -> f32 {
        let mut cameras = app
            .world_mut()
            .query_filtered::<&Projection, With<PlayerCamera>>();
        match cameras.single(app.world()).unwrap() {
            Projection::Perspective(perspective) => perspective.far,
            other => panic!("the player camera has a perspective projection, not {other:?}"),
        }
    }

    fn render_distance_of(app: &App) -> u8 {
        app.world().resource::<RenderDistance>().0
    }

    #[test]
    fn render_distance_and_far_plane_follow_option_capped_by_server() {
        enum Change {
            Requested(u8),
            ServerRadius(i32),
        }
        let mut options = ClientOptions::default();
        options.view_distance = Some(12);
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Fixed>>()
            .add_plugins((
                ClientOptionsPlugin {
                    options,
                    file: None,
                    gui_scale: None,
                },
                CameraPlugin,
            ));
        let connection = app.world_mut().spawn(ChunkCacheRadius(10)).id();
        app.update();
        assert_eq!(render_distance_of(&app), 10, "o = 12 with v = 10");
        assert_eq!(
            camera_far(&mut app),
            2048.0,
            "r = 10 is inside the cloud range"
        );

        for (change, distance, far) in [
            (Change::Requested(96), 10, 2048.0),
            (Change::ServerRadius(0), 96, 6144.0),
            (Change::Requested(40), 40, 2560.0),
            (Change::ServerRadius(36), 36, 2304.0),
            (Change::Requested(2), 2, 2048.0),
        ] {
            match change {
                Change::Requested(columns) => {
                    app.world_mut()
                        .resource_mut::<ClientOptions>()
                        .map_unchanged(|options| &mut options.view_distance)
                        .set_if_neq(Some(columns));
                }
                Change::ServerRadius(radius) => {
                    app.world_mut()
                        .entity_mut(connection)
                        .insert(ChunkCacheRadius(radius));
                }
            }
            app.update();
            assert_eq!(render_distance_of(&app), distance);
            assert_eq!(camera_far(&mut app), far);
        }
    }

    #[test]
    fn without_client_options_the_render_distance_and_the_far_plane_keep_the_default() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Fixed>>()
            .add_plugins(CameraPlugin);
        app.world_mut().spawn(ChunkCacheRadius(4));
        app.update();
        assert_eq!(render_distance_of(&app), VIEW_DISTANCE_DEFAULT);
        assert_eq!(
            camera_far(&mut app),
            6144.0,
            "the default render distance is 96"
        );
    }

    #[test]
    fn zoom_halves_its_way_to_target_when_sprint_starts_while_flying() {
        let options = FovOptions::default();
        let flying = Motion {
            flying: true,
            sprinting: false,
        };
        let sprinting = Motion {
            flying: true,
            sprinting: true,
        };
        let walking_speed = DEFAULT_WALKING_SPEED;
        let start = target_zoom(flying, walking_speed, options.effect_scale);
        assert!((start - 1.1).abs() < 1e-6, "flying alone is {start}");
        let target = target_zoom(sprinting, walking_speed, options.effect_scale);
        let mut filters = ViewFilters {
            eye: Smoothed::settled(local_motion::eye_height(None)),
            zoom: Smoothed::settled(start),
        };
        for expected in [82.775, 85.6625, 87.10625, 87.828125, 88.18906] {
            filters.tick(local_motion::eye_height(None), target);
            let fov = f32::from(options.fov) * filters.zoom.current;
            assert!((fov - expected).abs() < 1e-4, "{fov} != {expected}");
        }
        let between = field_of_view(options, filters.zoom, 0.25);
        assert!(
            (between - 87.918_36).abs() < 1e-3,
            "a quarter of the way from 87.828125 to 88.18906 is {between}"
        );
    }

    #[test]
    fn the_eye_filter_moves_half_of_the_way_to_the_eye_height_of_a_crouch() {
        let mut state = PlayerState::default();
        let standing = local_motion::eye_height(Some(&LocalMotion(state)));
        state.pose = Pose::Crouching;
        let crouching = local_motion::eye_height(Some(&LocalMotion(state)));
        let mut eye = Smoothed::settled(standing);
        for expected in [0.175, 0.0875, 0.04375] {
            eye.approach(crouching);
            let step = eye.previous - eye.current;
            assert!((step - expected).abs() < 1e-5, "{step} != {expected}");
        }
        state.attributes.scale = 2.0;
        assert_eq!(local_motion::eye_height(Some(&LocalMotion(state))), 2.54);
    }

    #[test]
    fn the_camera_looks_along_the_facing_vector() {
        for (yaw, pitch) in [
            (0.0, 0.0),
            (-139.9493, 8.099984),
            (90.0, -30.0),
            (180.0, 45.0),
            (-90.0, 90.0),
            (45.0, -90.0),
        ] {
            let rotation = Rotation::new(yaw, pitch);
            let view = orientation(rotation.yaw(), rotation.pitch()) * Vec3::NEG_Z;
            let facing = look_direction(yaw, pitch);
            assert!(
                view.abs_diff_eq(facing, 1e-5),
                "({yaw}, {pitch}): {view:?} != {facing:?}"
            );
        }
    }

    fn press_f5(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F5);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::F5);
        keys.clear();
    }

    #[test]
    fn the_perspective_key_steps_the_mode_in_the_tick_and_a_screen_discards_the_presses() {
        use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Fixed>>()
            .add_plugins(CameraPlugin);
        let window = app
            .world_mut()
            .spawn((
                PrimaryWindow,
                CursorOptions {
                    grab_mode: CursorGrabMode::Locked,
                    ..default()
                },
            ))
            .id();
        let mode = |app: &App| *app.world().resource::<CameraMode>();
        press_f5(&mut app);
        assert_eq!(mode(&app), CameraMode::FirstPerson, "applied in the tick");
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(mode(&app), CameraMode::ThirdPersonBack);
        press_f5(&mut app);
        press_f5(&mut app);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            mode(&app),
            CameraMode::FirstPerson,
            "two presses, two steps"
        );
        press_f5(&mut app);
        app.world_mut()
            .get_mut::<CursorOptions>(window)
            .unwrap()
            .grab_mode = CursorGrabMode::None;
        app.update();
        press_f5(&mut app);
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(mode(&app), CameraMode::FirstPerson);
    }
}
