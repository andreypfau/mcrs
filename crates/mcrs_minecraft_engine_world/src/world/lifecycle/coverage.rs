use std::hash::Hash;

use rustc_hash::FxHashMap;

#[derive(Debug)]
pub struct Coverage<P> {
    counts: FxHashMap<P, u32>,
}

impl<P> Default for Coverage<P> {
    fn default() -> Self {
        Self {
            counts: FxHashMap::default(),
        }
    }
}

impl<P: Copy + Eq + Hash> Coverage<P> {
    pub fn contains(&self, pos: P) -> bool {
        self.counts.contains_key(&pos)
    }

    pub fn iter(&self) -> impl Iterator<Item = P> + '_ {
        self.counts.keys().copied()
    }

    pub fn raise(&mut self, positions: impl IntoIterator<Item = P>, mut entered: impl FnMut(P)) {
        for pos in positions {
            let count = self.counts.entry(pos).or_insert(0);
            *count = count.saturating_add(1);
            if *count == 1 {
                entered(pos);
            }
        }
    }

    pub fn lower(
        &mut self,
        positions: impl IntoIterator<Item = P>,
        mut left: impl FnMut(P),
        mut unheld: impl FnMut(P),
    ) {
        for pos in positions {
            let Some(count) = self.counts.get_mut(&pos) else {
                unheld(pos);
                continue;
            };
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.counts.remove(&pos);
                left(pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowering_a_position_never_raised_reports_it() {
        let mut coverage = Coverage::<u32>::default();
        coverage.raise([1, 2], |_| {});
        let mut left = Vec::new();
        let mut unheld = Vec::new();
        coverage.lower([2, 3], |pos| left.push(pos), |pos| unheld.push(pos));
        assert_eq!(left, [2]);
        assert_eq!(unheld, [3]);
        assert!(coverage.contains(1));
    }
}
