//! Deterministic property-based testing, structural shrinking, finite-state
//! model checking, and `no_std` Design-by-Contract macros for Rust with
//! **zero external dependencies**.
//!
//! `veritest` exposes two families of primitives (you only need `veritest` in
//! `[dependencies]` with `default-features = false` for `no_std` contracts, or
//! in `[dev-dependencies]` for `std` testing):
//!
//! ## Contracts (available in both `std` and `no_std`)
//!
//! - [`requires`] — precondition asserted on function entry.
//! - [`ensures`] — postcondition asserted on function exit, with optional
//!   `|ret|` / `|ret: &T|` return binding and `old(expr)` entry snapshots.
//! - [`invariant`] — invariant asserted on both entry and exit of a function
//!   or every `&self` / `&mut self` method in an `impl` block.
//!
//! By default, contract checks are compiled in under `cfg(any(test, debug_assertions))`
//! and compile out in release builds. Enable the `always-check-contracts`
//! feature to enforce contracts unconditionally.
//!
//! ## Testing & Model Checking (requires default `std` feature)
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
//! # #[cfg(feature = "std")]
//! # {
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
//! # }
//! ```
//!
//! ## Finite-State Model Checking
//!
//! ```
//! # #[cfg(feature = "std")]
//! # {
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
//! # }
//! ```

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "std")]
mod arbitrary;
#[cfg(feature = "std")]
mod model_check;
#[cfg(feature = "std")]
mod rng;
#[cfg(feature = "std")]
mod runner;

/// Skips the current `#[property]` input when `$cond` is false, both during
/// generation and during shrinking.
#[cfg(feature = "std")]
#[macro_export]
macro_rules! assume {
    ($cond:expr $(,)?) => {
        if !($cond) {
            $crate::reject_assumption();
        }
    };
}

pub use veritest_macros::{ensures, invariant, requires};

#[cfg(feature = "std")]
pub use arbitrary::{
    Arbitrary, FiniteF32, FiniteF64, GenConfig, InRange, InRangeU, NonEmpty, NonEmptyString,
    UnicodeString, MAX_DEPTH, MAX_STRING_LEN, MAX_VEC_LEN,
};
#[cfg(feature = "std")]
pub use model_check::{
    check_model, render_model_failure, render_model_limit, run_model_check, ModelCheckConfig,
    ModelFailure, ModelLimit, ModelLimitKind, ModelOutcome, DEFAULT_MAX_DEPTH, DEFAULT_MAX_STATES,
};
#[cfg(feature = "std")]
pub use rng::{parse_seed, resolve_seed, Rng};
#[cfg(feature = "std")]
pub use runner::{
    check_property, check_property_with_config, reject_assumption, render_failure, resolve_cases,
    run_property, run_property_with_config, Failure, PropertyConfig,
};
#[cfg(feature = "std")]
pub use veritest_macros::{model_check, property, Arbitrary};

#[cfg(all(test, feature = "std"))]
mod tests;
