#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct WritePlace(u64);

impl WritePlace {
    pub(crate) const FIRST: Self = Self(0);

    pub(crate) fn following(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}
