use std::path::PathBuf;

use bevy::prelude::*;
use mcrs_minecraft_chat_client::{ChatScreen, History};
use mcrs_minecraft_network::client::{ClientNetworkSystems, ConnectionEnded};

use crate::chat::{
    Chat, ChatMessage, CommandTree, OnlinePlayers, SendChat, clear_session_chat, log_messages,
    request_suggestions, send_chat,
};
use crate::chat_history::{self, CommandHistoryFile};
use crate::chat_packets;
use crate::registries::SessionSet;
use crate::session::session_boundary;

pub struct ClientChatPlugin {
    pub command_history: Option<PathBuf>,
}

impl Plugin for ClientChatPlugin {
    fn build(&self, app: &mut App) {
        let mut chat = Chat::default();
        if let Some(path) = &self.command_history {
            if let Ok(file) = std::fs::read_to_string(path) {
                chat.history = History::from_command_file(&file);
            }
            app.insert_resource(CommandHistoryFile::new(path.clone()));
        }
        app.insert_resource(chat)
            .init_resource::<CommandTree>()
            .init_resource::<OnlinePlayers>()
            .add_message::<ChatMessage>()
            .add_message::<SendChat>()
            .add_message::<ConnectionEnded>()
            .add_systems(
                Update,
                clear_session_chat
                    .in_set(SessionSet::Clear)
                    .run_if(session_boundary),
            )
            .add_systems(
                Update,
                chat_history::finish_history_write.run_if(chat_history::history_writing),
            )
            .add_systems(
                Update,
                (
                    log_messages
                        .before(SessionSet::Clear)
                        .run_if(on_message::<ChatMessage>),
                    send_chat.run_if(on_message::<SendChat>),
                    request_suggestions.run_if(any_match_filter::<Changed<ChatScreen>>),
                )
                    .after(ClientNetworkSystems::Receive)
                    .before(ClientNetworkSystems::Flush),
            )
            .add_observer(chat_packets::on_commands)
            .add_observer(chat_packets::on_suggestions)
            .add_observer(chat_packets::on_system_chat)
            .add_observer(chat_packets::on_player_chat)
            .add_observer(chat_packets::on_disguised_chat)
            .add_observer(chat_packets::on_action_bar)
            .add_observer(chat_packets::on_custom_completions)
            .add_observer(chat_packets::on_player_info_update)
            .add_observer(chat_packets::on_player_info_remove);
    }
}
