use std::sync::Arc;

use bevy::ecs::message::Message;
use mcrs_voxel::{BlockPos, BlockStateId, ColumnPos, SectionPos};

use crate::column::Column;

#[derive(Message, Clone)]
pub enum ColumnChange {
    Arrived(ColumnPos, Arc<Column>),
    Departed(ColumnPos, Arc<Column>),
    Relit(ColumnPos, Vec<i32>),
    Filled(SectionPos),
    Reblocked(BlockPos, BlockStateId),
    Signed(BlockPos),
}
