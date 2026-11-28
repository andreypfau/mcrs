use mcrs_minecraft_engine_shared::{OutboundPlayerPacket, PacketPayload};
use mcrs_minecraft_engine_world::session::PlayerSession;
use mcrs_minecraft_protocol_game::clientbound::ClientboundSystemChatPacket;
use mcrs_minecraft_text::{RawText, Text};

pub fn system_message(session: PlayerSession, content: &Text) -> Option<OutboundPlayerPacket> {
    let content = RawText::from_text(content).ok()?;
    Some(mcrs_minecraft_engine_shared::to(
        session,
        system_chat(content),
    ))
}

pub fn system_chat(content: RawText<'static>) -> PacketPayload {
    PacketPayload::SystemChat(ClientboundSystemChatPacket {
        content,
        overlay: false,
    })
}
