//! Demonstrates deterministic BFS model checking and shortest-trace output.

use veritest::{check_model, render_model_failure, ModelCheckConfig, ModelOutcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Action {
    Arm,
    Charge,
    Fire,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Launcher {
    armed: bool,
    charged: bool,
    fired: bool,
}

fn main() {
    let cfg = ModelCheckConfig {
        name: "launcher_safety",
        max_states: 1_000,
        max_depth: 16,
        seed: 0x0000_0000_0000_0007,
        invariant_expr: "!state.fired",
        invariant_file: file!(),
        invariant_line: line!(),
        invariant_column: column!(),
    };

    let outcome = check_model(
        cfg,
        || Launcher {
            armed: false,
            charged: false,
            fired: false,
        },
        || vec![Action::Arm, Action::Charge, Action::Fire],
        |state, action| match action {
            Action::Arm if !state.armed => Some(Launcher {
                armed: true,
                ..*state
            }),
            Action::Charge if state.armed && !state.charged => Some(Launcher {
                charged: true,
                ..*state
            }),
            Action::Fire if state.armed && state.charged && !state.fired => Some(Launcher {
                fired: true,
                ..*state
            }),
            _ => None,
        },
        |state| !state.fired,
    );

    match outcome {
        ModelOutcome::Failed(failure) => {
            println!("{}", render_model_failure(&failure));
            assert_eq!(
                failure.trace,
                vec![Action::Arm, Action::Charge, Action::Fire]
            );
        }
        other => panic!("expected invariant failure, got {other:?}"),
    }
}
