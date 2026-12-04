#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unforced {
    pub region_file: bool,
    pub external_file: bool,
    pub directory: bool,
}
