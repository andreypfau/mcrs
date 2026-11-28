use crate::channel_types::ToDim;
use crate::muxer::bridge::OutboundFlush;
use crate::muxer::dim_inputs::DimInputs;
use crate::muxer::dim_outputs;
use crate::muxer::entity_replication;
use crate::muxer::muxer_link::{self, Answers};
use crate::to_muxer::{Destination, RoutedDeparture};
use bevy_ecs::entity::Entity;
use bevy_ecs::world::World;
use mcrs_minecraft_engine_player::abilities;
use mcrs_minecraft_engine_player::enter_level_packets;
use mcrs_minecraft_engine_player::{Departure, PlayerTransfer};
use mcrs_minecraft_engine_player::{KeptPlayerData, respawn_packet};
use mcrs_minecraft_engine_shared::PacketPayload;
use mcrs_minecraft_engine_world::session::{
    Place, PlayerSession, SessionAnchors, SessionPlacement,
};
use mcrs_minecraft_engine_world::tick_pace::TickPace;

fn placed_anchor(host: &World, session: PlayerSession, source: Entity) -> Option<Entity> {
    host.get_resource::<SessionAnchors>()
        .and_then(|anchors| anchors.get(session))
        .filter(|&anchor| {
            host.get::<SessionPlacement>(anchor)
                .is_some_and(|placement| placement.place().dim() == Some(source))
        })
}

pub fn route_departure(host: &mut World, source: Entity, routed: RoutedDeparture) {
    let RoutedDeparture {
        mut departure,
        destination,
    } = routed;
    let anchor = placed_anchor(host, departure.session, source);
    let (Some(anchor), Some(destination)) = (anchor, destination) else {
        tracing::error!(
            to = %departure.to,
            session = ?departure.session,
            "a player did not change dimension and returns where it was"
        );
        send(host, source, PlayerTransfer::Return(departure));
        return;
    };
    let label = destination.label;
    announce(host, anchor, destination, &mut departure);
    send(host, label, PlayerTransfer::Arrive(departure));
}

fn send(host: &mut World, dim: Entity, transfer: PlayerTransfer) {
    let sent = host
        .get_resource_mut::<DimInputs>()
        .is_some_and(|mut inputs| inputs.send_control(dim, ToDim::Transfer(Box::new(transfer))));
    if !sent {
        tracing::error!(?dim, "a dimension that a player changes to takes no input");
    }
}

fn announce(host: &mut World, anchor: Entity, destination: Destination, departure: &mut Departure) {
    entity_replication::leave(host, departure.session);
    muxer_link::flush(host);
    muxer_link::deliver(host, Answers::All);
    if let Err(error) = host.try_run_schedule(OutboundFlush) {
        tracing::warn!("the packets of a player leaving were not flushed: {error}");
    }
    if let Some(mut placement) = host.get_mut::<SessionPlacement>(anchor) {
        placement.set(Place::InDim(destination.label));
    }
    let session = departure.session;
    let pace = host.get_resource::<TickPace>().cloned();
    let carried = &mut departure.carried;
    let teleport_id = carried.send_teleport(departure.arrival.transform);
    dim_outputs::deliver(
        host,
        mcrs_minecraft_engine_shared::to(
            session,
            respawn_packet(
                destination.dimension_type,
                destination.key,
                carried.game_mode(),
                KeptPlayerData::AttributesAndEntityData,
            ),
        ),
    );
    enter_level_packets(
        session,
        carried.op_level(),
        departure.arrival.position_packet(teleport_id),
        abilities(carried.game_mode(), carried.flying()),
        pace.as_ref(),
        |packet| dim_outputs::deliver(host, packet),
    );
    if let Some(look_at) = departure.arrival.look_at.clone() {
        dim_outputs::deliver(
            host,
            mcrs_minecraft_engine_shared::to(session, PacketPayload::PlayerLookAt(look_at)),
        );
    }
}
