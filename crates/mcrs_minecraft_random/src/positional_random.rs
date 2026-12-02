use glam::IVec3;
use rand_xoshiro::rand_core::Rng;

use crate::legacy::LegacyRandom;
use crate::xoroshiro::XoroshiroRandom;
use crate::{RandomSource, block_pos_seed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionalRandom {
    Legacy(u64),
    Xoroshiro { lo: u64, hi: u64 },
}

impl PositionalRandom {
    #[must_use]
    pub fn of(factory: &RandomSource) -> Self {
        match factory.clone() {
            RandomSource::Legacy(mut random) => Self::Legacy(random.next_java_long() as u64),
            RandomSource::Xoroshiro(mut random) => {
                let lo = random.next_u64();
                let hi = random.next_u64();
                Self::Xoroshiro { lo, hi }
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn at(self, pos: IVec3) -> RandomSource {
        let seed = block_pos_seed(pos);
        match self {
            Self::Legacy(base) => RandomSource::Legacy(LegacyRandom::new(base ^ seed)),
            Self::Xoroshiro { lo, hi } => {
                RandomSource::Xoroshiro(XoroshiroRandom::from_u128_seed(lo ^ seed, hi))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Random;

    #[test]
    fn a_position_draws_what_a_fork_of_the_factory_draws() {
        for factory in [
            RandomSource::new(845, false).fork(),
            RandomSource::new(845, true).fork(),
        ] {
            let positional = PositionalRandom::of(&factory);
            for pos in [
                IVec3::new(0, 0, 0),
                IVec3::new(-17, -64, 3_000_000),
                IVec3::new(29_999_999, 319, -29_999_999),
            ] {
                let mut forked = factory.clone().fork_at(pos);
                let mut placed = positional.at(pos);
                for _ in 0..4 {
                    assert_eq!(placed.next_u64(), forked.next_u64(), "{pos}");
                }
            }
        }
    }
}
