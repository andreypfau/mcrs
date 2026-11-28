#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SwingKind {
    None,
    #[default]
    Whack,
    Stab,
}

impl SwingKind {
    #[doc(hidden)]
    pub const ALL: [Self; 3] = [Self::None, Self::Whack, Self::Stab];

    #[doc(hidden)]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Whack => "whack",
            Self::Stab => "stab",
        }
    }

    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}
