const FADE_DELAY_MS: u64 = 1000;
const FADE_MS: u64 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TitleScreenState {
    #[default]
    Waiting,
    FadingSince(u64),
    Shown,
}

impl TitleScreenState {
    #[must_use]
    pub(crate) fn at(self, now_ms: u64) -> Self {
        match self {
            Self::Waiting => Self::FadingSince(now_ms),
            Self::FadingSince(start) if now_ms.saturating_sub(start) > FADE_DELAY_MS + FADE_MS => {
                Self::Shown
            }
            Self::FadingSince(_) | Self::Shown => self,
        }
    }

    #[must_use]
    pub(crate) fn alpha(self, now_ms: u64) -> u32 {
        let Self::FadingSince(start) = self else {
            return 255;
        };
        let elapsed = now_ms.saturating_sub(start);
        let shown = elapsed.saturating_sub(FADE_DELAY_MS).min(FADE_MS);
        u32::try_from((shown * 255).div_ceil(FADE_MS)).unwrap_or(255)
    }
}
