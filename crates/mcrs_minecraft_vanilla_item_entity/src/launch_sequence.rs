use bevy_ecs::resource::Resource;

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(crate) struct LaunchSequence(u64);

impl LaunchSequence {
    pub(crate) fn take(&mut self) -> u64 {
        let sequence = self.0;
        self.0 = sequence.wrapping_add(1);
        sequence
    }
}
