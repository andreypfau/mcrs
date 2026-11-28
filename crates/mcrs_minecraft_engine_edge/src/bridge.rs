use bevy_ecs::schedule::ScheduleLabel;

use bevy_ecs::entity::Entity;
use bevy_ecs::lifecycle::Add;
use bevy_ecs::message::{Message, Messages};
use bevy_ecs::observer::On;
use bevy_ecs::prelude::Commands;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::{Local, Populated, Query, Res, ResMut};
use bevy_ecs::world::World;

#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub struct OutboundFlush;

#[derive(Resource, Default)]
pub struct PendingConnections {
    connections: Vec<Entity>,
    visiting: Vec<Entity>,
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::exclusive_system,
        reason = "runs the outbound flush schedule, which needs the whole world"
    )
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::ungated_system,
        reason = "the flush schedule must run at the end of every fixed tick, because its own systems decide what to write"
    )
)]
pub fn run_outbound_flush(world: &mut World) {
    world.run_schedule(OutboundFlush);
}

pub fn run_pending_flush(world: &mut World) {
    if !world.contains_resource::<PendingConnections>() {
        return;
    }
    if let Err(error) = world.run_system_cached(bridge_outbound) {
        warn!("the outbound packets were not bridged: {error}");
    }
    if let Err(error) = world.run_system_cached(dispatch_pending) {
        warn!("the pending connections were not written: {error}");
    }
}

use bytes::{BufMut, Bytes, BytesMut};
use mcrs_minecraft_network::inbound_rate::{InboundPacketRate, InboundRateLimit};
use mcrs_minecraft_network::metrics::{BridgeTelemetry, Malformed, PacketDispatcher, PacketKind};
use mcrs_minecraft_network::{
    ConnectionState, Instant, PingLimits, PlayPings, RawConnection, ServerSideConnection,
    SharedAppend, SharedFrames, WriterWakes,
};
use mcrs_minecraft_protocol::packets::game::clientbound::ClientboundDisconnect;
use mcrs_minecraft_protocol::{Encode, Packet, WritePacket, anyhow};
use mcrs_minecraft_protocol_game::clientbound::{ClientboundPing, ClientboundPlayerInfoUpdate};
use mcrs_minecraft_protocol_game::player_list::{PlayerListActions, PlayerListEntry};
use mcrs_minecraft_text::Text;
use std::borrow::Cow;
use std::mem;
use tracing::{trace, warn};

use crate::bridge_queue::{EncodedPacket, OutboundQueue, QueuedPacket, payload_changes_prediction};
use crate::dim_inputs::DimInputs;
use crate::probes::Probes;
use crate::session::{HostAnchorRef, PendingInbound, SessionConnection};
use mcrs_minecraft_engine_shared::{
    InboundPlayerPacket, OutboundPlayerAttached, OutboundPlayerPacket, PacketPayload, PacketTarget,
};
use mcrs_minecraft_engine_world::session::{Place, Session, SessionAnchors, SessionPlacement};
use mcrs_minecraft_engine_world::world::channels::MAX_HELD_SERVERBOUND;
use mcrs_minecraft_move_validate::{Acknowledged, Action, MoveGuard, Report, Serverbound, Verdict};
use std::time::Duration;

pub fn attach_outbound_queue(
    add: On<Add<ServerSideConnection>>,
    limits: Option<Res<PingLimits>>,
    mut commands: Commands,
) {
    let probes = Probes::new(limits.as_deref().copied().unwrap_or_default());
    commands
        .entity(add.entity)
        .insert((OutboundQueue::default(), probes));
}

#[derive(Default)]
pub struct OutboundScratch {
    recipients: Vec<Entity>,
    buffer: PacketBuffer,
}

pub(crate) fn messages_pending<M: Message>(messages: Res<Messages<M>>) -> bool {
    !messages.is_empty()
}

pub(crate) fn inbound_held(sessions: Query<&PendingInbound>) -> bool {
    sessions.iter().any(|pending| !pending.0.is_empty())
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates the wire entries only for a player list update, which a join or a leave sends"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(1))]
pub fn bridge_outbound(
    mut messages: ResMut<Messages<OutboundPlayerPacket>>,
    anchors: Res<SessionAnchors>,
    sessions: Query<(&Session, &SessionPlacement, Option<&SessionConnection>)>,
    mut queues: Query<&mut OutboundQueue>,
    mut telemetry: ResMut<BridgeTelemetry>,
    mut pending: ResMut<PendingConnections>,
    mut scratch: Local<OutboundScratch>,
) {
    let OutboundScratch { recipients, buffer } = &mut *scratch;
    for msg in messages.drain() {
        telemetry.outbound_messages_consumed_total += 1;
        recipients.clear();
        resolve_recipients(&msg, &anchors, &sessions, recipients, &mut telemetry);
        let Some((&last, rest)) = recipients.split_last() else {
            continue;
        };
        let packet = if rest.is_empty() {
            QueuedPacket::from(msg.data)
        } else {
            match encode_once(buffer, msg.data, &mut telemetry) {
                Ok(packet) => packet,
                Err(error) => {
                    warn!("an outbound packet did not encode: {error:#}");
                    continue;
                }
            }
        };
        for &connection in rest {
            push_to_connection(
                queues.reborrow(),
                &mut telemetry,
                &mut pending,
                connection,
                packet.clone(),
            );
        }
        push_to_connection(
            queues.reborrow(),
            &mut telemetry,
            &mut pending,
            last,
            packet,
        );
    }
}

fn resolve_recipients(
    msg: &OutboundPlayerPacket,
    anchors: &SessionAnchors,
    sessions: &Query<(&Session, &SessionPlacement, Option<&SessionConnection>)>,
    recipients: &mut Vec<Entity>,
    telemetry: &mut BridgeTelemetry,
) {
    let mut add = |connection: Option<&SessionConnection>| match connection {
        Some(connection) => recipients.push(connection.entity()),
        None => telemetry.outbound_no_queue_total += 1,
    };
    match &msg.target {
        PacketTarget::SinglePlayer(target) => {
            let Some(anchor) = anchors.get(*target) else {
                return;
            };
            let Ok((session, placement, connection)) = sessions.get(anchor) else {
                return;
            };
            if session.0 == msg.session && msg.epoch == placement.epoch() {
                add(connection);
            }
        }
        PacketTarget::AllInDim(dim_entity) => {
            for (_, placement, connection) in sessions {
                if placement.place().dim() == Some(*dim_entity) {
                    add(connection);
                }
            }
        }
        PacketTarget::AllPlayers => {
            for (_, _, connection) in sessions {
                add(connection);
            }
        }
        PacketTarget::PlayerSet(set) => {
            for &target in set {
                if let Some(anchor) = anchors.get(target)
                    && let Ok((_, _, connection)) = sessions.get(anchor)
                {
                    add(connection);
                }
            }
        }
    }
}

fn encode_once(
    buffer: &mut PacketBuffer,
    payload: PacketPayload,
    telemetry: &mut BridgeTelemetry,
) -> anyhow::Result<QueuedPacket> {
    let queued = QueuedPacket::from(payload);
    let QueuedPacket::Payload(payload) = queued else {
        return Ok(queued);
    };
    let kind = payload.kind();
    let changes_prediction = payload_changes_prediction(&payload);
    if let Err(error) = write_payload(buffer, payload) {
        buffer.0.clear();
        return Err(error);
    }
    telemetry.encode_calls_total = telemetry.encode_calls_total.saturating_add(1);
    Ok(QueuedPacket::Encoded(EncodedPacket {
        kind,
        changes_prediction,
        packet: buffer.0.split().freeze(),
    }))
}

#[derive(Default)]
struct PacketBuffer(BytesMut);

impl WritePacket for PacketBuffer {
    fn write_packet_fallible<P>(&mut self, packet: &P) -> anyhow::Result<()>
    where
        P: Encode + Packet,
    {
        packet.encode_with_id((&mut self.0).writer())?;
        Ok(())
    }
}

fn push_to_connection(
    mut queues: Query<'_, '_, &mut OutboundQueue>,
    telemetry: &mut BridgeTelemetry,
    pending: &mut PendingConnections,
    connection: Entity,
    packet: QueuedPacket,
) {
    let Ok(mut queue) = queues.get_mut(connection) else {
        telemetry.outbound_no_queue_total += 1;
        return;
    };
    if queue.total_len() == 0 {
        pending.connections.push(connection);
    }
    queue.push_queued(packet);
}

type Writers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut OutboundQueue,
        &'static mut ServerSideConnection,
        Option<&'static mut Probes>,
        Option<&'static ConnectionState>,
    ),
>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flush {
    EndOfTick,
    BetweenTicks,
}

const STALLED_WRITER_BYTES: usize = 16 * mcrs_minecraft_network::MAX_QUEUED_BYTES_PER_SOCKET;

const STALLED_WRITER_TIME: Duration = Duration::from_secs(30);

const MAX_UNSENT_BYTES: usize = 256 * 1024 * 1024;

#[cfg_attr(
    feature = "telemetry-tracy",
    tracing::instrument(name = "network::dispatch_encode", skip_all)
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::blocking_in_system,
        reason = "the move guard measures the client timeout in real time, which the game clock does not follow"
    )
)]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only for a player list update, which a join or a leave sends, and for the disconnect text of a timed out connection: the wire entries and the translated text"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(5))]
pub fn dispatch_encode(
    mut players: Writers,
    mut commands: Commands,
    mut telemetry: ResMut<BridgeTelemetry>,
    mut pending: ResMut<PendingConnections>,
    mut every: Local<Vec<Entity>>,
    mut frames: Local<SharedFrames>,
    mut wakes: Local<WriterWakes>,
) {
    every.extend(players.iter().map(|(entity, ..)| entity));
    pending.connections.clear();
    dispatch_listed(
        players.reborrow(),
        &mut every,
        &mut pending.connections,
        commands.reborrow(),
        &mut telemetry,
        &mut frames,
        &mut wakes,
        Flush::EndOfTick,
    );
    every.clear();
}

pub fn dispatch_pending(
    mut players: Writers,
    mut commands: Commands,
    mut telemetry: ResMut<BridgeTelemetry>,
    mut pending: ResMut<PendingConnections>,
    mut frames: Local<SharedFrames>,
    mut wakes: Local<WriterWakes>,
) {
    let PendingConnections {
        connections,
        visiting,
    } = &mut *pending;
    mem::swap(connections, visiting);
    visiting.sort_unstable();
    visiting.dedup();
    dispatch_listed(
        players.reborrow(),
        visiting,
        connections,
        commands.reborrow(),
        &mut telemetry,
        &mut frames,
        &mut wakes,
        Flush::BetweenTicks,
    );
    visiting.clear();
}

fn dispatch_listed(
    mut players: Writers<'_, '_>,
    listed: &mut Vec<Entity>,
    left_behind: &mut Vec<Entity>,
    mut commands: Commands<'_, '_>,
    telemetry: &mut BridgeTelemetry,
    frames: &mut SharedFrames,
    wakes: &mut WriterWakes,
    flush: Flush,
) {
    listed.retain(|&entity| {
        let Ok((entity, queue, mut conn, ..)) = players.get_mut(entity) else {
            return false;
        };
        let writable = ready_to_write(entity, &mut conn, commands.reborrow(), telemetry, wakes);
        if writable {
            count_recipients(&queue, frames);
        }
        writable
    });
    for &entity in listed.iter() {
        let Ok((entity, mut queue, mut conn, probes, state)) = players.get_mut(entity) else {
            continue;
        };
        let layer_one = probes
            .filter(|_| state == Some(&ConnectionState::Game))
            .map(|probes| {
                let probes = probes.into_inner();
                LayerOne {
                    now: probes.since_origin(Instant::now()),
                    guard: &mut probes.guard,
                    pings: &mut probes.pings,
                    flush,
                }
            });
        if let Some(layer_one) = &layer_one
            && layer_one.pings.overdue(layer_one.now)
        {
            let reason = Text::translate("disconnect.timeout", []);
            conn.disconnect(ConnectionState::Game, reason).ok();
            commands.entity(entity).remove::<ServerSideConnection>();
            continue;
        }
        write_queue(
            entity,
            &mut queue,
            &mut conn.raw,
            telemetry,
            frames,
            layer_one,
        );
        conn.raw.send_written_deferred(wakes);
        if conn.raw.unsent_bytes() > 0 {
            left_behind.push(entity);
        }
    }
    wakes.wake_all();
    frames.clear();
}

fn count_recipients(queue: &OutboundQueue, frames: &mut SharedFrames) {
    for queued in queue.iter() {
        if let QueuedPacket::Encoded(encoded) = queued {
            frames.add_recipient(&encoded.packet);
        }
    }
}

fn ready_to_write(
    entity: Entity,
    conn: &mut ServerSideConnection,
    mut commands: Commands<'_, '_>,
    telemetry: &mut BridgeTelemetry,
    wakes: &mut WriterWakes,
) -> bool {
    if conn.raw.disconnected() {
        conn.raw
            .append(&ClientboundDisconnect {
                reason: Text::from("Connection lost"),
            })
            .ok();
        conn.raw.send_written();
        warn!(conn = ?entity, "kick: the writer reported the socket dead");
        commands.entity(entity).remove::<ServerSideConnection>();
        telemetry.kick_overflow_total += 1;
        return false;
    }

    let has_room = conn.raw.flush_unsent_deferred(wakes);
    let unsent = conn.raw.unsent_bytes();
    let stalled = !has_room
        && unsent > STALLED_WRITER_BYTES
        && conn.raw.since_handover() > STALLED_WRITER_TIME;
    if stalled || unsent > MAX_UNSENT_BYTES {
        warn!(
            conn = ?entity,
            unsent_bytes = conn.raw.unsent_bytes(),
            "kick: the writer has stalled"
        );
        commands.entity(entity).remove::<ServerSideConnection>();
        telemetry.kick_overflow_total += 1;
        return false;
    }
    true
}

struct LayerOne<'a> {
    guard: &'a mut MoveGuard,
    pings: &'a mut PlayPings,
    now: Duration,
    flush: Flush,
}

fn write_queue(
    entity: Entity,
    queue: &mut OutboundQueue,
    raw: &mut RawConnection,
    telemetry: &mut BridgeTelemetry,
    frames: &mut SharedFrames,
    mut layer_one: Option<LayerOne<'_>>,
) {
    if let Some(LayerOne { pings, now, .. }) = layer_one.as_mut()
        && queue.total_len() > 0
    {
        write_ping(raw, pings.ping(*now));
    }
    for queued in queue.drain() {
        trace!(
            target: "mcrs_minecraft_engine::bridge",
            conn = ?entity,
            kind = ?queued.kind(),
            "dispatch_encode"
        );
        if let Some(LayerOne { guard, pings, .. }) = layer_one.as_mut() {
            if queued.changes_prediction() {
                guard.change(pings.tick());
            } else {
                match &queued {
                    QueuedPacket::Payload(PacketPayload::PlayerPosition(teleport)) => {
                        guard.teleport_sent(teleport.teleport_id.0);
                    }
                    QueuedPacket::Payload(PacketPayload::Respawn(_)) => guard.respawned(),
                    _ => {}
                }
            }
        }
        {
            match queued {
                QueuedPacket::Payload(PacketPayload::OwnEntityState(packet)) => {
                    telemetry.packets.count(PacketKind::Other);
                    append_encoded(entity, raw, packet, telemetry, frames);
                }
                QueuedPacket::Payload(payload) => {
                    if matches!(
                        payload,
                        PacketPayload::Respawn(_)
                            | PacketPayload::PlayerLogin(_)
                            | PacketPayload::Disconnect(_)
                    ) {
                        raw.fence();
                    }
                    telemetry.packets.count(payload.kind());
                    if let Err(error) = write_payload(raw, payload) {
                        warn!(conn = ?entity, "an outbound packet did not encode: {error:#}");
                    } else {
                        telemetry.encode_calls_total =
                            telemetry.encode_calls_total.saturating_add(1);
                    }
                }
                QueuedPacket::Encoded(encoded) => {
                    telemetry.packets.count(encoded.kind);
                    append_encoded(entity, raw, encoded.packet, telemetry, frames);
                }
                QueuedPacket::Records(chunks) => {
                    for records in chunks {
                        telemetry.replication_bytes_total = telemetry
                            .replication_bytes_total
                            .saturating_add(records.len() as u64);
                        let packets = raw.append_deferred(records);
                        telemetry
                            .packets
                            .add(PacketKind::Replication, packets as u64);
                    }
                }
            }
        }
    }
    if let Some(LayerOne {
        guard,
        pings,
        now,
        flush,
    }) = layer_one
        && flush == Flush::EndOfTick
    {
        guard.end_server_tick(now);
        write_ping(raw, pings.end_tick(now));
    }
}

fn write_ping(raw: &mut RawConnection, ping: Option<i32>) {
    if let Some(id) = ping
        && let Err(error) = raw.append(&ClientboundPing { id })
    {
        warn!("a ping did not encode: {error:#}");
    }
}

fn append_encoded(
    entity: Entity,
    raw: &mut RawConnection,
    packet: Bytes,
    telemetry: &mut BridgeTelemetry,
    frames: &mut SharedFrames,
) {
    let bytes = packet.len() as u64;
    let append = match raw.append_shared(packet, frames) {
        Ok(append) => append,
        Err(error) => {
            warn!(conn = ?entity, "a shared packet could not be framed: {error:#}");
            return;
        }
    };
    telemetry.shared_appends_total = telemetry.shared_appends_total.saturating_add(1);
    telemetry.shared_bytes_total = telemetry.shared_bytes_total.saturating_add(bytes);
    match append {
        SharedAppend::Unframed => {}
        SharedAppend::FrameMade => {
            telemetry.shared_frames_total = telemetry.shared_frames_total.saturating_add(1);
            telemetry.framed_appends_total = telemetry.framed_appends_total.saturating_add(1);
        }
        SharedAppend::FrameReused => {
            telemetry.framed_appends_total = telemetry.framed_appends_total.saturating_add(1);
        }
    }
}

fn write_payload<W: WritePacket>(sink: &mut W, data: PacketPayload) -> anyhow::Result<()> {
    match data {
        PacketPayload::LightUpdate(p) => sink.write_packet_fallible(&p),
        PacketPayload::BlockUpdate(p) => sink.write_packet_fallible(&p),
        PacketPayload::SectionBlocksUpdate(p) => sink.write_packet_fallible(&p),
        PacketPayload::BlockEvent(p) => sink.write_packet_fallible(&p),
        PacketPayload::LevelEvent(p) => sink.write_packet_fallible(&p),
        PacketPayload::BlockChangedAck(p) => sink.write_packet_fallible(&p),
        PacketPayload::BlockDestruction(p) => sink.write_packet_fallible(&p),
        PacketPayload::Disconnect(reason) => {
            sink.write_packet_fallible(&ClientboundDisconnect { reason })
        }
        PacketPayload::ChunkUnload(p) => sink.write_packet_fallible(&p),
        PacketPayload::EntityPosSync(p) => sink.write_packet_fallible(&p),
        PacketPayload::GameEvent(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerLookAt(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerAbilities(p) => sink.write_packet_fallible(&p),
        PacketPayload::ChunkLoad { .. }
        | PacketPayload::Commands(_)
        | PacketPayload::Replication(_)
        | PacketPayload::OwnEntityState(_) => {
            anyhow::bail!("a serialized packet reached the encoder")
        }
        PacketPayload::ChunkBatchStart(p) => sink.write_packet_fallible(&p),
        PacketPayload::ChunkBatchFinished(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerLogin(p) => sink.write_packet_fallible(&p),
        PacketPayload::Respawn(p) => sink.write_packet_fallible(&p),
        PacketPayload::OpLevelEntityEvent(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetChunkCacheCenter(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetChunkCacheRadius(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerInfoUpdate { entries } => {
            let wire_entries: Vec<PlayerListEntry<'_>> = entries
                .iter()
                .map(|e| PlayerListEntry {
                    player_uuid: e.player_uuid,
                    username: e.username.as_str(),
                    game_mode: e.game_mode,
                    listed: e.listed,
                    ..Default::default()
                })
                .collect();
            sink.write_packet_fallible(&ClientboundPlayerInfoUpdate {
                actions: PlayerListActions::new()
                    .with_add_player(true)
                    .with_update_game_mode(true)
                    .with_update_listed(true),
                entries: Cow::Borrowed(&wire_entries),
            })
        }
        PacketPayload::TabList(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerPosition(p) => sink.write_packet_fallible(&p),
        PacketPayload::SystemChat(p) => sink.write_packet_fallible(&p),
        PacketPayload::CommandSuggestions(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetTime(p) => sink.write_packet_fallible(&p),
        PacketPayload::TickingState(p) => sink.write_packet_fallible(&p),
        PacketPayload::TickingStep(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetHealth(p) => sink.write_packet_fallible(&p),
        PacketPayload::HurtAnimation(p) => sink.write_packet_fallible(&p),
        PacketPayload::PlayerCombatKill(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetHeldSlot(p) => sink.write_packet_fallible(&p),
        PacketPayload::ContainerSetContent(p) => sink.write_packet_fallible(&p),
        PacketPayload::ContainerSetSlot(p) => sink.write_packet_fallible(&p),
        PacketPayload::SetCursorItem(p) => sink.write_packet_fallible(&p),
        PacketPayload::OpenScreen(p) => sink.write_packet_fallible(&p),
        PacketPayload::ContainerClose(p) => sink.write_packet_fallible(&p),
    }
}

pub fn bridge_inbound_to_channel(
    mut msgs: ResMut<Messages<InboundPlayerPacket>>,
    anchors: Res<SessionAnchors>,
    mut sessions: Query<(
        &SessionPlacement,
        &mut PendingInbound,
        Option<&SessionConnection>,
    )>,
    mut dim_inputs: ResMut<DimInputs>,
    mut commands: Commands,
) {
    for msg in msgs.drain() {
        let Some(anchor) = anchors.get(msg.session) else {
            continue;
        };
        let Ok((placement, mut pending, connection)) = sessions.get_mut(anchor) else {
            continue;
        };
        if let (Some(trigger), Some(connection)) = (msg.trigger, connection) {
            trigger.raise(commands.reborrow(), connection.entity(), msg.data.clone());
        }
        if !route_serverbound(placement, &mut pending, &mut dim_inputs, msg)
            && let Some(connection) = connection
        {
            commands
                .entity(connection.entity())
                .remove::<mcrs_minecraft_network::ServerSideConnection>();
        }
    }
}

fn route_serverbound(
    placement: &SessionPlacement,
    pending: &mut PendingInbound,
    dim_inputs: &mut DimInputs,
    packet: InboundPlayerPacket,
) -> bool {
    let Some(dim) = placement.place().attached() else {
        pending.0.push(packet);
        return true;
    };
    if !pending.0.is_empty() {
        pending.0.push(packet);
        return pending.0.len() <= MAX_HELD_SERVERBOUND;
    }
    if !dim_inputs.contains(dim) {
        return true;
    }
    if let Err(packet) = dim_inputs.try_send_serverbound(dim, packet) {
        pending.0.push(packet);
    }
    true
}

pub fn bridge_player_attach(
    mut attach_msgs: ResMut<Messages<OutboundPlayerAttached>>,
    anchors: Res<SessionAnchors>,
    mut placements: Query<&mut SessionPlacement>,
) {
    for msg in attach_msgs.drain() {
        let Some(anchor) = anchors.get(msg.session) else {
            continue;
        };
        let Ok(mut placement) = placements.get_mut(anchor) else {
            continue;
        };
        if let Place::Joining(dim) = placement.place() {
            placement.set(Place::InDim(dim));
        }
    }
}

pub fn forward_pending_inbound(
    mut sessions: Query<(&SessionPlacement, &mut PendingInbound)>,
    mut dim_inputs: ResMut<DimInputs>,
) {
    for (placement, mut pending) in &mut sessions {
        if pending.0.is_empty() {
            continue;
        }
        let Some(dim) = placement
            .place()
            .attached()
            .filter(|&dim| dim_inputs.contains(dim))
        else {
            continue;
        };
        let mut held = mem::take(&mut pending.0).into_iter();
        while let Some(packet) = held.next() {
            if let Err(packet) = dim_inputs.try_send_serverbound(dim, packet) {
                pending.0.push(packet);
                pending.0.extend(held);
                break;
            }
        }
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only when a client is disconnected or a packet is rejected: the translated disconnect text, the malformed packet cause and the connection calls into the network crate that build the refusal"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(21))]
#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::blocking_in_system,
        reason = "reads the wall clock through the connection disconnect and reject calls; see issue #1180"
    )
)]
pub fn bridge_inbound(
    mut conns: Populated<(
        Entity,
        &mut ServerSideConnection,
        &mut InboundPacketRate,
        Option<&HostAnchorRef>,
        &ConnectionState,
        Option<&mut Probes>,
    )>,
    rate_limit: Option<Res<InboundRateLimit>>,
    mut commands: Commands,
    mut sessions: Query<(&Session, &SessionPlacement, &mut PendingInbound)>,
    mut dim_inputs: ResMut<DimInputs>,
    mut telemetry: ResMut<BridgeTelemetry>,
    mut dispatcher: ResMut<PacketDispatcher>,
    mut reports: Local<Vec<Report>>,
) {
    let rate_limit = rate_limit.as_deref().copied().unwrap_or_default();
    for (entity, mut conn, mut rate, anchor_ref, state, mut probes) in conns.iter_mut() {
        if *state != ConnectionState::Game {
            continue;
        }

        loop {
            match conn.raw.try_recv() {
                Ok(Some(pkt)) => {
                    if !rate.count(pkt.timestamp, rate_limit) {
                        conn.disconnect(ConnectionState::Game, InboundRateLimit::reason())
                            .ok();
                        commands.entity(entity).remove::<ServerSideConnection>();
                        telemetry.kick_flood_total += 1;
                        break;
                    }

                    let trigger =
                        match dispatcher.dispatch(ConnectionState::Game, pkt.id, &pkt.payload) {
                            Ok(trigger) => trigger,
                            Err(malformed) => {
                                conn.reject(ConnectionState::Game, &malformed);
                                commands.entity(entity).remove::<ServerSideConnection>();
                                break;
                            }
                        };
                    let action = check_play(
                        pkt.verdict,
                        probes.as_deref_mut(),
                        pkt.timestamp,
                        &mut reports,
                    );
                    for report in reports.drain(..) {
                        trace!(conn = ?entity, ?report, "a movement check reports");
                    }
                    if action == Action::Drop {
                        continue;
                    }
                    if let Action::Disconnect(refused) = action {
                        match refused.translation_key() {
                            Some(key) => {
                                conn.disconnect(ConnectionState::Game, Text::translate(key, []))
                                    .ok();
                            }
                            None => conn.reject(
                                ConnectionState::Game,
                                &Malformed {
                                    cause: refused.to_string(),
                                    log: None,
                                },
                            ),
                        }
                        commands.entity(entity).remove::<ServerSideConnection>();
                        break;
                    }
                    if let Some(trigger) = trigger {
                        trigger.raise_arrived(
                            commands.reborrow(),
                            entity,
                            pkt.payload.clone(),
                            pkt.timestamp,
                        );
                    }
                    let ends_state = dispatcher.ends_state(ConnectionState::Game, pkt.id);

                    if trigger.is_some()
                        && let Some(&HostAnchorRef(anchor)) = anchor_ref
                        && let Ok((&Session(session), placement, mut pending)) =
                            sessions.get_mut(anchor)
                        && !route_serverbound(
                            placement,
                            &mut pending,
                            &mut dim_inputs,
                            InboundPlayerPacket {
                                session,
                                id: pkt.id,
                                data: pkt.payload,
                                trigger,
                                acknowledged_tick: probes
                                    .as_deref()
                                    .map_or(0, |probes| probes.pings.acknowledged_tick()),
                                arrival: pkt.timestamp,
                            },
                        )
                    {
                        commands.entity(entity).remove::<ServerSideConnection>();
                    }
                    if ends_state {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    warn!(entity = ?entity, "bridge_inbound: connection channel disconnected");
                    commands.entity(entity).remove::<ServerSideConnection>();
                    break;
                }
            }
        }
    }
}

fn check_play(
    verdict: Option<Verdict>,
    probes: Option<&mut Probes>,
    arrival: Instant,
    reports: &mut Vec<Report>,
) -> Action {
    let (checked, probes) = match (verdict, probes) {
        (Some(Verdict::Disconnect(refused)), _) => return Action::Disconnect(refused),
        (Some(Verdict::Pass(checked)), Some(probes)) => (checked, probes),
        _ => return Action::Forward,
    };
    if let Serverbound::Pong(id) = checked.packet
        && probes.pings.answer(id)
    {
        return Action::Drop;
    }
    let now = probes.since_origin(arrival);
    let acknowledged = Acknowledged {
        tick: probes.pings.acknowledged_tick(),
        sent_at: probes.pings.acknowledged_sent_at(),
    };
    probes
        .guard
        .serverbound(&checked, now, acknowledged, reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::entity::Entity;
    use bevy_ecs::message::MessageRegistry;
    use bevy_ecs::system::{IntoSystem, System};
    use bevy_ecs::world::World;

    use crate::session::SessionBundle;

    use bytes::Bytes;
    use mcrs_minecraft_engine_world::session::PlayerSession;

    fn spawn_dim(world: &mut World) -> Entity {
        let dim = world.spawn_empty().id();
        world.resource_mut::<DimInputs>().insert(dim);
        dim
    }

    fn run<M>(world: &mut World, system: impl IntoSystem<(), (), M>) {
        let mut sys = IntoSystem::into_system(system);
        sys.initialize(world);
        let _ = sys.run((), world);
        sys.apply_deferred(world);
    }

    fn world() -> World {
        let mut world = World::new();
        MessageRegistry::register_message::<OutboundPlayerAttached>(&mut world);
        MessageRegistry::register_message::<InboundPlayerPacket>(&mut world);
        world.init_resource::<DimInputs>();
        world.init_resource::<SessionAnchors>();
        world
    }

    fn packet(session: PlayerSession, id: i32) -> InboundPlayerPacket {
        InboundPlayerPacket {
            session,
            id,
            data: Bytes::new(),
            trigger: None,
            acknowledged_tick: 0,
            arrival: Instant::now(),
        }
    }

    fn ids(world: &World, dim: Entity) -> Vec<i32> {
        world
            .resource::<DimInputs>()
            .serverbound(dim)
            .iter()
            .map(|packet| packet.id)
            .collect()
    }

    #[test]
    fn bridge_player_attach_places_the_session_and_sends_held_packets() {
        let mut world = world();
        let dest_dim = spawn_dim(&mut world);
        let host_anchor = world
            .spawn(SessionBundle::placed(
                PlayerSession(3),
                SessionPlacement::new(Place::Joining(dest_dim), 0),
            ))
            .id();
        world
            .get_mut::<PendingInbound>(host_anchor)
            .unwrap()
            .0
            .extend((0..3).map(|seq| packet(PlayerSession(3), seq)));

        world
            .resource_mut::<Messages<OutboundPlayerAttached>>()
            .write(OutboundPlayerAttached {
                session: PlayerSession(3),
            });
        run(&mut world, bridge_player_attach);
        run(&mut world, forward_pending_inbound);

        assert_eq!(
            world.get::<SessionPlacement>(host_anchor).unwrap().place(),
            Place::InDim(dest_dim)
        );
        assert!(
            world
                .get::<PendingInbound>(host_anchor)
                .unwrap()
                .0
                .is_empty()
        );
        assert_eq!(
            ids(&world, dest_dim),
            vec![0, 1, 2],
            "the 3 held packets go to the next tick of the dimension"
        );
    }

    #[test]
    fn a_packet_arriving_behind_held_ones_waits_for_them() {
        let mut world = world();
        let dim = spawn_dim(&mut world);
        let host_anchor = world
            .spawn(SessionBundle::placed(
                PlayerSession(4),
                SessionPlacement::new(Place::InDim(dim), 0),
            ))
            .id();
        world
            .get_mut::<PendingInbound>(host_anchor)
            .unwrap()
            .0
            .push(packet(PlayerSession(4), 0));

        world
            .resource_mut::<Messages<InboundPlayerPacket>>()
            .write(packet(PlayerSession(4), 1));
        run(&mut world, bridge_inbound_to_channel);
        assert!(
            ids(&world, dim).is_empty(),
            "nothing overtakes a held packet"
        );

        run(&mut world, forward_pending_inbound);
        assert_eq!(ids(&world, dim), vec![0, 1]);
    }

    #[test]
    fn bridge_player_attach_idempotent_on_unknown_session() {
        let mut world = world();

        world
            .resource_mut::<Messages<OutboundPlayerAttached>>()
            .write(OutboundPlayerAttached {
                session: PlayerSession(999),
            });

        run(&mut world, bridge_player_attach);
    }
}
