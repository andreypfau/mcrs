use bevy_ecs::message::MessageWriter;
use bevy_ecs::observer::On;
use bevy_ecs::system::Query;
use mcrs_minecraft_damage::Vitals;
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_protocol_game::serverbound::ServerboundSetCarriedItem;

use crate::InventoryInput;

pub(crate) fn set_carried_item(
    received: On<Received<ServerboundSetCarriedItem>>,
    vitals: Query<&Vitals>,
    mut inputs: MessageWriter<InventoryInput>,
) {
    if vitals
        .get(received.entity)
        .is_ok_and(|vitals| !vitals.has_health())
    {
        return;
    }
    let Some(packet) = received.packet() else {
        return;
    };
    inputs.write(InventoryInput::SelectSlot {
        player: received.entity,
        slot: packet.slot,
    });
}
