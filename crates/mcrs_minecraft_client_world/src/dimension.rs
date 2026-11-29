use crate::extent::Extent;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Dimension {
    pub name: String,
    pub extent: Extent,
    pub sky_light: bool,
}

impl From<Extent> for Dimension {
    fn from(extent: Extent) -> Self {
        Dimension {
            name: String::new(),
            extent,
            sky_light: true,
        }
    }
}
