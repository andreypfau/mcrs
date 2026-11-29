use rustc_data_structures::fx::FxHashMap;
use rustc_data_structures::fx::FxHashSet;
use rustc_hir::def::DefKind;
use rustc_hir::def_id::LocalDefId;
use rustc_middle::ty::TyCtxt;
use rustc_span::Span;

use crate::body_scan::BodyMap;
use crate::collect::key;
use crate::facts::Facts;
use crate::facts::FunctionReach;
use crate::system_rules::Follow;
use crate::system_rules::reach;

pub struct DepReach<'a> {
    functions: FxHashMap<&'a str, &'a FunctionReach>,
}

#[derive(Default)]
pub struct Reached<'a> {
    pub allocs: Vec<&'a str>,
    pub blocking: Option<&'a str>,
}

impl<'a> DepReach<'a> {
    pub fn new(deps: &'a [Facts]) -> DepReach<'a> {
        let functions = deps
            .iter()
            .flat_map(|facts| &facts.reaches)
            .map(|reach| (reach.function.as_str(), reach))
            .collect();
        DepReach { functions }
    }

    fn contains(&self, function: &str) -> bool {
        self.functions.contains_key(function)
    }

    pub fn walk(&self, root: &str) -> Reached<'a> {
        let mut reached = Reached::default();
        let Some((&root, _)) = self.functions.get_key_value(root) else {
            return reached;
        };
        let mut seen = FxHashSet::default();
        let mut stack = vec![root];
        while let Some(function) = stack.pop() {
            if !seen.insert(function) {
                continue;
            }
            let Some(facts) = self.functions.get(function) else {
                continue;
            };
            reached
                .allocs
                .extend(facts.allocs.iter().map(String::as_str));
            reached.blocking = reached
                .blocking
                .or_else(|| facts.blocking.first().map(String::as_str));
            stack.extend(facts.calls.iter().map(String::as_str));
        }
        reached
    }
}

pub fn site_id(tcx: TyCtxt<'_>, span: Span) -> String {
    tcx.sess
        .source_map()
        .span_to_diagnostic_string(span.source_callsite())
}

struct Node {
    allocs: Vec<String>,
    blocking: Vec<String>,
    local_calls: Vec<LocalDefId>,
    foreign_calls: Vec<String>,
}

pub fn export(tcx: TyCtxt<'_>, bodies: &BodyMap, deps: &DepReach<'_>) -> Vec<FunctionReach> {
    let nodes: FxHashMap<LocalDefId, Node> = bodies
        .keys()
        .filter(|owner| matches!(tcx.def_kind(**owner), DefKind::Fn | DefKind::AssocFn))
        .map(|owner| (*owner, node(tcx, bodies, *owner, deps)))
        .collect();
    let mut callers: FxHashMap<LocalDefId, Vec<LocalDefId>> = FxHashMap::default();
    for (owner, node) in &nodes {
        for callee in &node.local_calls {
            callers.entry(*callee).or_default().push(*owner);
        }
    }
    let mut stack: Vec<LocalDefId> = nodes
        .iter()
        .filter(|(_, node)| {
            !node.allocs.is_empty() || !node.blocking.is_empty() || !node.foreign_calls.is_empty()
        })
        .map(|(owner, _)| *owner)
        .collect();
    let mut alive = FxHashSet::default();
    while let Some(owner) = stack.pop() {
        if alive.insert(owner) {
            stack.extend(callers.get(&owner).into_iter().flatten());
        }
    }
    nodes
        .into_iter()
        .filter(|(owner, _)| alive.contains(owner))
        .map(|(owner, node)| {
            let mut calls: Vec<String> = node
                .local_calls
                .iter()
                .filter(|callee| alive.contains(*callee))
                .map(|callee| key(tcx, callee.to_def_id()))
                .chain(node.foreign_calls)
                .collect();
            calls.sort_unstable();
            calls.dedup();
            FunctionReach {
                function: key(tcx, owner.to_def_id()),
                allocs: node.allocs,
                blocking: node.blocking,
                calls,
            }
        })
        .collect()
}

fn node(tcx: TyCtxt<'_>, bodies: &BodyMap, owner: LocalDefId, deps: &DepReach<'_>) -> Node {
    let reached = reach(bodies, owner, Follow::Closures);
    let mut allocs: Vec<String> = reached
        .iter()
        .flat_map(|facts| facts.allocs.iter().map(|span| site_id(tcx, *span)))
        .collect();
    allocs.sort_unstable();
    allocs.dedup();
    let blocking = reached
        .iter()
        .flat_map(|facts| {
            facts
                .blocking
                .iter()
                .map(|(_, callee)| tcx.def_path_str(*callee))
        })
        .collect();
    let local_calls = reached
        .iter()
        .flat_map(|facts| facts.calls.iter().copied())
        .collect();
    let foreign_calls = reached
        .iter()
        .flat_map(|facts| {
            facts
                .foreign_calls
                .iter()
                .map(|(_, callee)| key(tcx, *callee))
        })
        .filter(|callee| deps.contains(callee))
        .collect();
    Node {
        allocs,
        blocking,
        local_calls,
        foreign_calls,
    }
}
