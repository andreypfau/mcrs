#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RouterKey {
    build: RouterBuild,
    seed: u64,
}

impl RouterKey {
    pub(crate) fn new(build: RouterBuild, seed: u64) -> Self {
        Self { build, seed }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RouterBuild(u64);

impl RouterBuild {
    #[must_use]
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}
