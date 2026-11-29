use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::world::World;
use mcrs_minecraft_engine_world::session::{SessionAnchors, SessionPlacement};

use crate::column_views::DimColumns;
use crate::departure_routing;
use crate::dim_inputs::DimInputs;
use crate::disconnect::Departing;
use crate::muxer_link::{self, Answers};
use crate::packet_delivery;
use mcrs_minecraft_engine_host::ToDim;
use mcrs_minecraft_engine_host::{ClientOutput, DimDelivered};
use mcrs_minecraft_engine_player::OrderedPlayer;
use mcrs_minecraft_engine_shared::OutboundPlayerAttached;

pub fn receive_dim_outputs(world: &mut World) {
    let delivered: Vec<DimDelivered> = world
        .get_resource_mut::<Messages<DimDelivered>>()
        .map(|mut messages| messages.drain().collect())
        .unwrap_or_default();
    let departs = delivered
        .iter()
        .any(|delivered| !delivered.departures.is_empty());
    muxer_link::deliver_answers(
        world,
        if departs {
            Answers::All
        } else {
            Answers::Ready
        },
    );
    let mut orders = Vec::new();
    let mut handoffs = Vec::new();
    for DimDelivered {
        dim,
        client:
            ClientOutput {
                packets,
                released,
                attached,
                tiles,
                orders: ordered,
                handoffs: handed_off,
                views,
                column_versions,
                column_changes,
                positions,
                block_acks,
            },
        departures,
    } in delivered
    {
        muxer_link::receive(
            world,
            dim,
            DimColumns {
                views,
                versions: column_versions,
                changes: column_changes,
                positions,
                acks: block_acks,
            },
        );
        orders.extend(ordered);
        handoffs.extend(handed_off);
        if !packets.is_empty() {
            packet_delivery::deliver_all(world, packets);
        }
        if !released.is_empty() {
            forget_departures(world, |departing| {
                departing.dim == dim && released.contains(&departing.session)
            });
        }
        if !attached.is_empty()
            && let Some(mut messages) = world.get_resource_mut::<Messages<OutboundPlayerAttached>>()
        {
            messages.write_batch(attached);
        }
        muxer_link::publish(world, dim, tiles);
        for departure in departures {
            departure_routing::route_departure(world, dim, departure);
        }
    }
    for order in orders {
        route_order(world, order);
    }
    for handoff in handoffs {
        let to = handoff.to;
        let sent = world
            .get_resource_mut::<DimInputs>()
            .is_some_and(|mut inputs| inputs.send_control(to, ToDim::Command(Box::new(handoff))));
        if !sent {
            tracing::error!(dim = ?to, "a command run goes on in a dimension that takes no input");
        }
    }
    muxer_link::send(world);
    muxer_link::deliver_answers(world, Answers::Ready);
}

fn route_order(world: &mut World, order: OrderedPlayer) {
    let session = order.session;
    let dim = world
        .get_resource::<SessionAnchors>()
        .and_then(|anchors| anchors.get(session))
        .and_then(|anchor| world.get::<SessionPlacement>(anchor))
        .and_then(|placement| placement.place().dim());
    let sent = dim.is_some_and(|dim| {
        world
            .get_resource_mut::<DimInputs>()
            .is_some_and(|mut inputs| inputs.send_control(dim, ToDim::Order(order)))
    });
    if !sent {
        tracing::error!(?session, "an order names a player that no dimension holds");
    }
}

pub fn forget_departures(world: &mut World, matches: impl Fn(&Departing) -> bool) {
    let released: Vec<Entity> = world
        .query::<(Entity, &Departing)>()
        .iter(world)
        .filter(|(_, departing)| matches(departing))
        .map(|(entity, _)| entity)
        .collect();
    for entity in released {
        world.despawn(entity);
    }
}
