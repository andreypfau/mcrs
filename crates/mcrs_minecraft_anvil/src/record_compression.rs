#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RecordCompression {
    Zlib,
    #[default]
    Lz4,
    Uncompressed,
}

impl RecordCompression {
    #[must_use]
    pub fn id(self) -> u8 {
        match self {
            Self::Zlib => 2,
            Self::Uncompressed => 3,
            Self::Lz4 => 4,
        }
    }
}
