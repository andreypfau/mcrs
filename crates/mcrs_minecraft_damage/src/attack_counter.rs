const TICKS_PER_SECOND: f64 = 20.0;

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

#[must_use]
pub fn attack_delay(attack_speed: f64) -> f32 {
    (1.0 / attack_speed * TICKS_PER_SECOND) as f32
}
