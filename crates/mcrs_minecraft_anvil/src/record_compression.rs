#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordCompression {
    Zlib,
}

impl RecordCompression {
    #[must_use]
    pub fn id(self) -> u8 {
        match self {
            Self::Zlib => 2,
        }
    }
}
