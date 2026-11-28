use crate::command_handoff::CommandHandoff;
use mcrs_minecraft_engine_player::OrderedPlayer;
use mcrs_minecraft_engine_player::PlayerTransfer;
use mcrs_minecraft_engine_shared::{InboundPlayerDespawn, InboundPlayerSpawn};

#[derive(Clone, Debug)]
pub enum ToDim {
    Spawn(InboundPlayerSpawn),
    Despawn(InboundPlayerDespawn),
    Transfer(Box<PlayerTransfer>),
    Order(OrderedPlayer),
    Command(Box<CommandHandoff>),
}
