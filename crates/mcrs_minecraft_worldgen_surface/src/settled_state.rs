use mcrs_minecraft_chunk::VoxelId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettledState {
    Block(Option<VoxelId>),
    Bandlands,
    Resume(usize),
    Gradient(usize),
}
