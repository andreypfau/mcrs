use bevy_ecs::message::Message;
use mcrs_voxel::ColumnPos;

use crate::taken_ticks::TakenTicks;

#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct ColumnTicksAnswer {
    pub column: ColumnPos,
    pub taken: TakenTicks,
}
