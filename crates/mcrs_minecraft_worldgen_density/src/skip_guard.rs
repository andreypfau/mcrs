use crate::lane_emitter::LaneEmitter;
use crate::program::{BinaryOp, Node, NodeId};
use cranelift_codegen::ir::condcodes::FloatCC;
use cranelift_codegen::ir::{InstBuilder, Value};

#[derive(Clone, Copy)]
pub(crate) enum CheapSide {
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub(crate) enum SkipRule {
    Bound { op: BinaryOp, cheap: CheapSide },
    Lerp,
    Scale,
}

#[derive(Clone, Copy)]
pub(crate) struct SkipGuard {
    pub(crate) cheap: NodeId,
    pub(crate) rule: SkipRule,
    pub(crate) bound: f32,
}

impl LaneEmitter<'_> {
    pub(crate) fn needs_expensive(&mut self, guard: SkipGuard, cheap: Value) -> Option<Value> {
        let SkipRule::Bound { op, cheap: side } = guard.rule else {
            return Some(self.not_zero(cheap));
        };
        let bound = self.splat(guard.bound);
        Some(match (op, side) {
            (BinaryOp::Min, CheapSide::Left) => self.ins().fcmp(FloatCC::GreaterThan, cheap, bound),
            (BinaryOp::Min, CheapSide::Right) => {
                let below = self.less(cheap, bound);
                self.ins().bnot(below)
            }
            (BinaryOp::Max, CheapSide::Left) => self.less(cheap, bound),
            (BinaryOp::Max, CheapSide::Right) => {
                let above = self.ins().fcmp(FloatCC::GreaterThan, cheap, bound);
                self.ins().bnot(above)
            }
            _ => return None,
        })
    }

    pub(crate) fn skipped_value(
        &mut self,
        guard: SkipGuard,
        inputs: &[Value],
        value: Value,
    ) -> Option<Value> {
        let (cheap, fallback) = match (guard.rule, inputs) {
            (
                SkipRule::Bound {
                    cheap: CheapSide::Left,
                    ..
                },
                &[cheap, _],
            ) => (cheap, cheap),
            (
                SkipRule::Bound {
                    cheap: CheapSide::Right,
                    ..
                },
                &[_, cheap],
            ) => (cheap, cheap),
            (SkipRule::Scale, &[cheap, _]) if guard.bound < 0.0 => (cheap, self.ins().fneg(cheap)),
            (SkipRule::Scale, &[cheap, _]) => (cheap, cheap),
            (SkipRule::Lerp, _) => return Some(value),
            _ => return None,
        };
        let needed = self.needs_expensive(guard, cheap)?;
        Some(self.select(needed, value, fallback))
    }

    pub(crate) fn arm_taken(&mut self, choice: &Node, arm: usize, input: Value) -> Option<Value> {
        match choice {
            Node::RangeChoice {
                min_inclusive,
                max_exclusive,
                ..
            } => {
                let low = self.splat(*min_inclusive);
                let high = self.splat(*max_exclusive);
                let above = self.ins().fcmp(FloatCC::GreaterThanOrEqual, input, low);
                let below = self.less(input, high);
                let inside = self.ins().band(above, below);
                Some(if arm == 0 {
                    inside
                } else {
                    self.ins().bnot(inside)
                })
            }
            Node::IntervalSelect { thresholds, .. } => {
                let below = |emitter: &mut Self, index: usize| -> Option<Value> {
                    let threshold = emitter.splat(*thresholds.get(index)?);
                    Some(emitter.less(input, threshold))
                };
                let count = thresholds.len();
                Some(if arm == 0 {
                    below(self, 0)?
                } else if arm == count {
                    let under = below(self, count - 1)?;
                    self.ins().bnot(under)
                } else {
                    let under_previous = below(self, arm - 1)?;
                    let past_previous = self.ins().bnot(under_previous);
                    let under = below(self, arm)?;
                    self.ins().band(past_previous, under)
                })
            }
            _ => None,
        }
    }
}

pub(crate) struct Choice {
    pub(crate) selector: NodeId,
    pub(crate) arms: Vec<NodeId>,
}

pub(crate) fn choice_arms(node: &Node) -> Option<Choice> {
    match node {
        Node::RangeChoice {
            input,
            when_in,
            when_out,
            ..
        } => Some(Choice {
            selector: *input,
            arms: vec![*when_in, *when_out],
        }),
        Node::IntervalSelect {
            input,
            thresholds,
            arms,
        } => {
            let sorted = thresholds
                .windows(2)
                .all(|pair| matches!(pair, [low, high] if low < high));
            (sorted && arms.len() == thresholds.len() + 1).then(|| Choice {
                selector: *input,
                arms: arms.to_vec(),
            })
        }
        _ => None,
    }
}
