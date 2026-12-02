use crate::node_graph::NodeGraph;
use crate::program::{BinaryOp, Node, NodeId};
use crate::skip_guard::{CheapSide, Choice, SkipGuard, SkipRule, choice_arms};
use mcrs_minecraft_noise::interval::Interval;
use std::collections::{HashMap, HashSet};

const MIN_GUARDED_OCTAVES: usize = 8;
const BLENDED_OCTAVES: usize = 48;

#[derive(Clone, Copy)]
pub(crate) enum Step {
    Node {
        node: NodeId,
        guard: Option<usize>,
    },
    Mask {
        mask: usize,
        choice: NodeId,
        arm: usize,
        guard: Option<usize>,
    },
    Need {
        mask: usize,
        node: NodeId,
        guard: Option<usize>,
    },
}

pub(crate) struct CellPlan {
    pub(crate) steps: Vec<Step>,
    pub(crate) guards: HashMap<NodeId, SkipGuard>,
    pub(crate) masks: usize,
}

#[derive(Clone, Copy)]
struct Edge {
    from: NodeId,
    to: NodeId,
}

struct Planner<'p, 'a> {
    graph: &'p NodeGraph<'a>,
    lowered: &'p HashMap<NodeId, usize>,
    bounds: &'p [Interval],
    emitted: HashSet<NodeId>,
    steps: Vec<Step>,
    guards: HashMap<NodeId, SkipGuard>,
    masks: usize,
}

pub(crate) fn plan_cell(
    graph: &NodeGraph<'_>,
    lowered: &HashMap<NodeId, usize>,
    bounds: &[Interval],
) -> CellPlan {
    let mut planner = Planner {
        graph,
        lowered,
        bounds,
        emitted: HashSet::new(),
        steps: Vec::new(),
        guards: HashMap::new(),
        masks: 0,
    };
    planner.visit(graph.target(), None);
    CellPlan {
        steps: planner.steps,
        guards: planner.guards,
        masks: planner.masks,
    }
}

impl Planner<'_, '_> {
    fn is_lowered(&self, id: NodeId) -> bool {
        self.lowered.contains_key(&self.graph.resolve(id))
    }

    fn lowered_inputs(&self, id: NodeId) -> Vec<NodeId> {
        let mut inputs = Vec::new();
        self.graph.node(id).visit_inputs(&mut |input| {
            let input = self.graph.resolve(input);
            if self.lowered.contains_key(&input) {
                inputs.push(input);
            }
        });
        inputs
    }

    fn reach(&self, from: NodeId, cut: Option<Edge>, out: &mut HashSet<NodeId>) {
        let from = self.graph.resolve(from);
        if !self.is_lowered(from) || !out.insert(from) {
            return;
        }
        let mut inputs = Vec::new();
        self.graph
            .node(from)
            .visit_inputs(&mut |input| inputs.push(self.graph.resolve(input)));
        for input in inputs {
            if cut.is_some_and(|edge| edge.from == from && edge.to == input) {
                continue;
            }
            self.reach(input, cut, out);
        }
    }

    fn exclusive(&self, node: NodeId, arm: NodeId, also_needed: &[NodeId]) -> HashSet<NodeId> {
        let mut kept = HashSet::new();
        let edge = Edge {
            from: node,
            to: arm,
        };
        self.reach(self.graph.target(), Some(edge), &mut kept);
        let mut cone = HashSet::new();
        self.reach(arm, None, &mut cone);
        cone.into_iter()
            .filter(|id| {
                !kept.contains(id) && !self.emitted.contains(id) && !also_needed.contains(id)
            })
            .collect()
    }

    fn octave_cost(&self, ids: &HashSet<NodeId>) -> usize {
        ids.iter()
            .map(|&id| match self.graph.node(id) {
                Node::Noise { params }
                | Node::ShiftedNoise { params, .. }
                | Node::ShiftB { params } => self
                    .graph
                    .program()
                    .sampler(params.sampler())
                    .map_or(0, |noise| noise.layer_count()),
                Node::OldBlendedNoise(_) => BLENDED_OCTAVES,
                _ => 0,
            })
            .sum()
    }

    fn bound_of(&self, id: NodeId) -> Interval {
        self.bounds
            .get(id as usize)
            .copied()
            .unwrap_or(Interval::INFINITE)
    }

    fn next_mask(&mut self) -> usize {
        let mask = self.masks;
        self.masks += 1;
        mask
    }

    fn visit(&mut self, id: NodeId, guard: Option<usize>) {
        let id = self.graph.resolve(id);
        if !self.is_lowered(id) || self.emitted.contains(&id) {
            return;
        }
        if self.guard_bound(id, guard) || self.guard_scale(id, guard) {
            return;
        }
        match choice_arms(self.graph.node(id)) {
            None => {
                for input in self.lowered_inputs(id) {
                    self.visit(input, guard);
                }
            }
            Some(choice) => self.visit_choice(id, &choice, guard),
        }
        self.emitted.insert(id);
        self.steps.push(Step::Node { node: id, guard });
    }

    fn guard_bound(&mut self, id: NodeId, guard: Option<usize>) -> bool {
        let Node::Binary {
            op: op @ (BinaryOp::Min | BinaryOp::Max),
            a,
            b,
        } = self.graph.node(id)
        else {
            return false;
        };
        let (a, b, op) = (self.graph.resolve(*a), self.graph.resolve(*b), *op);
        let (only_a, only_b) = (self.exclusive(id, a, &[]), self.exclusive(id, b, &[]));
        let (cost_a, cost_b) = (self.octave_cost(&only_a), self.octave_cost(&only_b));
        let (cheap, expensive, exclusive, side) = if cost_b >= cost_a {
            (a, b, only_b, CheapSide::Left)
        } else {
            (b, a, only_a, CheapSide::Right)
        };
        let range = self.bound_of(expensive);
        let bound = if op == BinaryOp::Min {
            range.min()
        } else {
            range.max()
        };
        if a == b || cost_a.max(cost_b) < MIN_GUARDED_OCTAVES || !bound.is_finite() {
            return false;
        }
        self.visit(cheap, guard);
        let rule = SkipRule::Bound { op, cheap: side };
        self.guarded(
            id,
            guard,
            SkipGuard { cheap, rule, bound },
            expensive,
            &exclusive,
        );
        true
    }

    fn guard_scale(&mut self, id: NodeId, guard: Option<usize>) -> bool {
        let (cheap, needed, expensive, rule, bound) = match self.graph.node(id) {
            Node::Lerp {
                alpha,
                first,
                second,
            } => {
                let alpha = self.graph.resolve(*alpha);
                let first = self.graph.resolve(*first);
                let second = self.graph.resolve(*second);
                (alpha, vec![alpha, first], second, SkipRule::Lerp, 1.0)
            }
            Node::Binary {
                op: BinaryOp::Mul,
                a,
                b,
            } => {
                let (a, b) = (self.graph.resolve(*a), self.graph.resolve(*b));
                let range = self.bound_of(b);
                let bound = if range.min() > 0.0 && range.max().is_finite() {
                    1.0
                } else if range.max() < 0.0 && range.min().is_finite() {
                    -1.0
                } else {
                    return false;
                };
                (a, vec![a], b, SkipRule::Scale, bound)
            }
            _ => return false,
        };
        let exclusive = self.exclusive(id, expensive, &needed);
        if self.octave_cost(&exclusive) < MIN_GUARDED_OCTAVES || needed.contains(&expensive) {
            return false;
        }
        for &input in &needed {
            self.visit(input, guard);
        }
        self.guarded(
            id,
            guard,
            SkipGuard { cheap, rule, bound },
            expensive,
            &exclusive,
        );
        true
    }

    fn guarded(
        &mut self,
        id: NodeId,
        guard: Option<usize>,
        skip: SkipGuard,
        expensive: NodeId,
        exclusive: &HashSet<NodeId>,
    ) {
        let mask = self.next_mask();
        self.guards.insert(id, skip);
        self.steps.push(Step::Need {
            mask,
            node: id,
            guard,
        });
        self.visit_shared(expensive, guard, exclusive);
        self.visit(expensive, Some(mask));
        self.emitted.insert(id);
        self.steps.push(Step::Node { node: id, guard });
    }

    fn visit_choice(&mut self, id: NodeId, choice: &Choice, guard: Option<usize>) {
        self.visit(choice.selector, guard);
        let resolved: Vec<NodeId> = choice
            .arms
            .iter()
            .map(|&arm| self.graph.resolve(arm))
            .collect();
        let selector = self.graph.resolve(choice.selector);
        for (index, &arm) in resolved.iter().enumerate() {
            let shared = resolved.iter().filter(|&&other| other == arm).count() > 1;
            if arm == selector || shared {
                self.visit(arm, guard);
                continue;
            }
            let exclusive = self.exclusive(id, arm, &[]);
            if self.octave_cost(&exclusive) < MIN_GUARDED_OCTAVES {
                self.visit(arm, guard);
                continue;
            }
            let mask = self.next_mask();
            self.steps.push(Step::Mask {
                mask,
                choice: id,
                arm: index,
                guard,
            });
            self.visit_shared(arm, guard, &exclusive);
            self.visit(arm, Some(mask));
        }
    }

    fn visit_shared(&mut self, id: NodeId, guard: Option<usize>, exclusive: &HashSet<NodeId>) {
        let id = self.graph.resolve(id);
        if !self.is_lowered(id) || self.emitted.contains(&id) {
            return;
        }
        if exclusive.contains(&id) {
            for input in self.lowered_inputs(id) {
                self.visit_shared(input, guard, exclusive);
            }
        } else {
            self.visit(id, guard);
        }
    }
}
