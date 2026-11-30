use mcrs_minecraft_chunk::LightStorage;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SectionLightChange<'a> {
    pub(crate) sky: Option<&'a LightStorage>,
    pub(crate) block: Option<&'a LightStorage>,
}
