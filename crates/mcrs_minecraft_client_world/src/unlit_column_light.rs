#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnlitColumnLight {
    #[default]
    Off,
    Block,
    BlockAndSky,
}
