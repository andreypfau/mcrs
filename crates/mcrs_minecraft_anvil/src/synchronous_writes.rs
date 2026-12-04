#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SynchronousWrites {
    #[default]
    On,
    Off,
}
