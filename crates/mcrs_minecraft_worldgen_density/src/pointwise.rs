use crate::lane_emitter::LaneEmitter;
use crate::node::spline::{Multipoint, SplineValue};
use crate::program::{BinaryOp, Node, UnaryOp};
use cranelift_codegen::ir::condcodes::FloatCC;
use cranelift_codegen::ir::{InstBuilder, Value};

impl LaneEmitter<'_> {
    pub(crate) fn pointwise(&mut self, node: &Node, inputs: &[Value]) -> Option<Value> {
        match (node, inputs) {
            (Node::Affine { scale, offset, .. }, &[input]) => {
                let scale = self.splat(*scale);
                Some(if is_positive_zero(*offset) {
                    self.mul(input, scale)
                } else {
                    let offset = self.splat(*offset);
                    self.mul_add(input, scale, offset)
                })
            }
            (
                Node::PiecewiseAffine {
                    neg_scale,
                    pos_scale,
                    offset,
                    ..
                },
                &[input],
            ) => {
                let negative_scale = self.splat(*neg_scale);
                let positive_scale = self.splat(*pos_scale);
                let (negative, positive) = if is_positive_zero(*offset) {
                    (
                        self.mul(input, negative_scale),
                        self.mul(input, positive_scale),
                    )
                } else {
                    let offset = self.splat(*offset);
                    (
                        self.mul_add(input, negative_scale, offset),
                        self.mul_add(input, positive_scale, offset),
                    )
                };
                let zero = self.splat(0.0);
                let below = self.less(input, zero);
                Some(self.select(below, negative, positive))
            }
            (Node::Unary { op, .. }, &[input]) => self.unary(*op, input),
            (Node::Binary { op, .. }, &[a, b]) => self.binary(*op, a, b),
            (Node::Clamp { min, max, .. }, &[input]) => Some(self.clamp(input, *min, *max)),
            (Node::Lerp { .. }, &[alpha, first, second]) => {
                Some(self.alpha_lerp(alpha, first, second))
            }
            (
                Node::RangeChoice {
                    min_inclusive,
                    max_exclusive,
                    ..
                },
                &[input, when_in, when_out],
            ) => {
                let low = self.splat(*min_inclusive);
                let high = self.splat(*max_exclusive);
                let above = self.ins().fcmp(FloatCC::GreaterThanOrEqual, input, low);
                let below = self.less(input, high);
                let inside = self.ins().band(above, below);
                Some(self.select(inside, when_in, when_out))
            }
            (Node::IntervalSelect { thresholds, .. }, &[input, ref arms @ ..]) => {
                self.interval_select(thresholds, input, arms)
            }
            (Node::Spline { spline, .. }, coordinates) => self.spline(&spline.root, coordinates),
            _ => None,
        }
    }

    fn unary(&mut self, op: UnaryOp, input: Value) -> Option<Value> {
        Some(match op {
            UnaryOp::Abs => self.ins().fabs(input),
            UnaryOp::Square => self.mul(input, input),
            UnaryOp::Cube => {
                let square = self.mul(input, input);
                self.mul(square, input)
            }
            UnaryOp::Negate => self.ins().fneg(input),
            UnaryOp::Squeeze => {
                let clamped = self.clamp(input, -1.0, 1.0);
                let two = self.splat(2.0);
                let half = self.ins().fdiv(clamped, two);
                let square = self.mul(clamped, clamped);
                let cube = self.mul(square, clamped);
                let twenty_four = self.splat(24.0);
                let cube_part = self.ins().fdiv(cube, twenty_four);
                self.sub(half, cube_part)
            }
            UnaryOp::Sqrt | UnaryOp::Reciprocal | UnaryOp::Log | UnaryOp::Sign => return None,
        })
    }

    fn binary(&mut self, op: BinaryOp, a: Value, b: Value) -> Option<Value> {
        Some(match op {
            BinaryOp::Add => self.add(a, b),
            BinaryOp::Sub => self.sub(a, b),
            BinaryOp::Mul => self.mul(a, b),
            BinaryOp::Div => self.ins().fdiv(a, b),
            BinaryOp::Min => self.min(a, b),
            BinaryOp::Max => self.max(a, b),
            BinaryOp::Pow => return None,
        })
    }

    fn interval_select(
        &mut self,
        thresholds: &[f32],
        input: Value,
        arms: &[Value],
    ) -> Option<Value> {
        let arm = |emitter: &mut Self, index: usize| match arms.get(index) {
            Some(&value) => value,
            None => emitter.splat(0.0),
        };
        let mut result = arm(self, arms.len().checked_sub(1)?);
        for (index, &threshold) in thresholds.iter().enumerate().rev() {
            let threshold = self.splat(threshold);
            let below = self.less(input, threshold);
            let chosen = arm(self, index);
            result = self.select(below, chosen, result);
        }
        Some(result)
    }

    fn spline(&mut self, spline: &SplineValue, coordinates: &[Value]) -> Option<Value> {
        match spline {
            SplineValue::Constant(value) => Some(self.splat(*value)),
            SplineValue::Multipoint(points) => self.multipoint(points, coordinates),
        }
    }

    fn extended(
        &mut self,
        points: &Multipoint,
        input: Value,
        value: Value,
        index: usize,
    ) -> Option<Value> {
        let derivative = *points.derivatives.get(index)?;
        if derivative == 0.0 {
            return Some(value);
        }
        let derivative = self.splat(derivative);
        let location = self.splat(*points.locations.get(index)?);
        let distance = self.sub(input, location);
        Some(self.mul_add(derivative, distance, value))
    }

    fn multipoint(&mut self, points: &Multipoint, coordinates: &[Value]) -> Option<Value> {
        let input = *coordinates.get(points.coord)?;
        let values = points
            .values
            .iter()
            .map(|value| self.spline(value, coordinates))
            .collect::<Option<Vec<Value>>>()?;
        let at_or_above: Vec<Value> = points
            .locations
            .iter()
            .map(|&location| {
                let location = self.splat(location);
                let below = self.less(input, location);
                self.ins().bnot(below)
            })
            .collect();
        let last = points.locations.len().checked_sub(1)?;
        let below = self.extended(points, input, *values.first()?, 0)?;
        let above = self.extended(points, input, *values.get(last)?, last)?;
        let first_reached = *at_or_above.first()?;
        if last == 0 {
            return Some(self.select(first_reached, above, below));
        }
        let segment = |emitter: &mut Self, index: usize| -> Option<[Value; 6]> {
            Some([
                emitter.splat(*points.locations.get(index)?),
                emitter.splat(*points.locations.get(index + 1)?),
                *values.get(index)?,
                *values.get(index + 1)?,
                emitter.splat(*points.derivatives.get(index)?),
                emitter.splat(*points.derivatives.get(index + 1)?),
            ])
        };
        let [mut x1, mut x2, mut y1, mut y2, mut d1, mut d2] = segment(self, 0)?;
        for index in 1..last {
            let reached = *at_or_above.get(index)?;
            let [next_x1, next_x2, next_y1, next_y2, next_d1, next_d2] = segment(self, index)?;
            x1 = self.select(reached, next_x1, x1);
            x2 = self.select(reached, next_x2, x2);
            y1 = self.select(reached, next_y1, y1);
            y2 = self.select(reached, next_y2, y2);
            d1 = self.select(reached, next_d1, d1);
            d2 = self.select(reached, next_d2, d2);
        }
        let width = self.sub(x2, x1);
        let offset = self.sub(input, x1);
        let t = self.ins().fdiv(offset, width);
        let rise = self.sub(y2, y1);
        let falling = self.ins().fneg(rise);
        let start = self.mul_add(d1, width, falling);
        let negative_end = self.ins().fneg(d2);
        let end = self.mul_add(negative_end, width, rise);
        let one = self.splat(1.0);
        let rest = self.sub(one, t);
        let weight = self.mul(t, rest);
        let bend = self.lerp(t, start, end);
        let line = self.lerp(t, y1, y2);
        let inner = self.mul_add(weight, bend, line);
        let last_reached = *at_or_above.get(last)?;
        let result = self.select(last_reached, above, inner);
        Some(self.select(first_reached, result, below))
    }
}

fn is_positive_zero(value: f32) -> bool {
    value == 0.0 && value.is_sign_positive()
}
