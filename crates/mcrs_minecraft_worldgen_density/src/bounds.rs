use crate::node::gradient::{GradientParams, Tiling};
use crate::program::{BinaryOp, Node, NodeId, RoundKind, UnaryOp};
use glam::IVec3;
use mcrs_minecraft_noise::interval::Interval;
use mcrs_minecraft_noise::jmath::mul_add;
use mcrs_minecraft_noise::sample_grid::Axis;
use mcrs_minecraft_numeric::max_f32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bounds {
    Declared,
    Cell { min: IVec3, max: IVec3 },
}

pub fn node_bounds(node: &Node, mode: Bounds, at: impl Fn(NodeId) -> Interval) -> Option<Interval> {
    Some(match node {
        Node::Constant(value) if value.is_nan() => Interval::NAI,
        Node::Constant(value) => Interval::exact(*value),

        Node::Affine {
            input,
            scale,
            offset,
        } => affine_bounds(at(*input), *scale, *offset),
        Node::PiecewiseAffine {
            input,
            neg_scale,
            pos_scale,
            offset,
        } => piecewise_affine_bounds(at(*input), *neg_scale, *pos_scale, *offset),
        Node::Unary { op, input } => unary_bounds(*op, at(*input)),
        Node::Clamp { input, min, max } => at(*input).clamped(*min, *max),
        Node::ConstBinary {
            op,
            input,
            value,
            swapped,
        } => const_binary_bounds(*op, at(*input), *value, *swapped),
        Node::IntegerMultipleRound {
            input,
            multiple,
            kind,
        } => round_range(at(*input), Interval::exact(*multiple), *kind),

        Node::Binary { op, a, b } => binary_bounds(*op, at(*a), at(*b)),
        Node::Round {
            value,
            multiple,
            kind,
        } => round_range(at(*value), at(*multiple), *kind),

        Node::Lerp {
            alpha,
            first,
            second,
        } => Interval::lerp(at(*alpha), at(*first), at(*second)),

        Node::Slice { input, .. } => match mode {
            Bounds::Declared => at(*input),
            Bounds::Cell { .. } => return None,
        },

        Node::RangeChoice {
            input,
            min_inclusive,
            max_exclusive,
            when_in,
            when_out,
        } => range_choice_bounds(
            mode,
            at(*input),
            *min_inclusive,
            *max_exclusive,
            at(*when_in),
            at(*when_out),
        ),
        Node::ConstRangeChoice {
            input,
            min_inclusive,
            max_exclusive,
            when_in,
            when_out,
        } => range_choice_bounds(
            mode,
            at(*input),
            *min_inclusive,
            *max_exclusive,
            Interval::exact(*when_in),
            Interval::exact(*when_out),
        ),
        Node::IntervalSelect {
            input,
            thresholds,
            arms,
        } => interval_select_bounds(mode, *input, thresholds, arms, &at),

        Node::Interpolated { input, .. } => match mode {
            Bounds::Declared => at(*input),
            Bounds::Cell { .. } => return None,
        },

        Node::Gradient(g) => match mode {
            Bounds::Declared => Interval::encapsulating(g.from_value, g.to_value),
            Bounds::Cell { min, max } => gradient_over(g, min, max),
        },

        Node::Noise { .. }
        | Node::ShiftB { .. }
        | Node::DistanceToPoint(_)
        | Node::EndOuterIslands(_)
        | Node::OldBlendedNoise(_)
        | Node::ShiftedNoise { .. }
        | Node::Spline { .. }
        | Node::FindTopSurface { .. } => match mode {
            Bounds::Declared => declared_leaf(node, &at)?,
            Bounds::Cell { .. } => return None,
        },
    })
}

fn affine_bounds(input: Interval, scale: f32, offset: f32) -> Interval {
    Interval::encapsulating(
        mul_add(input.min(), scale, offset),
        mul_add(input.max(), scale, offset),
    )
}

fn const_binary_bounds(op: BinaryOp, input: Interval, value: f32, swapped: bool) -> Interval {
    let value = Interval::exact(value);
    let (a, b) = if swapped {
        (value, input)
    } else {
        (input, value)
    };
    binary_bounds(op, a, b)
}

fn piecewise_affine_bounds(
    input: Interval,
    neg_scale: f32,
    pos_scale: f32,
    offset: f32,
) -> Interval {
    let apply = |v: f32| {
        if v < 0.0 {
            mul_add(v, neg_scale, offset)
        } else {
            mul_add(v, pos_scale, offset)
        }
    };
    let hull = Interval::encapsulating(apply(input.min()), apply(input.max()));
    if input.min() < 0.0 && input.max() >= 0.0 {
        hull.union_value(offset)
    } else {
        hull
    }
}

fn interval_select_bounds(
    mode: Bounds,
    input: NodeId,
    thresholds: &[f32],
    arms: &[NodeId],
    at: impl Fn(NodeId) -> Interval,
) -> Interval {
    let reachable = match mode {
        Bounds::Declared => 0..=arms.len() - 1,
        Bounds::Cell { .. } => {
            let input = at(input);
            let position = |bound: f32| {
                thresholds
                    .iter()
                    .position(|&t| bound < t)
                    .unwrap_or(arms.len() - 1)
            };
            position(input.min())..=position(input.max())
        }
    };
    arms.get(reachable)
        .unwrap_or_default()
        .iter()
        .fold(Interval::NAI, |acc, &arm| acc.union(at(arm)))
}

fn declared_leaf(node: &Node, at: impl Fn(NodeId) -> Interval) -> Option<Interval> {
    Some(match node {
        Node::Noise { params } | Node::ShiftedNoise { params, .. } => params.range(),
        Node::ShiftB { params } => params.range() * Interval::exact(4.0),
        Node::DistanceToPoint(_) => Interval::of(0.0, f32::INFINITY),
        Node::EndOuterIslands(_) => crate::node::end_island::range(),
        Node::OldBlendedNoise(params) => params.range(),
        Node::Spline { spline, coords } => {
            let coord_ranges: Vec<Interval> = coords.iter().map(|&id| at(id)).collect();
            spline.range(&coord_ranges)
        }
        Node::FindTopSurface {
            upper_bound,
            lower_bound,
            ..
        } => {
            let lower = *lower_bound as f32;
            Interval::of(lower, max_f32(lower, at(*upper_bound).max()))
        }
        _ => return None,
    })
}

fn gradient_over(g: &GradientParams, min: IVec3, max: IVec3) -> Interval {
    if g.tiling != Tiling::ClampToEdge {
        return Interval::encapsulating(g.from_value, g.to_value);
    }
    let (lo, hi) = match g.axis {
        Axis::X => (min.x, max.x),
        Axis::Y => (min.y, max.y),
        Axis::Z => (min.z, max.z),
    };
    let mut ends = [0.0f32; 2];
    g.eval_coordinates(&mut ends, [lo, hi]);
    Interval::encapsulating(ends[0], ends[1])
}

pub(crate) fn round_range(value: Interval, multiple: Interval, kind: RoundKind) -> Interval {
    (value / multiple).map_monotonic(|v| kind.apply(v)) * multiple
}

fn unary_bounds(op: UnaryOp, input: Interval) -> Interval {
    match op {
        UnaryOp::Abs => input.abs(),
        UnaryOp::Square => input.square(),
        UnaryOp::Log => input.log(),
        UnaryOp::Sign => input.sign(),
        UnaryOp::Reciprocal => input.reciprocal(),
        UnaryOp::Negate => Interval::exact(0.0) - input,
        UnaryOp::Sqrt => input
            .pointwise_max(Interval::exact(0.0))
            .map_monotonic(|v| op.apply(v)),
        UnaryOp::Cube | UnaryOp::Squeeze => input.map_monotonic(|v| op.apply(v)),
    }
}

fn binary_bounds(op: BinaryOp, a: Interval, b: Interval) -> Interval {
    match op {
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a * b,
        BinaryOp::Div => a / b,
        BinaryOp::Min => a.pointwise_min(b),
        BinaryOp::Max => a.pointwise_max(b),
        BinaryOp::Pow => a.pow(b),
    }
}

fn range_choice_bounds(
    mode: Bounds,
    input: Interval,
    min_inclusive: f32,
    max_exclusive: f32,
    when_in: Interval,
    when_out: Interval,
) -> Interval {
    if mode == Bounds::Declared {
        return when_in.union(when_out);
    }
    if input.min() >= min_inclusive && input.max() < max_exclusive {
        when_in
    } else if input.max() < min_inclusive || input.min() >= max_exclusive {
        when_out
    } else {
        when_in.union(when_out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(tiling: Tiling) -> GradientParams {
        GradientParams {
            axis: Axis::Y,
            tiling,
            from: -64.0,
            to: 320.0,
            from_value: -64.0,
            to_value: 320.0,
        }
    }

    fn over(g: &GradientParams, lo: i32, hi: i32) -> Interval {
        gradient_over(g, IVec3::new(0, lo, 0), IVec3::new(3, hi, 3))
    }

    #[test]
    fn a_clamped_gradient_is_bounded_by_the_box_ends() {
        let g = gradient(Tiling::ClampToEdge);
        assert_eq!(over(&g, 8, 15), Interval::of(8.0, 15.0));
        assert_eq!(over(&g, -100, -70), Interval::exact(-64.0));
        assert_eq!(over(&g, 300, 400), Interval::of(300.0, 320.0));
    }

    #[test]
    fn a_repeating_gradient_is_bounded_by_its_two_values() {
        for tiling in [Tiling::Repeat, Tiling::MirroredRepeat] {
            let g = gradient(tiling);
            assert_eq!(over(&g, 8, 15), Interval::of(-64.0, 320.0));
        }
    }
}
