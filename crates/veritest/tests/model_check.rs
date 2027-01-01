use std::collections::BTreeSet;

use veritest::{
    check_model, model_check, render_model_failure, render_model_limit, ModelCheckConfig,
    ModelFailure, ModelLimitKind, ModelOutcome,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CounterState {
    value: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CounterAction {
    Inc,
    Reset,
}

// Clean spec: exhaustive macro-expanded test must pass.
#[model_check(max_states = 100, max_depth = 16)]
fn macro_clean_counter_passes() {
    init! { CounterState { value: 0 } }
    actions! { CounterAction::Inc, CounterAction::Reset }
    step! {
        |state: &CounterState, action: &CounterAction| match action {
            CounterAction::Inc if state.value < 3 => {
                Some(CounterState { value: state.value + 1 })
            }
            CounterAction::Reset => Some(CounterState { value: 0 }),
            _ => None,
        }
    }
    invariant! { |state: &CounterState| state.value <= 3 }
}

#[model_check]
fn macro_default_bounds_pass() {
    init! { CounterState { value: 0 } }
    actions! { CounterAction::Inc }
    step! {
        |state: &CounterState, _action: &CounterAction| {
            if state.value < 1 {
                Some(CounterState { value: state.value + 1 })
            } else {
                None
            }
        }
    }
    invariant! { |state: &CounterState| state.value <= 1 }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DepthState {
    steps: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DepthAction {
    Tick,
    Reset,
}

#[model_check(max_states = 1_000, max_depth = 32)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_depth_six_fixture() {
    init! { DepthState { steps: 0 } }
    actions! { DepthAction::Tick, DepthAction::Reset }
    step! {
        |state: &DepthState, action: &DepthAction| match action {
            DepthAction::Tick if state.steps < 6 => {
                Some(DepthState { steps: state.steps + 1 })
            }
            DepthAction::Reset => Some(DepthState { steps: 0 }),
            _ => None,
        }
    }
    invariant! { |state: &DepthState| state.steps < 6 }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct OrderState {
    armed: bool,
    charged: bool,
    exploded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum OrderAction {
    Arm,
    Charge,
    Fire,
}

#[model_check(max_states = 100, max_depth = 16)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_specific_order_fixture() {
    init! {
        OrderState { armed: false, charged: false, exploded: false }
    }
    actions! { OrderAction::Arm, OrderAction::Charge, OrderAction::Fire }
    step! {
        |state: &OrderState, action: &OrderAction| match action {
            OrderAction::Arm if !state.armed => Some(OrderState {
                armed: true,
                charged: state.charged,
                exploded: state.exploded,
            }),
            OrderAction::Charge if state.armed && !state.charged => Some(OrderState {
                armed: state.armed,
                charged: true,
                exploded: state.exploded,
            }),
            OrderAction::Fire if state.charged => Some(OrderState {
                armed: state.armed,
                charged: state.charged,
                exploded: true,
            }),
            _ => None,
        }
    }
    invariant! { |state: &OrderState| !state.exploded }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SpanState {
    value: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SpanAction {
    Inc,
}

// Layout matters: the fixture marker must stay one line above `invariant`.
#[model_check(max_states = 100, max_depth = 16)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_invariant_span_fixture() {
    init! { SpanState { value: 0 } }
    actions! { SpanAction::Inc }
    step! {
        |state: &SpanState, _action: &SpanAction| {
            Some(SpanState { value: state.value + 1 })
        }
    }
    // MODEL_CHECK_INVARIANT_SPAN_MARKER
    invariant! { |state: &SpanState| state.value < 1 }
}

#[model_check(max_states = 100, max_depth = 16)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_invariant_assert_fixture() {
    init! { SpanState { value: 0 } }
    actions! { SpanAction::Inc }
    step! {
        |state: &SpanState, _action: &SpanAction| {
            Some(SpanState { value: state.value + 1 })
        }
    }
    invariant! {
        |state: &SpanState| {
            // MODEL_CHECK_ASSERT_SPAN_MARKER
            assert!(state.value < 1, "value must stay below 1");
            state.value < 1
        }
    }
}

#[model_check(max_states = 3, max_depth = 32)]
#[ignore = "manual limit fixture; run with --ignored --nocapture"]
fn manual_max_states_limit_fixture() {
    init! { DepthState { steps: 0 } }
    actions! { DepthAction::Tick }
    step! {
        |state: &DepthState, _action: &DepthAction| Some(DepthState { steps: state.steps + 1 })
    }
    invariant! { |_state: &DepthState| true }
}

#[model_check(max_states = 1_000, max_depth = 3)]
#[ignore = "manual limit fixture; run with --ignored --nocapture"]
fn manual_max_depth_limit_fixture() {
    init! { DepthState { steps: 0 } }
    actions! { DepthAction::Tick }
    step! {
        |state: &DepthState, _action: &DepthAction| Some(DepthState { steps: state.steps + 1 })
    }
    invariant! { |_state: &DepthState| true }
}

#[model_check(max_states = 100, max_depth = 16)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_seed_override_fixture() {
    init! { DepthState { steps: 0 } }
    actions! { DepthAction::Tick }
    step! {
        |state: &DepthState, _action: &DepthAction| Some(DepthState { steps: state.steps + 1 })
    }
    invariant! { |state: &DepthState| state.steps < 1 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ReplayAction {
    TickA,
    TickB,
}

fn runtime_config(
    name: &'static str,
    max_states: usize,
    max_depth: usize,
    seed: u64,
) -> ModelCheckConfig {
    ModelCheckConfig {
        name,
        max_states,
        max_depth,
        seed,
        invariant_expr: "state < 2",
        invariant_file: "tests/model_check.rs",
        invariant_line: 1,
        invariant_column: 1,
    }
}

fn run_ignored_fixture(name: &str, seed_override: Option<&str>) -> (bool, String) {
    let exe = std::env::current_exe().expect("current test binary");
    let mut command = std::process::Command::new(exe);
    command.args(["--ignored", "--exact", name, "--nocapture"]);
    command.env_remove("VERITEST_SEED");
    if let Some(seed) = seed_override {
        command.env("VERITEST_SEED", seed);
    }
    let output = command.output().expect("run fixture subprocess");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

fn replay_machine(seed: u64) -> ModelFailure<u8, ReplayAction> {
    match check_model(
        runtime_config("replay_machine", 100, 16, seed),
        || 0u8,
        || vec![ReplayAction::TickA, ReplayAction::TickB],
        |state, _action| {
            if *state < 2 {
                Some(*state + 1)
            } else {
                None
            }
        },
        |state| *state < 2,
    ) {
        ModelOutcome::Failed(failure) => failure,
        other => panic!("expected replay failure, got {other:?}"),
    }
}

#[test]
fn shortest_action_trace_is_reconstructed_from_init() {
    let outcome = check_model(
        runtime_config("shortest", 100, 16, 0),
        || 0u8,
        || vec![ReplayAction::TickA, ReplayAction::TickB],
        |state, action| match action {
            ReplayAction::TickA => Some(state.saturating_add(2)),
            ReplayAction::TickB => Some(state.saturating_add(1)),
        },
        |state| *state < 2,
    );
    match outcome {
        ModelOutcome::Failed(failure) => {
            assert_eq!(failure.trace, vec![ReplayAction::TickA]);
            assert_eq!(failure.state, 2);
            let rendered = render_model_failure(&failure);
            assert!(rendered.contains("shortest action trace from init (1 action): [TickA]"));
            assert!(rendered.contains("invariant expression: `state < 2`"));
            assert!(rendered.contains("invariant source: tests/model_check.rs:1:1"));
            assert!(rendered.contains("VERITEST_SEED=0x0000000000000000"));
        }
        other => panic!("expected failure, got {other:?}"),
    }
}

#[test]
fn exact_bounds_pass_conclusively() {
    let outcome = check_model(
        runtime_config("bounded_clean", 4, 3, 0),
        || 0u8,
        || vec![ReplayAction::TickA],
        |state, _action| if *state < 3 { Some(*state + 1) } else { None },
        |state| *state <= 3,
    );
    assert_eq!(outcome, ModelOutcome::Passed { states_explored: 4 });
}

#[test]
fn max_states_exhaustion_is_inconclusive_not_pass() {
    let outcome = check_model(
        runtime_config("state_limit", 5, 100, 0),
        || 0u8,
        || vec![ReplayAction::TickA],
        |state, _action| Some(state.saturating_add(1)),
        |_state| true,
    );
    match outcome {
        ModelOutcome::Inconclusive(limit) => {
            assert_eq!(limit.kind, ModelLimitKind::MaxStates);
            assert_eq!(limit.limit, 5);
            assert_eq!(limit.states_explored, 5);
            let rendered = render_model_limit(&limit);
            assert!(rendered.contains("inconclusive: max_states limit reached"));
            assert!(rendered.contains("bound: max_states = 5"));
        }
        other => panic!("expected inconclusive state limit, got {other:?}"),
    }
}

#[test]
fn invariant_is_not_evaluated_beyond_max_states() {
    let outcome = check_model(
        ModelCheckConfig {
            name: "state_budget_is_authoritative",
            max_states: 1,
            max_depth: 16,
            seed: 0,
            invariant_expr: "state == 0",
            invariant_file: "tests/model_check.rs",
            invariant_line: 1,
            invariant_column: 1,
        },
        || 0u8,
        || vec![ReplayAction::TickA],
        |state, _action| Some(state.saturating_add(1)),
        |state| *state == 0,
    );
    match outcome {
        ModelOutcome::Inconclusive(limit) => {
            assert_eq!(limit.kind, ModelLimitKind::MaxStates);
            assert_eq!(limit.limit, 1);
            assert_eq!(limit.states_explored, 1);
        }
        other => panic!("expected inconclusive state budget, got {other:?}"),
    }
}

#[test]
fn invariant_violation_within_budget_still_fails() {
    let outcome = check_model(
        ModelCheckConfig {
            name: "state_budget_positive_control",
            max_states: 10,
            max_depth: 16,
            seed: 0,
            invariant_expr: "state == 0",
            invariant_file: "tests/model_check.rs",
            invariant_line: 1,
            invariant_column: 1,
        },
        || 0u8,
        || vec![ReplayAction::TickA],
        |state, _action| Some(state.saturating_add(1)),
        |state| *state == 0,
    );
    match outcome {
        ModelOutcome::Failed(failure) => {
            assert_eq!(failure.trace, vec![ReplayAction::TickA]);
            assert_eq!(failure.state, 1);
        }
        other => panic!("expected failure within budget, got {other:?}"),
    }
}

#[test]
fn max_depth_exhaustion_is_inconclusive_not_pass() {
    let outcome = check_model(
        runtime_config("depth_limit", 1_000, 3, 0),
        || 0u8,
        || vec![ReplayAction::TickA],
        |state, _action| Some(state.saturating_add(1)),
        |_state| true,
    );
    match outcome {
        ModelOutcome::Inconclusive(limit) => {
            assert_eq!(limit.kind, ModelLimitKind::MaxDepth);
            assert_eq!(limit.limit, 3);
            assert_eq!(limit.states_explored, 4);
            let rendered = render_model_limit(&limit);
            assert!(rendered.contains("inconclusive: max_depth limit reached"));
            assert!(rendered.contains("bound: max_depth = 3"));
        }
        other => panic!("expected inconclusive depth limit, got {other:?}"),
    }
}

#[test]
fn invariant_panic_is_captured_as_structured_witness() {
    let outcome = check_model(
        ModelCheckConfig {
            name: "panic_invariant",
            max_states: 100,
            max_depth: 16,
            seed: 0,
            invariant_expr: "state.value < 1",
            invariant_file: "tests/model_check.rs",
            invariant_line: 1,
            invariant_column: 1,
        },
        || SpanState { value: 0 },
        || vec![SpanAction::Inc],
        |state, _action| {
            Some(SpanState {
                value: state.value + 1,
            })
        },
        |state| {
            assert!(state.value < 1, "runtime invariant boom");
            state.value < 1
        },
    );
    match outcome {
        ModelOutcome::Failed(failure) => {
            let message = failure
                .assertion_message
                .as_deref()
                .expect("captured assertion message");
            assert!(message.contains("runtime invariant boom"), "{message}");
            let rendered = render_model_failure(&failure);
            assert!(rendered.contains("assertion failure:"));
            assert!(rendered.contains("runtime invariant boom"));
        }
        other => panic!("expected invariant panic witness, got {other:?}"),
    }
}

#[test]
fn replay_twenty_failing_model_seeds_ten_times_identical() {
    let seeds: Vec<u64> = (0..20u64)
        .map(|i| 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(i + 1) ^ 0xA5A5_5A5A_1234_5678)
        .collect();
    assert_eq!(seeds.iter().copied().collect::<BTreeSet<_>>().len(), 20);

    let mut traces = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    for &seed in &seeds {
        let first = replay_machine(seed);
        assert_eq!(first.seed, seed);
        assert_eq!(first.trace.len(), 2);
        let baseline = render_model_failure(&first);
        assert!(baseline.contains(&format!("VERITEST_SEED=0x{:016x}", seed)));
        traces.insert(format!("{:?}", first.trace));

        for _ in 0..10 {
            let replay = replay_machine(seed);
            assert_eq!(baseline, render_model_failure(&replay));
        }

        // Feeding the printed seed back reproduces the same witness.
        let printed_seed_replay = replay_machine(first.seed);
        assert_eq!(baseline, render_model_failure(&printed_seed_replay));
        outputs.insert(baseline);
    }
    assert_eq!(outputs.len(), 20);
    assert!(
        traces.len() >= 2,
        "seed-dependent action ordering should vary the shortest trace"
    );
}

#[test]
fn model_check_macro_finds_bug_reachable_only_at_depth_six() {
    let (success, output) = run_ignored_fixture("manual_depth_six_fixture", None);
    assert!(!success, "depth-six fixture must fail:\n{output}");
    assert!(
        output.contains(
            "shortest action trace from init (6 actions): [Tick, Tick, Tick, Tick, Tick, Tick]"
        ),
        "expected depth-six trace in witness:\n{output}"
    );
    assert!(
        output.contains("violated state: DepthState { steps: 6 }"),
        "expected depth-six state in witness:\n{output}"
    );
    assert!(output.contains("VERITEST_SEED=0x0000000000000000"));
}

#[test]
fn model_check_macro_finds_bug_requiring_specific_action_order() {
    let (success, output) = run_ignored_fixture("manual_specific_order_fixture", None);
    assert!(!success, "action-order fixture must fail:\n{output}");
    assert!(
        output.contains("shortest action trace from init (3 actions): [Arm, Charge, Fire]"),
        "expected specific ordering trace in witness:\n{output}"
    );
    assert!(
        output
            .contains("violated state: OrderState { armed: true, charged: true, exploded: true }"),
        "expected exploded state in witness:\n{output}"
    );
}

#[test]
fn model_check_macro_spans_point_at_invariant_line() {
    let lines: Vec<&str> = include_str!("model_check.rs").lines().collect();
    let marker_idx = lines
        .iter()
        .position(|line| line.contains("MODEL_CHECK_INVARIANT_SPAN_MARKER"))
        .expect("invariant span marker present");
    let invariant_line = marker_idx + 2;
    let attr_idx = lines[..marker_idx]
        .iter()
        .rposition(|line| line.contains("#[model_check"))
        .expect("fixture attribute present");
    let attr_line = attr_idx + 1;

    let (success, output) = run_ignored_fixture("manual_invariant_span_fixture", None);
    assert!(!success, "span fixture must fail:\n{output}");
    assert!(
        output.contains(&format!("tests/model_check.rs:{invariant_line}:")),
        "expected invariant location at line {invariant_line}, got:\n{output}"
    );
    assert!(
        !output.contains(&format!("tests/model_check.rs:{attr_line}:")),
        "failure must not point at attribute line {attr_line}, got:\n{output}"
    );
}

#[test]
fn model_check_invariant_assertion_span_is_preserved() {
    let lines: Vec<&str> = include_str!("model_check.rs").lines().collect();
    let marker_idx = lines
        .iter()
        .position(|line| line.contains("MODEL_CHECK_ASSERT_SPAN_MARKER"))
        .expect("assertion span marker present");
    let assert_line = marker_idx + 2;

    let (success, output) = run_ignored_fixture("manual_invariant_assert_fixture", None);
    assert!(!success, "assertion fixture must fail:\n{output}");
    assert!(
        output.contains(&format!("tests/model_check.rs:{assert_line}:")),
        "expected assertion location at line {assert_line}, got:\n{output}"
    );
    assert!(
        output.contains("value must stay below 1"),
        "expected assertion message in witness:\n{output}"
    );
}

#[test]
fn model_check_max_states_limit_is_explicit_inconclusive() {
    let (success, output) = run_ignored_fixture("manual_max_states_limit_fixture", None);
    assert!(
        !success,
        "max_states limit must not silently pass:\n{output}"
    );
    assert!(
        output.contains("inconclusive: max_states limit reached"),
        "expected max_states inconclusive diagnostic:\n{output}"
    );
    assert!(output.contains("bound: max_states = 3"), "{output}");
}

#[test]
fn model_check_max_depth_limit_is_explicit_inconclusive() {
    let (success, output) = run_ignored_fixture("manual_max_depth_limit_fixture", None);
    assert!(
        !success,
        "max_depth limit must not silently pass:\n{output}"
    );
    assert!(
        output.contains("inconclusive: max_depth limit reached"),
        "expected max_depth inconclusive diagnostic:\n{output}"
    );
    assert!(output.contains("bound: max_depth = 3"), "{output}");
}

#[test]
fn veritest_seed_overrides_model_check_seed() {
    let (base_success, base_output) = run_ignored_fixture("manual_seed_override_fixture", None);
    assert!(!base_success, "seed fixture must fail:\n{base_output}");
    assert!(
        base_output.contains("VERITEST_SEED=0x0000000000000000"),
        "{base_output}"
    );

    let (seed_success, seed_output) =
        run_ignored_fixture("manual_seed_override_fixture", Some("0x1234"));
    assert!(!seed_success, "seed fixture must fail:\n{seed_output}");
    assert!(
        seed_output.contains("VERITEST_SEED=0x0000000000001234"),
        "expected overridden seed in witness:\n{seed_output}"
    );
    assert!(!seed_output.contains("VERITEST_SEED=0x0000000000000000"));
}
