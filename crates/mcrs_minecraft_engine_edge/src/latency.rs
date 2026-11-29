use bevy_ecs::component::Component;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latency(pub i32);

impl Latency {
    #[must_use]
    pub fn sample(self, round_trip_millis: i32) -> Self {
        Self(self.0.saturating_mul(3).saturating_add(round_trip_millis) / 4)
    }
}
