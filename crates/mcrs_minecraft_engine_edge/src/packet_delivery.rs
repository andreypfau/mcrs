use bevy_ecs::message::Messages;
use bevy_ecs::world::World;
use mcrs_minecraft_engine_world::session::{
    PlayerSession, Session, SessionAnchors, SessionPlacement,
};
use mcrs_minecraft_network::{ConnectionState, ServerSideConnection};
use mcrs_minecraft_text::Text;

use crate::session::SessionConnection;
use mcrs_minecraft_engine_shared::{OutboundPlayerPacket, PacketPayload, PacketTarget};

pub fn deliver(world: &mut World, mut packet: OutboundPlayerPacket) {
    Stamp::of(world, &packet.target).apply(&mut packet);
    world
        .resource_mut::<Messages<OutboundPlayerPacket>>()
        .write(packet);
}

pub fn deliver_all(world: &mut World, mut packets: Vec<OutboundPlayerPacket>) {
    if packets.iter().any(closes_connection) {
        let closes;
        (closes, packets) = packets.into_iter().partition(closes_connection);
        for close in closes {
            if let (PacketTarget::SinglePlayer(session), PacketPayload::Disconnect(reason)) =
                (close.target, close.data)
            {
                disconnect(world, session, reason);
            }
        }
    }
    let mut last: Option<SessionStamp> = None;
    for packet in &mut packets {
        let stamp = match (&packet.target, last) {
            (PacketTarget::SinglePlayer(target), Some(last)) if *target == last.target => {
                last.stamp
            }
            (PacketTarget::SinglePlayer(target), _) => {
                let stamp = Stamp::of(world, &packet.target);
                last = Some(SessionStamp {
                    target: *target,
                    stamp,
                });
                stamp
            }
            _ => Stamp::NONE,
        };
        stamp.apply(packet);
    }
    world
        .resource_mut::<Messages<OutboundPlayerPacket>>()
        .write_batch(packets);
}

fn closes_connection(packet: &OutboundPlayerPacket) -> bool {
    matches!(
        (&packet.target, &packet.data),
        (PacketTarget::SinglePlayer(_), PacketPayload::Disconnect(_))
    )
}

fn disconnect(world: &mut World, session: PlayerSession, reason: Text) {
    let Some(connection) = world
        .get_resource::<SessionAnchors>()
        .and_then(|anchors| anchors.get(session))
        .and_then(|anchor| world.get::<SessionConnection>(anchor))
        .map(SessionConnection::entity)
    else {
        return;
    };
    let Some(mut socket) = world.get_mut::<ServerSideConnection>(connection) else {
        return;
    };
    socket.disconnect(ConnectionState::Game, reason).ok();
    world
        .entity_mut(connection)
        .remove::<ServerSideConnection>();
}

#[derive(Clone, Copy, Debug)]
struct Stamp {
    session: PlayerSession,
    epoch: u32,
}

#[derive(Clone, Copy, Debug)]
struct SessionStamp {
    target: PlayerSession,
    stamp: Stamp,
}

impl Stamp {
    const NONE: Self = Self {
        session: PlayerSession(0),
        epoch: 0,
    };

    fn of(world: &World, target: &PacketTarget) -> Self {
        let PacketTarget::SinglePlayer(target) = target else {
            return Self::NONE;
        };
        world
            .get_resource::<SessionAnchors>()
            .and_then(|anchors| anchors.get(*target))
            .and_then(|anchor| world.get_entity(anchor).ok())
            .and_then(|anchor| {
                Some(Self {
                    session: anchor.get::<Session>()?.0,
                    epoch: anchor.get::<SessionPlacement>()?.epoch(),
                })
            })
            .unwrap_or(Self::NONE)
    }

    fn apply(self, packet: &mut OutboundPlayerPacket) {
        packet.session = self.session;
        packet.epoch = self.epoch;
    }
}
