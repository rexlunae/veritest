//! Deterministic property-based testing, structural shrinking, and finite-state
//! model checking for Rust with **zero external dependencies**.
//!
//! `veritest` exposes three opt-in verification primitives re-exported from
//! this crate (you only need `veritest` in `[dev-dependencies]`):
//!
//! - [`property`] — runs a test function over deterministic pseudo-random
//!   inputs generated via [`Arbitrary`], shrinking the first counterexample to
//!   a minimal witness.
//! - [`model_check`] — explores a finite state machine with breadth-first
//!   search (BFS), reporting the shortest failing action trace or explicitly
//!   returning [`ModelOutcome::Inconclusive`] when bounds are exhausted.
//! - [`Arbitrary`] (derive macro) — generates structural random value
//!   generators and shrinkers for structs and enums.
//!
//! # Deterministic Replay (`VERITEST_SEED`)
//!
//! Every generator is driven solely by [`Rng`] (SplitMix64) with no OS entropy.
//! Failing tests print `VERITEST_SEED=0x...`; exporting that environment
//! variable replays the exact failing sequence:
//!
//! ```text
//! VERITEST_SEED=0x00000000c0ffee02 cargo test my_failing_property
//! ```
//!
//! # Quick Start
//!
//! ## Property Testing & Structural Shrinking
//!
//! ```
//! use veritest::{check_property, Arbitrary};
//!
//! #[derive(Clone, Debug, PartialEq, Eq, Arbitrary)]
//! struct Pair {
//!     left: u8,
//!     right: u8,
//! }
//!
//! let failure = check_property("bounded_sum", 64, 0x1234, |p: Pair| {
//!     assert!(u16::from(p.left) + u16::from(p.right) < 120);
//! })
//! .expect("expected counterexample");
//!
//! assert_eq!(u16::from(failure.minimal.left) + u16::from(failure.minimal.right), 120);
//! ```
//!
//! ## Finite-State Model Checking
//!
//! ```
//! use veritest::{check_model, ModelCheckConfig, ModelOutcome};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
//! enum Action {
//!     Inc,
//! }
//!
//! let cfg = ModelCheckConfig {
//!     name: "counter_bound",
//!     max_states: 1_000,
//!     max_depth: 10,
//!     seed: 0x42,
//!     invariant_expr: "*state < 3",
//!     invariant_file: file!(),
//!     invariant_line: line!(),
//!     invariant_column: column!(),
//! };
//!
//! let outcome = check_model(
//!     cfg,
//!     || 0u8,
//!     || vec![Action::Inc],
//!     |state, action| match action {
//!         Action::Inc => Some(*state + 1),
//!     },
//!     |state| *state < 3,
//! );
//!
//! match outcome {
//!     ModelOutcome::Failed(f) => assert_eq!(f.trace, vec![Action::Inc; 3]),
//!     other => panic!("expected failure, got {other:?}"),
//! }
//! ```

mod arbitrary;
mod model_check;
mod rng;
mod runner;

/// Skips the current `#[property]` input when `$cond` is false, both during
/// generation and during shrinking.
#[macro_export]
macro_rules! assume {
    ($cond:expr $(,)?) => {
        if !($cond) {
            $crate::reject_assumption();
        }
    };
}

pub use arbitrary::{
    Arbitrary, FiniteF32, FiniteF64, GenConfig, InRange, InRangeU, NonEmpty, NonEmptyString,
    UnicodeString, MAX_DEPTH, MAX_STRING_LEN, MAX_VEC_LEN,
};
pub use model_check::{
    check_model, render_model_failure, render_model_limit, run_model_check, ModelCheckConfig,
    ModelFailure, ModelLimit, ModelLimitKind, ModelOutcome, DEFAULT_MAX_DEPTH, DEFAULT_MAX_STATES,
};
pub use rng::{parse_seed, resolve_seed, Rng};
pub use runner::{
    check_property, check_property_with_config, reject_assumption, render_failure, resolve_cases,
    run_property, run_property_with_config, Failure, PropertyConfig,
};
pub use veritest_macros::{model_check, property, Arbitrary};

#[cfg(test)]
mod tests;
