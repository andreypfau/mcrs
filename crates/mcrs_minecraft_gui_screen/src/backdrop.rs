use bevy_ecs::prelude::*;

#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Backdrop {
    #[default]
    Default,
    Panorama,
    PanoramaOverWorld,
    InGameGradient,
    Gradient {
        top: u32,
        bottom: u32,
    },
    None,
}
