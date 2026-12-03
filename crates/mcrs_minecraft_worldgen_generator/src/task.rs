#[derive(Copy, Clone, Debug)]
pub enum ColumnSource {
    Saved,
    Generated,
}

impl ColumnSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Saved => "save",
            Self::Generated => "worldgen",
        }
    }
}
