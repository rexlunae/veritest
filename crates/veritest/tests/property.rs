use std::collections::BTreeSet;

use veritest::{
    check_property, property, render_failure, Arbitrary, Rng, MAX_DEPTH, MAX_STRING_LEN,
    MAX_VEC_LEN,
};

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
enum Shape {
    Empty,
    Point(u8),
    Rect { w: u8, h: u16 },
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Bundle {
    flag: bool,
    count: i16,
    label: String,
    items: Vec<u8>,
    shape: Shape,
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Wrapper(u32, Option<u8>);

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Node(Vec<Node>);

fn node_depth(node: &Node) -> usize {
    1 + node.0.iter().map(node_depth).max().unwrap_or(0)
}

#[property(cases = 128, seed = 0x1111_2222_3333_4444)]
fn integers_are_generated(a: u8, b: u16, c: u32, d: u64, e: u128, f: usize, g: i8, h: i16) {
    let _ = (a, b, c, d, e, f, g, h);
}

#[property(cases = 128, seed = 7)]
fn composites_are_generated(
    opt: Option<u32>,
    res: Result<u8, String>,
    tuple: (bool, i64),
    shape: Shape,
    bundle: Bundle,
    wrapper: Wrapper,
    vec: Vec<u16>,
    text: String,
) {
    assert!(vec.len() <= MAX_VEC_LEN);
    assert!(text.chars().count() <= MAX_STRING_LEN);
    let _ = (opt, res, tuple, shape, bundle, wrapper);
}

#[property(cases = 32, seed = 5)]
fn single_param_with_mut_binding(mut value: i32) {
    value = value.wrapping_add(1);
    let _ = value;
}

#[property(cases = 4, seed = 1)]
fn zero_param_property() {
    assert_eq!(1 + 1, 2);
}

fn generated_sequence(seed: u64) -> Vec<(u8, String, Vec<bool>)> {
    let mut rng = Rng::seed_from_u64(seed);
    (0..32)
        .map(|_| {
            (
                u8::arbitrary(&mut rng),
                String::arbitrary(&mut rng),
                Vec::<bool>::arbitrary(&mut rng),
            )
        })
        .collect()
}

#[test]
fn same_seed_gives_identical_sequence() {
    assert_eq!(generated_sequence(0xAAAA), generated_sequence(0xAAAA));
}

#[test]
fn different_seeds_give_different_sequences() {
    assert_ne!(generated_sequence(0xAAAA), generated_sequence(0xAAAB));
}

#[test]
fn failing_property_reports_seed_and_shrinks_witness() {
    let failure = check_property("shrinks_u8", 32, 0xC0FF_EE00, |value: u8| {
        assert!(value < 100, "value must stay below 100, got {value}");
    })
    .expect("property should fail");
    assert_eq!(failure.minimal, 100);
    let rendered = render_failure(&failure);
    assert!(rendered.contains(&format!("VERITEST_SEED=0x{:016x}", failure.seed)));
    assert!(rendered.contains("original input:"));
    assert!(rendered.contains("shrunk minimal witness: 100"));
    assert!(rendered.contains("value must stay below 100"));
}

#[test]
fn replay_twenty_failing_seeds_ten_times_identical() {
    let seeds: Vec<u64> = (0..20u64)
        .map(|i| 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(i + 1) ^ 0xA5A5_5A5A_1234_5678)
        .collect();
    let distinct: BTreeSet<u64> = seeds.iter().copied().collect();
    assert_eq!(distinct.len(), 20);

    for &seed in &seeds {
        let property = |value: u32| assert!(value < 10, "value must be below 10, got {value}");
        let first = check_property("threshold_u32", 256, seed, property).expect("must fail");
        assert_eq!(first.minimal, 10);
        let baseline = render_failure(&first);

        for _ in 0..10 {
            let replay = check_property("threshold_u32", 256, seed, property).expect("must fail");
            assert_eq!(baseline, render_failure(&replay));
        }

        // Feeding the printed seed back (as VERITEST_SEED would) reproduces
        // the same original input and minimal witness on case 0.
        let replay_from_printed_seed =
            check_property("threshold_u32", 1, first.seed, property).expect("must fail");
        assert_eq!(baseline, render_failure(&replay_from_printed_seed));
    }
}

#[test]
fn char_shrinking_terminates_and_is_stable() {
    // Always-failing property: must terminate and converge to the smallest
    // candidate under codepoint order.
    let failure = check_property("char_fail", 1, 0, |_c: char| panic!("boom"))
        .expect("always-failing char property must fail");
    assert_eq!(failure.minimal, '\0');
    assert!(failure.minimal.shrink_candidates().is_empty());

    let threshold = check_property("char_below_a", 256, 0, |c: char| {
        assert!(c < 'a', "expected char below 'a', got {c:?}");
    })
    .expect("some generated char must be >= 'a'");
    assert_eq!(threshold.minimal, 'a');
    for candidate in threshold.minimal.shrink_candidates() {
        assert!(
            candidate < 'a',
            "candidate {candidate:?} still fails the threshold"
        );
    }
}

#[test]
fn string_shrinking_terminates_and_is_stable() {
    let failure = check_property("string_fail", 1, 0, |_s: String| panic!("boom"))
        .expect("always-failing string property must fail");
    assert_eq!(failure.minimal, "");
    assert!(failure.minimal.shrink_candidates().is_empty());

    let non_empty = check_property("string_non_empty", 64, 0, |s: String| {
        assert!(s.is_empty(), "expected empty string, got {s:?}");
    })
    .expect("some generated string must be non-empty");
    assert_eq!(non_empty.minimal, "\0");
    for candidate in non_empty.minimal.shrink_candidates() {
        assert!(
            candidate.is_empty(),
            "candidate {candidate:?} still fails emptiness"
        );
    }
}

#[test]
fn recursive_type_generates_bounded_deterministic_values() {
    let mut rng = Rng::seed_from_u64(0);
    let first = Node::arbitrary(&mut rng);
    let mut rng = Rng::seed_from_u64(0);
    let second = Node::arbitrary(&mut rng);
    assert_eq!(first, second);
    assert!(node_depth(&first) <= MAX_DEPTH);

    // A full property run over the recursive type terminates.
    assert!(check_property("recursive_node", 32, 0, |_n: Node| {}).is_none());
}

// Fixture used by `property_macro_preserves_assertion_span`. Layout matters:
// attribute line, ignore line, fn line, marker line, assertion line.
#[property(cases = 32, seed = 7)]
#[ignore = "manual failing fixture; run with --ignored --nocapture"]
fn manual_span_fixture(value: u32) {
    // SPAN_FIXTURE_ASSERT_MARKER
    assert!(value < 10, "value must stay below 10, got {value}");
}

#[test]
fn property_macro_preserves_assertion_span() {
    let lines: Vec<&str> = include_str!("property.rs").lines().collect();
    let marker_idx = lines
        .iter()
        .position(|line| line.contains("SPAN_FIXTURE_ASSERT_MARKER"))
        .expect("fixture marker present");
    let assert_line = marker_idx + 2; // 1-based line after the marker
    let attr_line = assert_line - 4;

    let exe = std::env::current_exe().expect("current test binary");
    let output = std::process::Command::new(exe)
        .args(["--ignored", "--exact", "manual_span_fixture", "--nocapture"])
        .output()
        .expect("run failing fixture subprocess");
    assert!(
        !output.status.success(),
        "failing fixture must exit non-zero"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains(&format!("tests/property.rs:{assert_line}:")),
        "expected failure location at assertion line {assert_line}, got:\n{combined}"
    );
    assert!(
        !combined.contains(&format!("tests/property.rs:{attr_line}:")),
        "failure must not point at attribute line {attr_line}, got:\n{combined}"
    );
}
