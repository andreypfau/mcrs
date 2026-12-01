use bevy_ecs::message::MessageWriter;
use bevy_ecs::observer::On;
use bevy_ecs::query::With;
use bevy_ecs::system::Query;
use mcrs_minecraft_engine_player::UnloadedClient;
use mcrs_minecraft_network::event::Received;
use mcrs_minecraft_player_holders::HandAction;
use mcrs_minecraft_protocol_game::player::PlayerAction;
use mcrs_minecraft_protocol_game::serverbound::ServerboundPlayerAction;

use crate::InventoryInput;

pub(crate) fn decode_hand_action(
    received: On<Received<ServerboundPlayerAction>>,
    players: Query<(), With<UnloadedClient>>,
    mut inputs: MessageWriter<InventoryInput>,
) {
    let Some(packet) = received.packet() else {
        return;
    };
    if players.contains(received.entity) {
        return;
    }
    let action = match packet.action {
        PlayerAction::DropItem => HandAction::DropOne,
        PlayerAction::DropAllItems => HandAction::DropStack,
        PlayerAction::SwapItemWithOffhand => HandAction::SwapHands,
        _ => return,
    };
    inputs.write(InventoryInput::Hand {
        player: received.entity,
        action,
    });
}
