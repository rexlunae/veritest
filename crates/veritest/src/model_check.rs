//! Deterministic finite-state model checker: BFS exploration with visited-state
//! hashing, bound diagnostics, shortest action-trace reconstruction, and
//! structured witness rendering.

use std::collections::{HashMap, VecDeque};
use std::fmt::Debug;
use std::hash::{BuildHasherDefault, Hash, Hasher};

use crate::rng::{resolve_seed, Rng};
use crate::runner::{install_panic_hook, run_capturing};

/// Default upper bound on unique states explored by `#[model_check]`.
pub const DEFAULT_MAX_STATES: usize = 50_000;
/// Default upper bound on action-trace depth explored by `#[model_check]`.
pub const DEFAULT_MAX_DEPTH: usize = 32;

/// Configuration supplied by the `#[model_check]` macro or direct callers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelCheckConfig {
    pub name: &'static str,
    pub max_states: usize,
    pub max_depth: usize,
    pub seed: u64,
    pub invariant_expr: &'static str,
    pub invariant_file: &'static str,
    pub invariant_line: u32,
    pub invariant_column: u32,
}

impl ModelCheckConfig {
    /// Returns the `file:line:column` source span of the invariant expression.
    pub fn invariant_location(&self) -> String {
        format!(
            "{}:{}:{}",
            self.invariant_file, self.invariant_line, self.invariant_column
        )
    }
}

/// Which exploration budget was exhausted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelLimitKind {
    MaxStates,
    MaxDepth,
}

impl ModelLimitKind {
    /// Returns the attribute argument name for this bound.
    pub fn label(self) -> &'static str {
        match self {
            ModelLimitKind::MaxStates => "max_states",
            ModelLimitKind::MaxDepth => "max_depth",
        }
    }
}

/// Details of a bound exhausted before exploration reached a fixed point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelLimit {
    pub name: &'static str,
    pub seed: u64,
    pub kind: ModelLimitKind,
    pub limit: usize,
    pub states_explored: usize,
}

/// Details of an invariant violation found at a shortest action trace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFailure<S, A> {
    pub name: &'static str,
    pub seed: u64,
    pub states_explored: usize,
    pub trace: Vec<A>,
    pub state: S,
    pub invariant_expr: &'static str,
    pub invariant_location: String,
    pub assertion_message: Option<String>,
}

/// Result of bounded deterministic exploration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelOutcome<S, A> {
    Passed { states_explored: usize },
    Failed(ModelFailure<S, A>),
    Inconclusive(ModelLimit),
}

struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = hash;
    }
}

type DeterministicMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;

fn hash_state<S: Hash>(state: &S) -> u64 {
    let mut hasher = FnvHasher::default();
    state.hash(&mut hasher);
    hasher.finish()
}

struct Node<S, A> {
    state: S,
    parent: Option<usize>,
    action: Option<A>,
    depth: usize,
    hash: u64,
}

fn action_order(seed: u64, state_hash: u64, len: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    if len <= 1 {
        return order;
    }
    let mut rng = Rng::seed_from_u64(seed ^ state_hash.rotate_left(17) ^ 0x9e37_79b9_7f4a_7c15);
    for i in (1..len).rev() {
        let j = rng.below((i + 1) as u64) as usize;
        order.swap(i, j);
    }
    order
}

fn trace_to<S, A: Clone>(nodes: &[Node<S, A>], idx: usize) -> Vec<A> {
    let mut trace = Vec::new();
    let mut current = Some(idx);
    while let Some(i) = current {
        if let Some(action) = &nodes[i].action {
            trace.push(action.clone());
        }
        current = nodes[i].parent;
    }
    trace.reverse();
    trace
}

enum InvariantEval {
    Holds,
    Violated,
    Panicked(String),
}

fn evaluate_invariant<S, Inv>(invariant: &mut Inv, state: &S) -> InvariantEval
where
    Inv: FnMut(&S) -> bool,
{
    let mut holds = false;
    match run_capturing(|| {
        holds = invariant(state);
    }) {
        Ok(()) => {
            if holds {
                InvariantEval::Holds
            } else {
                InvariantEval::Violated
            }
        }
        Err(message) => InvariantEval::Panicked(message),
    }
}

fn failure<S, A>(
    config: &ModelCheckConfig,
    seed: u64,
    states_explored: usize,
    trace: Vec<A>,
    state: S,
    assertion_message: Option<String>,
) -> ModelFailure<S, A> {
    ModelFailure {
        name: config.name,
        seed,
        states_explored,
        trace,
        state,
        invariant_expr: config.invariant_expr,
        invariant_location: config.invariant_location(),
        assertion_message,
    }
}

/// Explores the reachable state space from `init` using deterministic BFS.
///
/// States are deduplicated by hash-backed equality so the first visit is the
/// shortest path from `init`. `step` returns `None` for disabled actions.
/// Exhausting `max_states` or `max_depth` returns `ModelOutcome::Inconclusive`
/// instead of silently reporting success.
pub fn check_model<S, A, I, Acts, Step, Inv>(
    config: ModelCheckConfig,
    init: I,
    actions: Acts,
    mut step: Step,
    mut invariant: Inv,
) -> ModelOutcome<S, A>
where
    S: Clone + Eq + Hash + Debug,
    A: Clone + Debug,
    I: FnOnce() -> S,
    Acts: FnOnce() -> Vec<A>,
    Step: FnMut(&S, &A) -> Option<S>,
    Inv: FnMut(&S) -> bool,
{
    install_panic_hook();
    let seed = resolve_seed(config.seed);
    if config.max_states == 0 {
        return ModelOutcome::Inconclusive(ModelLimit {
            name: config.name,
            seed,
            kind: ModelLimitKind::MaxStates,
            limit: 0,
            states_explored: 0,
        });
    }
    let action_list = actions();
    let initial = init();

    let mut nodes: Vec<Node<S, A>> = Vec::new();
    let mut visited: DeterministicMap<S, usize> = HashMap::default();
    let mut queue: VecDeque<usize> = VecDeque::new();

    let initial_hash = hash_state(&initial);
    nodes.push(Node {
        state: initial.clone(),
        parent: None,
        action: None,
        depth: 0,
        hash: initial_hash,
    });
    visited.insert(initial.clone(), 0);
    queue.push_back(0);

    match evaluate_invariant(&mut invariant, &initial) {
        InvariantEval::Holds => {}
        InvariantEval::Violated => {
            return ModelOutcome::Failed(failure(
                &config,
                seed,
                visited.len(),
                Vec::new(),
                initial,
                None,
            ));
        }
        InvariantEval::Panicked(message) => {
            return ModelOutcome::Failed(failure(
                &config,
                seed,
                visited.len(),
                Vec::new(),
                initial,
                Some(message),
            ));
        }
    }

    let max_states = config.max_states;
    let max_depth = config.max_depth;
    let mut depth_limit_hit = false;

    while let Some(node_idx) = queue.pop_front() {
        let depth = nodes[node_idx].depth;
        let state_hash = nodes[node_idx].hash;
        let state = nodes[node_idx].state.clone();
        let order = action_order(seed, state_hash, action_list.len());

        if depth == max_depth {
            // Check whether any enabled transition would lead to a state
            // outside the depth bound. Transitions back into already-visited
            // states do not truncate exploration.
            for action_idx in order {
                if let Some(successor) = step(&state, &action_list[action_idx]) {
                    if !visited.contains_key(&successor) {
                        depth_limit_hit = true;
                    }
                }
            }
            continue;
        }

        for action_idx in order {
            let action = &action_list[action_idx];
            let Some(next_state) = step(&state, action) else {
                continue;
            };
            if visited.contains_key(&next_state) {
                continue;
            }
            if visited.len() >= max_states {
                return ModelOutcome::Inconclusive(ModelLimit {
                    name: config.name,
                    seed,
                    kind: ModelLimitKind::MaxStates,
                    limit: max_states,
                    states_explored: visited.len(),
                });
            }
            match evaluate_invariant(&mut invariant, &next_state) {
                InvariantEval::Holds => {}
                InvariantEval::Violated => {
                    let mut trace = trace_to(&nodes, node_idx);
                    trace.push(action.clone());
                    return ModelOutcome::Failed(failure(
                        &config,
                        seed,
                        visited.len(),
                        trace,
                        next_state,
                        None,
                    ));
                }
                InvariantEval::Panicked(message) => {
                    let mut trace = trace_to(&nodes, node_idx);
                    trace.push(action.clone());
                    return ModelOutcome::Failed(failure(
                        &config,
                        seed,
                        visited.len(),
                        trace,
                        next_state,
                        Some(message),
                    ));
                }
            }
            let next_idx = nodes.len();
            let next_hash = hash_state(&next_state);
            visited.insert(next_state.clone(), next_idx);
            nodes.push(Node {
                state: next_state,
                parent: Some(node_idx),
                action: Some(action.clone()),
                depth: depth + 1,
                hash: next_hash,
            });
            queue.push_back(next_idx);
        }
    }

    if depth_limit_hit {
        return ModelOutcome::Inconclusive(ModelLimit {
            name: config.name,
            seed,
            kind: ModelLimitKind::MaxDepth,
            limit: max_depth,
            states_explored: visited.len(),
        });
    }

    ModelOutcome::Passed {
        states_explored: visited.len(),
    }
}

/// Formats an invariant-violation witness as the structured diagnostic block.
pub fn render_model_failure<S: Debug, A: Debug>(failure: &ModelFailure<S, A>) -> String {
    let actions: Vec<String> = failure
        .trace
        .iter()
        .map(|action| format!("{action:?}"))
        .collect();
    let trace = format!("[{}]", actions.join(", "));
    let plural = if failure.trace.len() == 1 { "" } else { "s" };
    let mut out = format!(
        "model check `{}` failed\n\
         VERITEST_SEED=0x{:016x}\n\
         states explored: {}\n\
         shortest action trace from init ({} action{}): {}\n\
         invariant expression: `{}`\n\
         invariant source: {}\n\
         violated state: {:?}",
        failure.name,
        failure.seed,
        failure.states_explored,
        failure.trace.len(),
        plural,
        trace,
        failure.invariant_expr,
        failure.invariant_location,
        failure.state
    );
    if let Some(message) = &failure.assertion_message {
        out.push_str(&format!("\nassertion failure: {message}"));
    }
    out
}

/// Formats an exploration-limit diagnostic block.
pub fn render_model_limit(limit: &ModelLimit) -> String {
    format!(
        "model check `{}` inconclusive: {} limit reached\n\
         VERITEST_SEED=0x{:016x}\n\
         states explored: {}\n\
         bound: {} = {}",
        limit.name,
        limit.kind.label(),
        limit.seed,
        limit.states_explored,
        limit.kind.label(),
        limit.limit
    )
}

/// Runs a model check from a `#[model_check]` test, printing the structured
/// witness or inconclusive-limit diagnostic and panicking on non-success.
pub fn run_model_check<S, A, I, Acts, Step, Inv>(
    config: ModelCheckConfig,
    init: I,
    actions: Acts,
    step: Step,
    invariant: Inv,
) where
    S: Clone + Eq + Hash + Debug,
    A: Clone + Debug,
    I: FnOnce() -> S,
    Acts: FnOnce() -> Vec<A>,
    Step: FnMut(&S, &A) -> Option<S>,
    Inv: FnMut(&S) -> bool,
{
    match check_model(config, init, actions, step, invariant) {
        ModelOutcome::Passed { .. } => {}
        ModelOutcome::Failed(failure) => {
            eprintln!("{}", render_model_failure(&failure));
            panic!(
                "model check `{}` failed; reproduce with VERITEST_SEED=0x{:016x}",
                failure.name, failure.seed
            );
        }
        ModelOutcome::Inconclusive(limit) => {
            eprintln!("{}", render_model_limit(&limit));
            panic!(
                "model check `{}` inconclusive: {} limit {} reached; increase the bound for a conclusive result (VERITEST_SEED=0x{:016x})",
                limit.name,
                limit.kind.label(),
                limit.limit,
                limit.seed
            );
        }
    }
}
