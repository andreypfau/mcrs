use bevy_ecs::entity::Entity;
use bevy_ecs::observer::On;
use bevy_ecs::prelude::{Query, ResMut, Resource};
use bevy_ecs::world::{FromWorld, Mut, World};
use bevy_tasks::block_on;
use mcrs_engine_link::{Link, Placement};
use mcrs_engine_muxer::{EntityEvent, TileDeltas, ViewerBytes};
use mcrs_minecraft_engine_world::session::{
    PlayerSession, Session, SessionAnchors, SessionPlacement,
};
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_protocol_game::serverbound::ServerboundChunkBatchReceived;
use mcrs_minecraft_replication::{Backlog, PlayerData, ReplicationData};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::column_views::{DimColumns, DimRequests};
use crate::dim_inputs::DimInputs;
use crate::entity_replication::EntityReplication;
use crate::latency::Latency;
use crate::muxer_placement::MuxerPlacement;
use crate::muxer_stage::{MuxerCall, MuxerOutput, MuxerStage};
use crate::packet_delivery;
use crate::session::{HostAnchorRef, SessionConnection};
use crate::tick_wake::TickWake;
#[cfg(feature = "world-access")]
use crate::tile_delta_log::{LoggedDeltas, TileDeltaLog};
use mcrs_minecraft_engine_shared::{PacketPayload, to};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    Ready,
    All,
}

#[derive(Resource)]
pub struct MuxerLink {
    pub(crate) link: Link<MuxerStage>,
    view_dims: FxHashMap<PlayerSession, Entity>,
    pub(crate) entities: EntityReplication,
}

impl FromWorld for MuxerLink {
    fn from_world(world: &mut World) -> Self {
        let placement = world
            .get_resource::<MuxerPlacement>()
            .map_or(Placement::Inline, |placement| placement.0);
        let wake = world.get_resource_or_init::<TickWake>().waker();
        Self {
            link: Link::new_with_wake(MuxerStage::default(), placement, wake),
            view_dims: FxHashMap::default(),
            entities: EntityReplication::default(),
        }
    }
}

impl MuxerLink {
    #[cfg(feature = "world-access")]
    #[must_use]
    pub fn inline_stage(&self) -> Option<&MuxerStage> {
        self.link.inline_stage()
    }

    #[cfg(feature = "world-access")]
    #[must_use]
    pub fn published_tiles(&self) -> u64 {
        self.entities.published_tiles
    }

    pub fn acknowledge_batch(&mut self, session: PlayerSession, desired_columns_per_tick: f32) {
        self.link.send(MuxerCall::Acknowledge {
            session,
            desired_columns_per_tick,
        });
    }

    pub fn send_latency(&mut self, session: PlayerSession, latency: i32) {
        self.entities.send_latency(&mut self.link, session, latency);
    }

    pub fn send_backlog(&mut self, session: PlayerSession, backlog: Backlog) {
        self.entities.send_backlog(&mut self.link, session, backlog);
    }

    fn take_dim(&mut self, dim: Entity, columns: DimColumns) {
        for view in &columns.views {
            match view.view {
                Some(_) => {
                    self.view_dims.insert(view.session, dim);
                }
                None => {
                    if self.view_dims.get(&view.session) == Some(&dim) {
                        self.view_dims.remove(&view.session);
                    }
                }
            }
        }
        self.link.send(MuxerCall::Dim { dim, columns });
    }

    pub fn close_dim(&mut self, dim: Entity) {
        self.entities.close(&mut self.link, dim);
        self.view_dims.retain(|_, view_dim| *view_dim != dim);
        self.link.send(MuxerCall::CloseDim { dim });
    }
}

pub(crate) fn receive(world: &mut World, dim: Entity, columns: DimColumns) {
    if columns.is_empty() {
        return;
    }
    world
        .get_resource_or_init::<MuxerLink>()
        .take_dim(dim, columns);
}

pub(crate) fn send(world: &mut World) {
    let mut blocked = FxHashSet::default();
    if let Some(link) = world.get_resource::<MuxerLink>()
        && let Some(anchors) = world.get_resource::<SessionAnchors>()
    {
        blocked.extend(
            link.view_dims
                .iter()
                .filter(|(session, dim)| {
                    anchors
                        .get(**session)
                        .and_then(|anchor| world.get::<SessionPlacement>(anchor))
                        .is_some_and(|placement| placement.place().dim() != Some(**dim))
                })
                .map(|(session, _)| *session),
        );
    }
    world
        .get_resource_or_init::<MuxerLink>()
        .link
        .send(MuxerCall::Send { blocked });
}

pub(crate) fn flush(world: &mut World) {
    if let Some(mut link) = world.get_resource_mut::<MuxerLink>() {
        link.link.send(MuxerCall::Flush);
    }
}

pub fn deliver_answers(world: &mut World, answers: Answers) {
    if !world.contains_resource::<MuxerLink>() {
        return;
    }
    world.resource_scope(|world, mut link: Mut<MuxerLink>| {
        if answers == Answers::All {
            block_on(link.link.answered());
        }
        let mut packets = Vec::new();
        for output in link.link.outputs() {
            match output {
                MuxerOutput::Packets(sent) => packets.extend(sent),
                MuxerOutput::Requests(DimRequests { dim, requests }) => {
                    if let Some(mut inputs) = world.get_resource_mut::<DimInputs>() {
                        inputs.send_column_requests(dim, requests);
                    }
                }
                MuxerOutput::Entities(ViewerBytes { viewer, chunks }) => packets.push(to(
                    PlayerSession(viewer.0),
                    PacketPayload::Replication(chunks),
                )),
            }
        }
        if !packets.is_empty() {
            packet_delivery::deliver_all(world, packets);
        }
    });
}

pub fn acknowledge_batch(
    on: On<Received<ServerboundChunkBatchReceived>>,
    connections: Query<&HostAnchorRef>,
    sessions: Query<&Session>,
    link: Option<ResMut<MuxerLink>>,
) {
    let (Some(ack), Some(mut link)) = (on.packet(), link) else {
        return;
    };
    let Ok(&HostAnchorRef(anchor)) = connections.get(on.entity) else {
        return;
    };
    if let Ok(&Session(session)) = sessions.get(anchor) {
        link.acknowledge_batch(session, ack.desired_chunks_per_tick);
    }
}

pub fn publish(world: &mut World, label: Entity, deltas: TileDeltas<ReplicationData>) {
    #[cfg(feature = "world-access")]
    if let Some(mut log) = world.get_resource_mut::<TileDeltaLog>() {
        log.0.push(LoggedDeltas {
            dimension: label,
            deltas: deltas.clone(),
        });
    }
    let latencies: Vec<(PlayerSession, i32)> = deltas
        .tiles
        .iter()
        .flat_map(|delta| &delta.events)
        .filter_map(|event| match &event.event {
            EntityEvent::Spawn(ReplicationData::Player(PlayerData::Spawn(spawn))) => {
                let session = PlayerSession(spawn.viewer.0);
                Some((session, latency_of(world, session)?))
            }
            _ => None,
        })
        .collect();
    let mut muxer = world.get_resource_or_init::<MuxerLink>();
    let MuxerLink { link, entities, .. } = &mut *muxer;
    entities.publish(link, label, deltas);
    for (session, latency) in latencies {
        entities.send_latency(link, session, latency);
    }
}

pub fn leave(world: &mut World, session: PlayerSession) {
    if let Some(mut muxer) = world.get_resource_mut::<MuxerLink>() {
        let MuxerLink { link, entities, .. } = &mut *muxer;
        entities.leave(link, session);
    }
}

fn latency_of(world: &World, session: PlayerSession) -> Option<i32> {
    let anchor = world.get_resource::<SessionAnchors>()?.get(session)?;
    let connection = world.get::<SessionConnection>(anchor)?.entity();
    world.get::<Latency>(connection).map(|latency| latency.0)
}
