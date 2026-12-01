use crate::compile::RandomId;
use crate::settled_state::SettledState;

#[derive(Clone, Copy)]
pub(crate) struct GradientFill {
    pub(crate) random: RandomId,
    pub(crate) true_at_and_below: i32,
    pub(crate) false_at_and_above: i32,
    pub(crate) whenever: SettledState,
    pub(crate) otherwise: SettledState,
}

#[derive(Clone, Copy)]
pub(crate) enum Fill {
    State(SettledState),
    Gradient(GradientFill),
    Open,
}

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub(crate) lo: i32,
    pub(crate) hi: i32,
    pub(crate) fill: Fill,
}

#[derive(Default)]
pub(crate) struct Residual {
    segments: Vec<Segment>,
}

impl Residual {
    pub(crate) fn clear(&mut self) {
        self.segments.clear();
    }

    pub(crate) fn push(&mut self, segment: Segment) {
        self.segments.push(segment);
    }

    pub(crate) fn seal(&mut self) {
        self.segments
            .sort_unstable_by(|a, b| b.hi.cmp(&a.hi).then(b.lo.cmp(&a.lo)));
        self.segments.dedup_by(|next, kept| {
            let adjacent = next.hi + 1 == kept.lo;
            let same = match (kept.fill, next.fill) {
                (Fill::Open, Fill::Open) => true,
                (Fill::State(a), Fill::State(b)) => a == b,
                _ => false,
            };
            if adjacent && same {
                kept.lo = next.lo;
            }
            adjacent && same
        });
    }

    pub(crate) fn covers(&self, lo: i32, hi: i32) -> bool {
        match (self.segments.first(), self.segments.last()) {
            (Some(first), Some(last)) => last.lo <= lo && hi <= first.hi,
            _ => false,
        }
    }

    pub(crate) fn overlapping(&self, lo: i32, hi: i32) -> impl Iterator<Item = &Segment> {
        let start = self.segments.partition_point(|segment| segment.lo > hi);
        self.segments
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(move |segment| segment.hi >= lo)
    }
}
