use crate::advance_digs::{advance_digs, any_digger};
use crate::block_break::{
    BlockActionRequest, BlockBreakSet, break_blocks, handle_player_action, send_acks,
};
use crate::break_session::BreakSession;
use crate::diggers::Diggers;
use crate::use_item_on_request::{UseItemOnRequest, handle_use_item_on};
use bevy_app::{App, FixedPostUpdate, FixedUpdate, Plugin};
use bevy_ecs::schedule::common_conditions::on_message;
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemCondition};
use mcrs_minecraft_engine_player::process_movement;
use mcrs_minecraft_engine_shared::BlockActionAck;
use mcrs_minecraft_engine_world::block_drops::BlockBroken;
use mcrs_minecraft_engine_world::entity::player::Player;
use mcrs_minecraft_engine_world::tick::TickSet;
use mcrs_minecraft_engine_world::voxel_update::VoxelUpdateSet;

pub struct BlockBreakPlugin;

impl Plugin for BlockBreakPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<BlockActionRequest>();
        app.add_message::<UseItemOnRequest>();
        app.add_message::<BlockActionAck>();
        app.add_message::<BlockBroken>();
        app.add_observer(handle_player_action);
        app.add_observer(handle_use_item_on);
        app.init_resource::<Diggers>();
        if let Err(error) = app.try_register_required_components::<Player, BreakSession>() {
            tracing::error!("a player does not require its dig session: {error}");
        }
        app.add_systems(
            FixedUpdate,
            (
                break_blocks
                    .after(process_movement)
                    .run_if(on_message::<BlockActionRequest>),
                advance_digs.run_if(any_digger),
            )
                .chain()
                .in_set(TickSet::ClientInput)
                .in_set(BlockBreakSet),
        );
        app.add_systems(
            FixedPostUpdate,
            send_acks
                .after(VoxelUpdateSet::NetworkSync)
                .run_if(on_message::<BlockActionRequest>.or_eager(on_message::<UseItemOnRequest>)),
        );
    }
}
