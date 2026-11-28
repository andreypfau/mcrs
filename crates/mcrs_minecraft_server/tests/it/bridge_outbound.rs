use crate::mock_connection;

use bevy_ecs::entity::Entity;
use mcrs_minecraft_engine::muxer::bridge::bridge_outbound;
use mcrs_minecraft_engine::muxer::bridge_queue::{OutboundQueue, QueuedPacket};
use mcrs_minecraft_engine_shared::PacketTarget;
use smallvec::SmallVec;

use mcrs_minecraft_engine_world::session::PlayerSession;
use mock_connection::{
    build_bridge_world, build_bridge_world_with_sessions, drain_queue, marker_seq, register_player,
    register_session, run_system, spawn_connection, write_packet, write_packet_broadcast,
};

#[test]
fn a_packet_target_reaches_exactly_its_players() {
    #[derive(Debug)]
    enum Target {
        First,
        FirstDim,
        All,
        FirstLastAndAbsent,
    }

    for (target, expected) in [
        (Target::First, [1, 0, 0]),
        (Target::FirstDim, [1, 1, 0]),
        (Target::All, [1, 1, 1]),
        (Target::FirstLastAndAbsent, [1, 0, 1]),
    ] {
        let mut world = build_bridge_world();
        let dim_a = Entity::from_raw_u32(100).expect("nonzero");
        let dim_b = Entity::from_raw_u32(101).expect("nonzero");
        let sockets: Vec<Entity> = (0..3).map(|_| spawn_connection(&mut world)).collect();
        let players: Vec<(Entity, PlayerSession)> = sockets
            .iter()
            .zip([dim_a, dim_a, dim_b])
            .map(|(&socket, dim)| register_player(&mut world, socket, dim))
            .collect();

        let (packet_target, session) = match target {
            Target::First => (PacketTarget::SinglePlayer(players[0].1), players[0].1),
            Target::FirstDim => (PacketTarget::AllInDim(dim_a), PlayerSession(0)),
            Target::All => (PacketTarget::AllPlayers, PlayerSession(0)),
            Target::FirstLastAndAbsent => {
                let absent = PlayerSession(999);
                let set: SmallVec<[PlayerSession; 8]> =
                    SmallVec::from_slice(&[players[0].1, players[2].1, absent]);
                (PacketTarget::PlayerSet(set), PlayerSession(0))
            }
        };
        write_packet(&mut world, packet_target, session, 0, 1);
        run_system(&mut world, bridge_outbound);

        let delivered: Vec<usize> = sockets
            .iter()
            .map(|&socket| world.get::<OutboundQueue>(socket).unwrap().total_len())
            .collect();
        assert_eq!(delivered, expected, "{target:?}");
    }
}

#[test]
fn packet_target_missing_queue_counted() {
    let mut world = build_bridge_world();

    let dim = Entity::from_raw_u32(400).expect("nonzero");

    let socket_no_queue = world.spawn_empty().id();
    let (_, session) = register_player(&mut world, socket_no_queue, dim);

    let before = world
        .resource::<mcrs_minecraft_network::metrics::BridgeTelemetry>()
        .outbound_no_queue_total;

    write_packet(
        &mut world,
        PacketTarget::SinglePlayer(session),
        session,
        0,
        0,
    );

    run_system(&mut world, bridge_outbound);

    let after = world
        .resource::<mcrs_minecraft_network::metrics::BridgeTelemetry>()
        .outbound_no_queue_total;

    assert_eq!(
        after - before,
        1,
        "missing OutboundQueue should increment outbound_no_queue_total"
    );
}

#[test]
fn the_queue_drains_in_the_order_of_the_writes() {
    let mut world = build_bridge_world();

    let dim = Entity::from_raw_u32(500).expect("nonzero");
    let socket = spawn_connection(&mut world);
    let (_, session) = register_player(&mut world, socket, dim);

    for seq in [3, 2, 1] {
        write_packet(
            &mut world,
            PacketTarget::SinglePlayer(session),
            session,
            0,
            seq,
        );
    }

    run_system(&mut world, bridge_outbound);

    let seqs: Vec<u32> = drain_queue(&mut world, socket)
        .iter()
        .map(|p| match p {
            QueuedPacket::Payload(payload) => marker_seq(payload).unwrap(),
            _ => panic!("expected a payload"),
        })
        .collect();

    assert_eq!(seqs, vec![3, 2, 1]);
}

#[test]
fn a_shared_packet_changes_the_prediction_as_for_one_player() {
    use mcrs_minecraft_engine_shared::{OutboundPlayerPacket, PacketPayload};
    use mcrs_minecraft_protocol::VarInt;
    use mcrs_minecraft_protocol_game::block::BlockStateNumber;
    use mcrs_minecraft_protocol_game::clientbound::{
        ClientboundBlockEvent, ClientboundBlockUpdate,
    };
    use mcrs_voxel::BlockPos;

    let pos = BlockPos::new(1, 64, 0);
    for (data, changes_prediction) in [
        (
            PacketPayload::BlockUpdate(ClientboundBlockUpdate {
                block_pos: pos,
                block_state_id: BlockStateNumber(1),
            }),
            true,
        ),
        (
            PacketPayload::BlockEvent(ClientboundBlockEvent {
                pos,
                action: 0,
                param: 0,
                block: VarInt(1),
            }),
            false,
        ),
    ] {
        let mut world = build_bridge_world();
        let dim = Entity::from_raw_u32(500).expect("nonzero");
        let sockets = [spawn_connection(&mut world), spawn_connection(&mut world)];
        let lone = spawn_connection(&mut world);
        let lone_dim = Entity::from_raw_u32(501).expect("nonzero");
        for socket in sockets {
            register_player(&mut world, socket, dim);
        }
        let (_, lone_session) = register_player(&mut world, lone, lone_dim);
        for (target, session) in [
            (PacketTarget::AllInDim(dim), PlayerSession(0)),
            (PacketTarget::SinglePlayer(lone_session), lone_session),
        ] {
            world.write_message(OutboundPlayerPacket {
                target,
                data: data.clone(),
                session,
                epoch: 0,
            });
        }

        run_system(&mut world, bridge_outbound);

        let predicted: Vec<bool> = [sockets[0], sockets[1], lone]
            .into_iter()
            .flat_map(|socket| drain_queue(&mut world, socket))
            .map(|queued| queued.changes_prediction())
            .collect();
        assert_eq!(predicted, [changes_prediction; 3], "{data:?}");
    }
}

#[test]
fn broadcast_delivered_to_post_transfer_session() {
    let mut world = build_bridge_world_with_sessions();

    let dim = Entity::from_raw_u32(9998).expect("nonzero");
    let session = PlayerSession(1);
    let socket = spawn_connection(&mut world);
    register_session(&mut world, session, socket, 2);

    write_packet_broadcast(&mut world, PacketTarget::AllInDim(dim), 1);
    write_packet_broadcast(&mut world, PacketTarget::AllPlayers, 2);
    run_system(&mut world, bridge_outbound);
    assert_eq!(
        world.get::<OutboundQueue>(socket).unwrap().total_len(),
        2,
        "AllInDim + AllPlayers broadcasts must both reach a session at epoch 2 (broadcasts are not epoch-filtered)"
    );
}
