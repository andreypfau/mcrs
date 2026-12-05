use std::future::Future;
use std::iter;
use std::sync::Arc;

use mcrs_engine_link::Step;
use mcrs_engine_link::TaskEnd;
use mcrs_minecraft_worldgen_density::aquifer_cells::AquiferCells;
use mcrs_minecraft_worldgen_density::program::Workspace;
use mcrs_minecraft_worldgen_generator::GenerationScratch;
use mcrs_minecraft_worldgen_generator::cover_fill_group;
use mcrs_minecraft_worldgen_generator::generation_planner::{ColumnPlan, PlanJob};
use mcrs_minecraft_worldgen_generator::modern_carvers::ColumnSpan;
use mcrs_minecraft_worldgen_generator::stages::{
    FillContext, fill_group_climate, fill_pooled, merge_column, run_region,
};
use mcrs_minecraft_worldgen_generator::staging::{Stage, StagingStore};
use mcrs_voxel::ColumnPos;
use tracing::{error, trace};

use crate::generation_stage::{
    GenerationStage, InFlightStage, StageOutput, StageResult, top_of_ladder,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owed {
    Fill,
    Run(usize),
    Merge(usize),
}

impl Owed {
    fn reach(self, rungs: usize) -> i32 {
        let rings = |rungs: usize| i32::try_from(rungs).unwrap_or(i32::MAX).saturating_mul(2);
        let rung_reach = |rung: usize| rings(rungs.saturating_sub(rung.saturating_add(1)));
        match self {
            Owed::Fill => rings(rungs),
            Owed::Run(rung) => rung_reach(rung).saturating_add(1),
            Owed::Merge(rung) => rung_reach(rung),
        }
    }
}

fn owed(store: &StagingStore, v: ColumnPos, rungs: usize) -> Option<Owed> {
    let owed = match store.stage(v) {
        None => return Some(Owed::Fill),
        Some(Stage::Filled) if rungs > 0 => Owed::Run(0),
        Some(Stage::Merged(rung)) if usize::from(rung) + 1 < rungs => {
            Owed::Run(usize::from(rung) + 1)
        }
        Some(Stage::Ran(rung)) => Owed::Merge(usize::from(rung)),
        _ => return None,
    };
    let stage = store.stage(v)?;
    store.neighbourhood_reached(v, stage).then_some(owed)
}

const FILL_GROUP_SHIFT: u32 = 2;

fn fill_group(col: ColumnPos) -> (i32, i32) {
    (col.x >> FILL_GROUP_SHIFT, col.z >> FILL_GROUP_SHIFT)
}

pub(crate) fn fill_group_span(col: ColumnPos) -> ColumnSpan {
    let (x, z) = fill_group(col);
    let side = 1 << FILL_GROUP_SHIFT;
    ColumnSpan {
        min_x: x << FILL_GROUP_SHIFT,
        min_z: z << FILL_GROUP_SHIFT,
        max_x: (x << FILL_GROUP_SHIFT) + side - 1,
        max_z: (z << FILL_GROUP_SHIFT) + side - 1,
    }
}

struct GroupFill {
    col: ColumnPos,
    group: usize,
    plan: ColumnPlan,
    end: TaskEnd<StageOutput>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Going,
    Spent,
}

impl GenerationStage {
    pub(crate) fn dispatch(&mut self, step: &mut Step<'_, Self>) {
        let Some(ctx) = self.ctx.clone() else {
            return;
        };
        let budget = self
            .config
            .max_in_flight
            .saturating_sub(self.occupied())
            .min(self.config.max_dispatch_per_pass);
        let mut remaining = budget;
        let mut dispatcher = Dispatcher {
            ctx: &ctx,
            step,
            fills: Vec::new(),
            jobs: Vec::new(),
        };
        self.prefetch_plans(&ctx, &mut dispatcher.jobs);
        if dispatcher.continue_ladders(self, &mut remaining) == Pass::Going {
            dispatcher.walk_fresh(self, &mut remaining);
        }
        dispatcher.spawn_fills(self);
        for job in std::mem::take(&mut dispatcher.jobs) {
            self.spawn_plan(dispatcher.step, &ctx, job);
        }
        if remaining < budget {
            trace!(
                dispatched = budget - remaining,
                staged = self.store.len(),
                in_flight = self.in_flight.len(),
                "dispatched column stages"
            );
        }
    }

    fn prefetch_plans(&mut self, ctx: &FillContext, jobs: &mut Vec<PlanJob>) {
        let Some(inputs) = ctx.plan_inputs() else {
            return;
        };
        let reach = self.fill_reach();
        self.prefetch.sort_unstable();
        for key in self.prefetch.drain(..) {
            self.planner
                .prefetch(&inputs, ColumnSpan::around(key.col, reach), jobs);
        }
    }

    pub(crate) fn fill_reach(&self) -> i32 {
        Owed::Fill.reach(self.rungs())
    }

    pub(crate) fn feeds_a_wanted_column(&self, col: ColumnPos) -> bool {
        let rungs = self.rungs();
        self.wanted_within(col, Owed::Fill.reach(rungs), top_of_ladder(rungs))
    }

    fn wanted_within(&self, col: ColumnPos, radius: i32, done: Stage) -> bool {
        col.square(radius).any(|u| {
            self.priority_index.contains_key(&u) && self.store.stage(u).is_none_or(|at| at < done)
        })
    }

    fn spawn<F>(&mut self, step: &mut Step<'_, Self>, col: ColumnPos, stage: Stage, work: F)
    where
        F: Future<Output = StageOutput> + Send + 'static,
    {
        let end = step.begin_task();
        let id = end.id();
        let task = self.pool.spawn(async move {
            end.finish(work.await);
        });
        self.store.set_stage(col, stage);
        self.in_flight
            .push(id, InFlightStage::Column(col), Some(task));
    }

    fn spawn_plan(&mut self, step: &mut Step<'_, Self>, ctx: &FillContext, job: PlanJob) {
        let end = step.begin_task();
        let id = end.id();
        let ticket = job.ticket();
        let ctx = ctx.clone();
        let task = self.pool.spawn(async move {
            if let Some(inputs) = ctx.plan_inputs() {
                let planned = job.run(&inputs, &mut Workspace::new());
                end.finish(StageOutput {
                    result: StageResult::Planned(planned),
                    scratch: None,
                });
            }
        });
        self.in_flight
            .push(id, InFlightStage::Plan(ticket), Some(task));
    }

    fn park(&mut self, col: ColumnPos) {
        if !self.parked.contains(&col) {
            self.parked.push(col);
        }
    }

    fn plan_fill(
        &mut self,
        ctx: &FillContext,
        col: ColumnPos,
        jobs: &mut Vec<PlanJob>,
    ) -> Option<ColumnPlan> {
        match ctx.plan_inputs() {
            Some(inputs) => self.planner.fill(&inputs, col, fill_group_span(col), jobs),
            None => Some(ColumnPlan::default()),
        }
    }

    fn spawn_fill_groups(
        &mut self,
        step: &mut Step<'_, Self>,
        ctx: &FillContext,
        groups: Vec<Vec<(ColumnPos, ColumnPlan)>>,
    ) {
        let mut fills = Vec::with_capacity(groups.iter().map(Vec::len).sum());
        let mut stages = Vec::with_capacity(fills.capacity());
        for (at, mut group) in groups.into_iter().enumerate() {
            group.sort_unstable_by_key(|(col, _)| (col.x, col.z));
            for (col, plan) in group {
                let end = step.begin_task();
                stages.push((end.id(), InFlightStage::Column(col)));
                fills.push(GroupFill {
                    col,
                    group: at,
                    plan,
                    end,
                });
            }
        }
        let ctx = ctx.clone();
        let mut scratch = Some(self.warmest_fill_scratch(&fills));
        let mut task = Some(self.pool.spawn(async move {
            let mut climate = None;
            let mut cells = AquiferCells::default();
            let mut current = None;
            let mut fills = fills.into_iter();
            while let Some(fill) = fills.next() {
                let Some(pooled) = scratch.as_mut() else {
                    break;
                };
                if current != Some(fill.group) {
                    current = Some(fill.group);
                    let group = || {
                        let rest = fills.as_slice().iter();
                        let rest = rest.take_while(|next| next.group == fill.group);
                        iter::once(fill.col).chain(rest.map(|next| next.col))
                    };
                    climate = fill_group_climate(&ctx, group());
                    cells = AquiferCells::default();
                    if let Some(router) = ctx.router.as_deref() {
                        cover_fill_group(router, group(), &mut cells);
                    }
                }
                if let Some(snapshot) = fill_pooled(
                    &ctx,
                    fill.col,
                    fill.plan,
                    climate.as_ref(),
                    &mut cells,
                    pooled,
                ) {
                    let last = fills.len() == 0;
                    fill.end.finish(StageOutput {
                        result: StageResult::Filled(Box::new(snapshot)),
                        scratch: if last { scratch.take() } else { None },
                    });
                }
            }
        }));
        let last = stages.len().saturating_sub(1);
        for (at, (id, stage)) in stages.into_iter().enumerate() {
            let handle = if at == last { task.take() } else { None };
            self.in_flight.push(id, stage, handle);
        }
    }

    fn warmest_fill_scratch(&mut self, fills: &[GroupFill]) -> GenerationScratch {
        let columns = || fills.iter().map(|fill| fill.col);
        let warmest = self
            .fill_scratches
            .iter()
            .map(|scratch| scratch.warm_columns(columns()))
            .enumerate()
            .max_by_key(|&(_, warm)| warm)
            .map(|(at, _)| at);
        warmest
            .map(|at| self.fill_scratches.swap_remove(at))
            .unwrap_or_default()
    }
}

struct Dispatcher<'a, 'step> {
    ctx: &'a FillContext,
    step: &'a mut Step<'step, GenerationStage>,
    fills: Vec<(ColumnPos, ColumnPlan)>,
    jobs: Vec<PlanJob>,
}

impl Dispatcher<'_, '_> {
    fn continue_ladders(
        &mut self,
        generation: &mut GenerationStage,
        remaining: &mut usize,
    ) -> Pass {
        let mut worklist = std::mem::take(&mut generation.forgotten);
        let fills = worklist.len();
        worklist.append(&mut generation.touched);
        let rungs = self.ctx.rungs();
        let done = top_of_ladder(rungs);
        let mut at = 0;
        while let Some(&v) = worklist.get(at) {
            at += 1;
            let owed = owed(&generation.store, v, rungs);
            let owed = match owed {
                Some(Owed::Fill) if at > fills => continue,
                Some(owed) => owed,
                None => continue,
            };
            if !generation.wanted_within(v, owed.reach(rungs), done) {
                continue;
            }
            if *remaining == 0 {
                let rest = at - 1;
                let split = fills.max(rest);
                generation
                    .forgotten
                    .extend_from_slice(worklist.get(rest..split).unwrap_or_default());
                generation
                    .touched
                    .extend_from_slice(worklist.get(split..).unwrap_or_default());
                return Pass::Spent;
            }
            self.dispatch(generation, remaining, v, owed);
            worklist.append(&mut generation.touched);
        }
        Pass::Going
    }

    fn walk_fresh(&mut self, generation: &mut GenerationStage, remaining: &mut usize) {
        while let Some(&key) = generation.fresh.first() {
            if self.walk_shell(generation, remaining, key.col) == Pass::Spent {
                return;
            }
            generation.fresh.remove(&key);
        }
    }

    fn walk_shell(
        &mut self,
        generation: &mut GenerationStage,
        remaining: &mut usize,
        u: ColumnPos,
    ) -> Pass {
        let rungs = self.ctx.rungs();
        if generation
            .store
            .stage(u)
            .is_some_and(|at| at >= top_of_ladder(rungs))
        {
            return Pass::Going;
        }
        for v in u.square(Owed::Fill.reach(rungs)) {
            let Some(owed) = owed(&generation.store, v, rungs) else {
                continue;
            };
            if v.chebyshev_distance(u) > owed.reach(rungs) {
                continue;
            }
            if *remaining == 0 {
                return Pass::Spent;
            }
            self.dispatch(generation, remaining, v, owed);
        }
        Pass::Going
    }

    fn spawn_fills(&mut self, generation: &mut GenerationStage) {
        let rungs = self.ctx.rungs();
        let done = top_of_ladder(rungs);
        let side = 1 << FILL_GROUP_SHIFT;
        let mut fills = std::mem::take(&mut self.fills);
        if generation.in_flight.len() + fills.len() <= generation.config.num_threads {
            for fill in fills {
                generation.spawn_fill_groups(self.step, self.ctx, vec![vec![fill]]);
            }
            return;
        }
        let mut groups = Vec::new();
        while let Some(&(nearest, _)) = fills.first() {
            let (group_x, group_z) = fill_group(nearest);
            let mut group: Vec<(ColumnPos, ColumnPlan)> = fills
                .extract_if(.., |(col, _)| fill_group(*col) == (group_x, group_z))
                .collect();
            for x in 0..side {
                for z in 0..side {
                    let col = ColumnPos::new(
                        (group_x << FILL_GROUP_SHIFT) + x,
                        (group_z << FILL_GROUP_SHIFT) + z,
                    );
                    if owed(&generation.store, col, rungs) == Some(Owed::Fill)
                        && generation.wanted_within(col, Owed::Fill.reach(rungs), done)
                        && let Some(plan) = generation.plan_fill(self.ctx, col, &mut self.jobs)
                    {
                        generation.store.set_stage(col, Stage::Filling);
                        group.push((col, plan));
                    }
                }
            }
            groups.push(group);
        }
        let per_task = groups.len().div_ceil(generation.config.num_threads.max(1));
        let mut groups = groups.into_iter();
        while groups.len() > 0 {
            let batch: Vec<Vec<(ColumnPos, ColumnPlan)>> = groups.by_ref().take(per_task).collect();
            generation.spawn_fill_groups(self.step, self.ctx, batch);
        }
    }

    fn dispatch(
        &mut self,
        generation: &mut GenerationStage,
        remaining: &mut usize,
        v: ColumnPos,
        owed: Owed,
    ) {
        let ctx = self.ctx;
        match owed {
            Owed::Fill => match generation.plan_fill(ctx, v, &mut self.jobs) {
                Some(plan) => {
                    generation.store.set_stage(v, Stage::Filling);
                    self.fills.push((v, plan));
                }
                None => {
                    generation.store.set_stage(v, Stage::Planning);
                    generation.park(v);
                }
            },
            Owed::Run(rung) => {
                let Some(region) = generation.store.region(v, rung) else {
                    error!(
                        ?v,
                        "a column cannot build its region from the bases of its neighbours"
                    );
                    generation.fail(v);
                    return;
                };
                let starts = match (ctx.plan_inputs(), ctx.structure_steps(rung)) {
                    (Some(inputs), Some(steps)) => {
                        match generation
                            .planner
                            .starts(&inputs, v, &steps, &mut self.jobs)
                        {
                            Some(starts) => starts,
                            None => {
                                generation.park(v);
                                return;
                            }
                        }
                    }
                    _ => Vec::new(),
                };
                let ctx = ctx.clone();
                let mut scratch = generation.run_scratches.pop().unwrap_or_default();
                generation.spawn(self.step, v, Stage::Running(rung as u8), async move {
                    let deltas = run_region(&ctx, &region, rung, &starts, &mut scratch);
                    StageOutput {
                        result: StageResult::Ran(rung, deltas),
                        scratch: Some(scratch),
                    }
                });
            }
            Owed::Merge(rung) => {
                let Some(base) = generation.store.base(v, rung).cloned() else {
                    return;
                };
                let deltas = generation.store.deltas(v, rung);
                if deltas
                    .iter()
                    .all(|delta| delta.writes.is_empty() && delta.block_entities.is_empty())
                {
                    generation.store.insert_staged(v, rung, base);
                    generation.store.set_stage(v, Stage::Merged(rung as u8));
                    generation.touched.extend(v.square(1));
                    generation.climbed.push(v);
                    return;
                }
                generation.store.release_base(v, rung);
                let predicates = ctx.predicates.clone();
                let program = ctx.program.features.clone();
                generation.spawn(self.step, v, Stage::Merging(rung as u8), async move {
                    let merged = merge_column(
                        Arc::unwrap_or_clone(base),
                        &deltas,
                        &predicates,
                        program
                            .as_deref()
                            .map(|program| &program.world.has_block_entity),
                    );
                    StageOutput {
                        result: StageResult::Merged(rung, Box::new(merged)),
                        scratch: None,
                    }
                });
            }
        }
        *remaining = remaining.saturating_sub(1);
    }
}
