use crate::ability::{OpLevelAnnounced, PlayerFlying, PlayerOpLevel};
use crate::bus::{
    InboundPlayerSpawn, OutboundPlayerAttached, OutboundPlayerPacket, PacketPayload,
    PlayerInfoEntry, to,
};
use crate::client_view_distance::clamp_view_distance;
use crate::coordinator::clock::GameTime;
use crate::coordinator::default_game_mode::DefaultGameMode;
use crate::coordinator::ops::{DefaultOpLevel, OpList};
use crate::dimension_change::Arrival;
use crate::enter_level_packets::enter_level_packets;
use crate::game_mode::{self, ListedGameMode};
use crate::game_profile::GameProfile;
use crate::minecraft_entity::EntityBundle;
use crate::network_id;
use crate::op_level::AnnouncedOpLevel;
use crate::persisted_registry::PersistedSnapshot;
use crate::persistence;
use crate::persistence::{CarriedSnapshotExt, PersistedSnapshotExt};
use crate::player_bundle::PlayerBundle;
use crate::publish_player_tiles::AnnounceJoin;
use crate::saved_spawn::SavedSpawn;
use crate::spawn_override::SpawnOverride;
use crate::teleport::TeleportState;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::{MessageReader, MessageWriter};
use bevy_ecs::prelude::{Commands, Query, Res, SystemSet, With};
use bevy_ecs::world::World;
use bevy_math::DVec3;
use mcrs_minecraft_dimension::Dimension as DimensionKey;
use mcrs_minecraft_engine_world::entity::physics::{Rotation, Transform};
use mcrs_minecraft_engine_world::entity::player::chunk_view::PlayerViewDistance;
use mcrs_minecraft_engine_world::entity::player::chunk_view::SentChunkView;
use mcrs_minecraft_engine_world::game_rules::GameRules;
use mcrs_minecraft_engine_world::session::Owner;
use mcrs_minecraft_engine_world::tick_pace::TickPace;
use mcrs_minecraft_engine_world::world::dimension::{Dimension, DimensionTypeId, InDimension};
use mcrs_minecraft_engine_world::world::lifecycle::simulation::SimulationDistance;
use mcrs_minecraft_entity_key::EntityUuid;
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_game_rule::GameRule;
use mcrs_minecraft_protocol::VarInt;
use mcrs_minecraft_protocol_game::clientbound::{ClientboundLogin, ClientboundPlayerAbilities};
use mcrs_minecraft_protocol_game::player::PlayerSpawnInfo;
use mcrs_minecraft_resource::ResourceKeyBuf;
use tracing::{debug, info};

const VIEW_DISTANCE_FALLBACK: u8 = 2;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InboundPlayerSpawnSet;

#[expect(
    clippy::too_many_arguments,
    reason = "a Bevy system: each resource and query is its own parameter so the scheduler sees the access"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one join writes the entity, its snapshot and its packets in the order the client reads them"
)]
pub(crate) fn consume_inbound_player_spawn(
    mut reader: MessageReader<InboundPlayerSpawn>,
    mut attached: MessageWriter<OutboundPlayerAttached>,
    mut packet_writer: MessageWriter<OutboundPlayerPacket>,
    dims: Query<(Entity, &ResourceKeyBuf<DimensionKey>, &DimensionTypeId), With<Dimension>>,
    mut commands: Commands,
    simulation_distance: Res<SimulationDistance>,
    default_game_mode: Res<DefaultGameMode>,
    spawn_override: Option<Res<SpawnOverride>>,
    ops: Res<OpList>,
    default_op_level: Res<DefaultOpLevel>,
    mut announced_levels: MessageWriter<OpLevelAnnounced>,
    time: Res<GameTime>,
    game_rules: Option<Res<GameRules>>,
    saved_spawn: Option<Res<SavedSpawn>>,
    pace: Option<Res<TickPace>>,
) {
    for spawn in reader.read() {
        let Some((dim, dim_key, dimension_type)) = dims.iter().next() else {
            continue;
        };
        let Some(profile) = spawn.snapshot.profile() else {
            tracing::error!(session = ?spawn.session, "the join snapshot has no profile; the player is not spawned");
            continue;
        };
        let transform = join_transform(&spawn.snapshot, saved_spawn.as_deref());
        let client_info = spawn.snapshot.client_info();
        let view_distance = spawn.snapshot.view_distance().map_or_else(
            || PlayerViewDistance {
                distance: clamp_view_distance(
                    client_info
                        .as_ref()
                        .map_or(VIEW_DISTANCE_FALLBACK, |info| info.view_distance),
                ),
                ..Default::default()
            },
            |view| PlayerViewDistance {
                distance: clamp_view_distance(view.distance),
                ..view
            },
        );
        let op_level = ops.level_of(&profile.id, *default_op_level);
        let arrival = Arrival::absolute(transform);
        let mut teleport_state = TeleportState::default();
        let login_teleport_id = teleport_state.sent(arrival.transform, *time);
        let new_entity = spawn_player_entity(
            commands.reborrow(),
            spawn,
            dim,
            arrival.transform,
            view_distance,
            op_level,
            default_game_mode.0,
            profile.clone(),
        );
        commands.entity(new_entity).insert(teleport_state);
        if let Some(info) = client_info {
            commands.entity(new_entity).insert(info);
        }
        let joined = spawn.snapshot.clone();
        commands.queue(move |world: &mut World| {
            persistence::apply_join_snapshot(world, new_entity, &joined);
        });
        let session = spawn.session;
        let wire_id = network_id::player_network_id(session);
        let spawn_pos = arrival.transform.translation;

        info!(
            "{} logged in with entity id {wire_id} in {dim_key} at ({:.2}, {:.2}, {:.2})",
            profile.username, spawn_pos.x, spawn_pos.y, spawn_pos.z
        );
        debug!(
            target: "mcrs_minecraft_engine::player",
            player = wire_id,
            ?session,
            "emit_play_login: emitting play ClientboundLogin for newly-materialized in-dim entity"
        );

        packet_writer.write(to(
            session,
            login_packet(
                spawn,
                wire_id,
                PlayerSpawnInfo::new(dimension_type.0, dim_key.clone(), default_game_mode.0),
                view_distance.distance,
                simulation_distance.horizontal,
                game_rules
                    .as_deref()
                    .is_none_or(|rules| !rules.is_on(GameRule::ImmediateRespawn)),
            ),
        ));
        packet_writer.write(to(
            session,
            PacketPayload::PlayerInfoUpdate {
                entries: vec![PlayerInfoEntry {
                    player_uuid: profile.id,
                    username: profile.username.clone(),
                    game_mode: default_game_mode.0,
                    listed: true,
                }],
            },
        ));
        let overridden = spawn_override.is_some();
        enter_level_packets(
            session,
            op_level,
            arrival.position_packet(login_teleport_id),
            join_flight(
                commands.reborrow(),
                new_entity,
                &spawn.snapshot,
                &default_game_mode,
                overridden,
            ),
            pace.as_deref(),
            |packet| {
                packet_writer.write(packet);
            },
        );

        announced_levels.write(OpLevelAnnounced {
            player: new_entity,
            session,
            level: op_level,
        });
        attached.write(OutboundPlayerAttached { session });
    }
}

fn join_transform(snapshot: &PersistedSnapshot, saved_spawn: Option<&SavedSpawn>) -> Transform {
    if let Some(transform) = snapshot.transform() {
        return transform;
    }
    let [x, y, z] = saved_spawn.map_or([0; 3], |spawn| spawn.0.pos);
    let [yaw, pitch] = snapshot.rotation().ok().flatten().unwrap_or_default();
    Transform {
        translation: DVec3::new(f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5),
        rotation: Rotation::new(yaw, pitch),
    }
}

fn join_flight(
    mut commands: Commands,
    player: Entity,
    snapshot: &PersistedSnapshot,
    default_mode: &DefaultGameMode,
    flying: bool,
) -> ClientboundPlayerAbilities {
    let mode = snapshot.saved_game_mode().unwrap_or(default_mode.0);
    let abilities = game_mode::abilities(mode, PlayerFlying(flying));
    if flying {
        commands
            .entity(player)
            .insert(PlayerFlying(abilities.flying));
    }
    abilities
}

fn login_packet(
    spawn: &InboundPlayerSpawn,
    wire_id: i32,
    player_spawn_info: PlayerSpawnInfo,
    view_distance: u8,
    simulation_distance: u8,
    show_death_screen: bool,
) -> PacketPayload {
    PacketPayload::PlayerLogin(ClientboundLogin {
        player_id: wire_id,
        hardcore: false,
        dimensions: spawn.dimensions.to_vec(),
        max_players: VarInt(100),
        chunk_radius: VarInt(i32::from(view_distance)),
        simulation_distance: VarInt(i32::from(simulation_distance)),
        reduced_debug_info: false,
        show_death_screen,
        do_limited_crafting: false,
        player_spawn_info,
        online_mode: false,
        enforces_secure_chat: false,
    })
}

fn spawn_player_entity(
    mut commands: Commands<'_, '_>,
    spawn: &InboundPlayerSpawn,
    dim: Entity,
    transform: Transform,
    view_distance: PlayerViewDistance,
    op_level: PlayerOpLevel,
    game_mode: GameMode,
    profile: GameProfile,
) -> Entity {
    commands
        .spawn((
            EntityBundle {
                minecraft_entity: Default::default(),
                dimension: InDimension(dim),
                transform,
                uuid: EntityUuid(profile.id),
            },
            PlayerBundle {
                game_mode: PlayerGameMode(game_mode),
                op_level,
                listed_game_mode: ListedGameMode(game_mode),
                announced_op_level: AnnouncedOpLevel(op_level),
                view_distance,
                ..Default::default()
            },
            SentChunkView::default(),
            AnnounceJoin,
            Owner(spawn.session),
            profile,
        ))
        .id()
}
