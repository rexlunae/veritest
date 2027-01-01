use veritest::{check_model, check_property, ModelCheckConfig, ModelOutcome};

#[test]
fn property_determinism_20_seeds_by_10_replays() {
    for seed in 1u64..=20 {
        let expected = check_property("prop_replay", 64, seed, |x: u16| {
            assert!(x < 500, "x={x} exceeded 500");
        })
        .expect("expected counterexample");
        for _ in 0..10 {
            let actual = check_property("prop_replay", 64, seed, |x: u16| {
                assert!(x < 500, "x={x} exceeded 500");
            })
            .expect("expected counterexample");
            assert_eq!(actual.seed, expected.seed);
            assert_eq!(actual.original, expected.original);
            assert_eq!(actual.minimal, expected.minimal);
        }
    }
}

#[test]
fn model_check_determinism_20_seeds_by_10_replays() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Act {
        A,
        B,
    }
    for seed in 1u64..=20 {
        let cfg = ModelCheckConfig {
            name: "mc_replay",
            max_states: 256,
            max_depth: 10,
            seed,
            invariant_expr: "*s < 3",
            invariant_file: file!(),
            invariant_line: line!(),
            invariant_column: column!(),
        };
        let expected = match check_model(
            cfg.clone(),
            || 0u8,
            || vec![Act::A, Act::B],
            |s, _| Some(s.saturating_add(1)),
            |s| *s < 3,
        ) {
            ModelOutcome::Failed(f) => f,
            other => panic!("expected failure, got {other:?}"),
        };
        for _ in 0..10 {
            let actual = match check_model(
                cfg.clone(),
                || 0u8,
                || vec![Act::A, Act::B],
                |s, _| Some(s.saturating_add(1)),
                |s| *s < 3,
            ) {
                ModelOutcome::Failed(f) => f,
                other => panic!("expected failure, got {other:?}"),
            };
            assert_eq!(actual.trace, expected.trace);
            assert_eq!(actual.state, expected.state);
            assert_eq!(actual.states_explored, expected.states_explored);
        }
    }
}

#[test]
fn invalid_veritest_seed_reports_clear_error() {
    if std::env::var("VERITEST_SEED_SUBPROCESS").is_ok() {
        let _ = veritest::resolve_seed(0);
        return;
    }
    let exe = std::env::current_exe().expect("current_exe");
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("invalid_veritest_seed_reports_clear_error")
        .env("VERITEST_SEED_SUBPROCESS", "1")
        .env("VERITEST_SEED", "not-a-seed")
        .output()
        .expect("spawn subprocess");
    assert!(!output.status.success());
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("VERITEST_SEED"),
        "expected VERITEST_SEED in panic output, got:\n{combined}"
    );
}
