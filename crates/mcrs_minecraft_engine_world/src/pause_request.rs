use bevy_ecs::resource::Resource;

use crate::game_pause::PauseWish;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PauseRule {
    #[default]
    FollowHost,
    Ignore,
}

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseRequest {
    rule: PauseRule,
    host: PauseWish,
}

impl Default for PauseRequest {
    fn default() -> Self {
        Self::new(PauseRule::default())
    }
}

impl PauseRequest {
    #[must_use]
    pub fn new(rule: PauseRule) -> Self {
        Self {
            rule,
            host: PauseWish::Run,
        }
    }

    pub fn set_host(&mut self, host: PauseWish) {
        self.host = host;
    }

    #[must_use]
    pub fn wish(&self) -> PauseWish {
        match self.rule {
            PauseRule::FollowHost => self.host,
            PauseRule::Ignore => PauseWish::Run,
        }
    }
}
