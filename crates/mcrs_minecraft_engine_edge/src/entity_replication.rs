use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::entity::Entity;
use mcrs_engine_link::Link;
use mcrs_engine_muxer::{
    EntityEvent, EntityId, MuxerInput, SubjectEvent, TileDeltas, TileKey, View, ViewerId, WorldId,
};
use mcrs_minecraft_engine_world::session::PlayerSession;
use mcrs_minecraft_entity_key::TILE_WIDTH;
use mcrs_minecraft_replication::{Backlog, EntityCodec, PlayerData, PlayerInput, ReplicationData};

use crate::muxer_stage::{MuxerCall, MuxerStage};
use crate::view_radius::VIEW_RADIUS;

#[derive(Default)]
pub(crate) struct EntityReplication {
    worlds: BTreeSet<WorldId>,
    viewers: BTreeMap<ViewerId, WorldPlayer>,
    players: BTreeMap<WorldPlayer, ViewerId>,
    inputs: Vec<MuxerInput<EntityCodec>>,
    #[cfg(feature = "world-access")]
    pub(crate) published_tiles: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct WorldPlayer {
    world: WorldId,
    subject: EntityId,
}

impl EntityReplication {
    pub(crate) fn publish(
        &mut self,
        link: &mut Link<MuxerStage>,
        label: Entity,
        deltas: TileDeltas<ReplicationData>,
    ) {
        let world = world_of(label);
        if self.worlds.insert(world) {
            link.send(MuxerCall::Entities(MuxerInput::Open {
                world,
                tile_width: TILE_WIDTH,
            }));
        }
        for delta in &deltas.tiles {
            for SubjectEvent { subject, event } in &delta.events {
                self.follow(world, delta.tile, *subject, event);
            }
        }
        #[cfg(feature = "world-access")]
        {
            self.published_tiles = self
                .published_tiles
                .saturating_add(deltas.tiles.len() as u64);
        }
        link.send(MuxerCall::Entities(MuxerInput::Publish { world, deltas }));
        for input in self.inputs.drain(..) {
            link.send(MuxerCall::Entities(input));
        }
    }

    fn follow(
        &mut self,
        world: WorldId,
        tile: TileKey,
        subject: EntityId,
        event: &EntityEvent<ReplicationData>,
    ) {
        let player = WorldPlayer { world, subject };
        match event {
            EntityEvent::Spawn(ReplicationData::Player(PlayerData::Spawn(spawn))) => {
                let viewer = spawn.viewer;
                if let Some(old) = self.viewers.get(&viewer)
                    && old.world != world
                {
                    self.inputs.push(MuxerInput::Unsubscribe {
                        world: old.world,
                        viewer,
                    });
                }
                self.viewers.insert(viewer, player);
                self.players.insert(player, viewer);
                self.inputs.push(subscribe(world, viewer, tile, subject));
            }
            EntityEvent::Enter { .. } => {
                if let Some(&viewer) = self.players.get(&player)
                    && self
                        .viewers
                        .get(&viewer)
                        .is_some_and(|watch| watch.world == world)
                {
                    self.inputs.push(subscribe(world, viewer, tile, subject));
                }
            }
            EntityEvent::Despawn => {
                let Some(viewer) = self.players.remove(&player) else {
                    return;
                };
                if self
                    .viewers
                    .get(&viewer)
                    .is_some_and(|watch| *watch == player)
                {
                    self.viewers.remove(&viewer);
                }
                self.inputs.push(MuxerInput::Unsubscribe { world, viewer });
            }
            _ => {}
        }
    }

    pub(crate) fn leave(&mut self, link: &mut Link<MuxerStage>, session: PlayerSession) {
        let viewer = ViewerId(session.0);
        if let Some(watch) = self.viewers.remove(&viewer) {
            link.send(MuxerCall::Entities(MuxerInput::Unsubscribe {
                world: watch.world,
                viewer,
            }));
        }
    }

    pub(crate) fn send_latency(
        &self,
        link: &mut Link<MuxerStage>,
        session: PlayerSession,
        latency: i32,
    ) {
        let viewer = ViewerId(session.0);
        self.send_input(link, viewer, PlayerInput::Latency { viewer, latency });
    }

    pub(crate) fn send_backlog(
        &self,
        link: &mut Link<MuxerStage>,
        session: PlayerSession,
        backlog: Backlog,
    ) {
        let viewer = ViewerId(session.0);
        self.send_input(link, viewer, PlayerInput::Backlog { viewer, backlog });
    }

    fn send_input(&self, link: &mut Link<MuxerStage>, viewer: ViewerId, input: PlayerInput) {
        if let Some(watch) = self.viewers.get(&viewer) {
            link.send(MuxerCall::Entities(MuxerInput::Codec {
                world: watch.world,
                input,
            }));
        }
    }

    pub(crate) fn close(&mut self, link: &mut Link<MuxerStage>, label: Entity) {
        let world = world_of(label);
        if !self.worlds.remove(&world) {
            return;
        }
        self.viewers.retain(|_, watch| watch.world != world);
        self.players.retain(|player, _| player.world != world);
        link.send(MuxerCall::Entities(MuxerInput::Close { world }));
    }
}

fn world_of(label: Entity) -> WorldId {
    WorldId(label.to_bits())
}

fn subscribe(
    world: WorldId,
    viewer: ViewerId,
    center: TileKey,
    subject: EntityId,
) -> MuxerInput<EntityCodec> {
    MuxerInput::Subscribe {
        world,
        viewer,
        view: View {
            center,
            radius: VIEW_RADIUS,
            subject: Some(subject),
        },
    }
}
