use bevy_ecs::resource::Resource;
use mcrs_minecraft_engine_world::voxel_update::CellBlockWrite;
use mcrs_minecraft_simulation::{ChainLedger, Message};

use crate::world_kinds::WorldKinds;

#[derive(Debug, Default)]
pub struct BlockMail {
    pub writes: Vec<CellBlockWrite>,
    pub messages: Vec<Message<WorldKinds>>,
    pub ledgers: Vec<ChainLedger>,
}

impl BlockMail {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.messages.is_empty() && self.ledgers.is_empty()
    }

    pub fn append(&mut self, other: &mut Self) {
        self.writes.append(&mut other.writes);
        self.messages.append(&mut other.messages);
        self.ledgers.append(&mut other.ledgers);
    }
}

#[derive(Resource, Debug, Default)]
pub struct BlockOutbox(pub(crate) BlockMail);

impl BlockOutbox {
    pub fn take_mail(&mut self, into: &mut BlockMail) {
        into.append(&mut self.0);
    }
}
