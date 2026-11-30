const WORD: usize = u64::BITS as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RowMask([u64; 4]);

impl RowMask {
    pub(crate) const EMPTY: Self = Self([0; 4]);

    pub(crate) const CAPACITY: usize = 4 * WORD;

    pub(crate) fn from_word(word: u64) -> Self {
        Self([word, 0, 0, 0])
    }

    pub(crate) fn with(self, index: usize) -> Self {
        let mut words = self.0;
        if let Some(word) = words.get_mut(index / WORD) {
            *word |= 1 << (index % WORD);
        }
        Self(words)
    }

    pub(crate) fn without(self, index: usize) -> Self {
        let mut words = self.0;
        if let Some(word) = words.get_mut(index / WORD) {
            *word &= !(1 << (index % WORD));
        }
        Self(words)
    }

    pub(crate) fn contains(self, index: usize) -> bool {
        (self.0.get(index / WORD)).is_some_and(|word| word >> (index % WORD) & 1 != 0)
    }

    pub(crate) fn union(self, other: Self) -> Self {
        let mut words = self.0;
        for (word, other) in words.iter_mut().zip(other.0) {
            *word |= other;
        }
        Self(words)
    }

    pub(crate) fn is_empty(self) -> bool {
        self.0 == [0; 4]
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = usize> {
        let mut words = self.0;
        let mut word = 0;
        core::iter::from_fn(move || {
            loop {
                let bits = words.get_mut(word)?;
                if *bits == 0 {
                    word += 1;
                    continue;
                }
                let bit = bits.trailing_zeros();
                *bits &= *bits - 1;
                return usize::try_from(bit).ok().map(|bit| word * WORD + bit);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_rows_up_to_the_capacity_and_ignores_the_rest() {
        let mask = RowMask::EMPTY.with(0).with(130).with(255).with(256);
        assert_eq!(mask.iter().collect::<Vec<_>>(), [0, 130, 255]);
        assert!(mask.contains(130) && !mask.contains(256));
        assert_eq!(mask.without(130).iter().collect::<Vec<_>>(), [0, 255]);
        assert!(RowMask::EMPTY.with(200).without(200).is_empty());
    }
}
