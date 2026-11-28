use mcrs_minecraft_command_engine::Worlds;
use mcrs_minecraft_engine_host::edit_server;
use mcrs_minecraft_engine_shared::ServerEdit;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerChange(pub ServerEdit);

pub(crate) fn apply(worlds: &mut Worlds<'_>, ServerChange(edit): ServerChange) {
    edit_server(worlds.world_mut(), edit);
}
