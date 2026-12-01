#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
pub struct AttackCounter {
    pub reset_at: u64,
}

impl AttackCounter {
    #[must_use]
    pub fn ticks(self, now: u64) -> u32 {
        u32::try_from(now.saturating_sub(self.reset_at)).unwrap_or(u32::MAX)
    }
}
