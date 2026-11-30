use mcrs_minecraft_chunk::LightStorage;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SectionLight {
    pub(crate) sky: LightStorage,
    pub(crate) block: LightStorage,
}
