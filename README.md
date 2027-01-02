# veritest

Deterministic property-based testing, structural shrinking, finite-state model checking, and `no_std` contracts for Rust with **zero external dependencies**.

## Why add `veritest` alongside `#[test]`?

`veritest` does not replace Rust's built-in test framework — it **extends** it. Both `#[property]` and `#[model_check]` expand to plain `#[test]` functions, so `cargo test`, test name filters, IDE run buttons, and CI pipelines all keep working unchanged.

Example-based `#[test]` functions are great for checking known scenarios, but they only test the cases you thought to write. Adding `veritest` covers the gaps:

- **Test invariants instead of guessing edge cases**: Hand-written `#[test]` cases easily miss boundary inputs. `#[property]` checks invariants (round-trips, idempotence, ordering, no-panic guarantees) across hundreds of boundary-biased generated inputs (`0`, `1`, `MIN`, `MAX`, `NaN`/`±inf`, empty and multi-byte Unicode strings, and nested collections).
- **Catch multi-step state-machine bugs**: Bugs that only trigger after a specific sequence of operations (queue wrap-around, cache eviction, protocol transitions, interleaved edits) are hard to anticipate by hand. `#[model_check]` exhaustively explores finite state spaces via breadth-first search (BFS) to report the **shortest failing action trace** from `init`, and fails closed as `inconclusive` when `max_states` or `max_depth` is hit instead of silently passing.
- **Minimal counterexamples with exact deterministic replay**: Driven by a SplitMix64 PRNG with no OS entropy, `#[property]` shrinks failing inputs greedily toward a minimal witness, preserves original source spans so panics point at the exact assertion line, and prints `VERITEST_SEED=0x...` to reproduce failures verbatim on any machine.
- **Practically free to adopt**: Just 2 crates (`veritest` and `veritest-macros`) and **zero external dependencies** — no `syn`, `quote`, `rand`, or `regex-syntax`, no custom test runner, and no regression files. Keeps compile times tiny and builds easy to audit.

## Installation

Add `veritest` as a dev-dependency (it re-exports `#[property]`, `#[model_check]`, and `#[derive(Arbitrary)]`):

```toml
[dev-dependencies]
veritest = "0.1"
```

For `no_std` contract annotations in library code, disable default features:

```toml
[dependencies]
veritest = { version = "0.1", default-features = false }
```

Requires Rust **1.82+** (`std::panic::PanicHookInfo`).

## Quick Start

### Contracts (`#[requires]`, `#[ensures]`, `#[invariant]`)

Contract macros work in both `std` and `no_std` crates, preserve `const fn`/`async fn`/`unsafe fn`/generics/`where` clauses, and compile out in release builds (checked under `cfg(any(test, debug_assertions))`, or unconditionally with the `always-check-contracts` feature):

```rust
use veritest::{ensures, invariant, requires};

struct BoundedCounter {
    value: u32,
    max: u32,
}

#[invariant(self.value <= self.max)]
impl BoundedCounter {
    #[ensures(|ret| if *ret { self.value == old(self.value) + 1 } else { self.value == old(self.value) })]
    pub fn inc(&mut self) -> bool {
        if self.value < self.max {
            self.value += 1;
            true
        } else {
            false
        }
    }
}

#[requires(divisor != 0)]
#[ensures(|ret: &i32| *ret * divisor <= dividend)]
pub const fn checked_div(dividend: i32, divisor: i32) -> i32 {
    dividend / divisor
}
```

### Property Testing (`#[property]` + `#[derive(Arbitrary)]`)

```rust
use veritest::{property, Arbitrary};

#[derive(Clone, Debug, PartialEq, Eq, Arbitrary)]
struct Packet {
    kind: u8,
    bytes: Vec<u8>,
}

#[property(cases = 256, seed = 0x1234)]
fn sort_is_idempotent_and_preserves_length(packet: Packet) {
    let mut once = packet.bytes.clone();
    once.sort_unstable();
    let mut twice = once.clone();
    twice.sort_unstable();
    assert_eq!(once, twice);
    assert_eq!(once.len(), packet.bytes.len());
}
```

### Finite-State Model Checking (`#[model_check]`)

```rust
use veritest::model_check;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Action {
    Inc,
    Reset,
}

#[model_check(max_states = 10_000, max_depth = 16)]
fn counter_stays_bounded() {
    init! { 0u8 }
    actions! { Action::Inc, Action::Reset }
    step! {
        |state: &u8, action: &Action| match action {
            Action::Inc => Some(state.saturating_add(1)),
            Action::Reset => Some(0),
        }
    }
    invariant! { |state: &u8| *state < 5 }
}
```

### Deterministic Replay

When a property or model check fails, it prints its exact seed:

```text
VERITEST_SEED=0x00000000c0ffee02
```

Export `VERITEST_SEED` (decimal or `0x`-prefixed hex, optional `_` separators) to replay the exact failing sequence:

```bash
VERITEST_SEED=0x00000000c0ffee02 cargo test my_failing_test
```

## Built-in Generators & Helpers

All helpers ship with **zero extra dependencies**:

- **Constrained wrappers**: `NonEmpty<T>`, `NonEmptyString`, `UnicodeString`, `InRange<const MIN: i64, const MAX: i64>`, `InRangeU<const MIN: u64, const MAX: u64>`, `FiniteF32`, and `FiniteF64` — invariants hold during both generation and shrinking.
- **Additional stdlib types**: `Box<T>`, `[T; N]`, `BTreeSet<T>`, `BTreeMap<K, V>`, `NonZeroU*` / `NonZeroI*`, `f32`, and `f64` (edge-biased with `NaN`, `±inf`, `-0.0`).
- **Precondition filtering (`assume!`)**: `veritest::assume!(cond)` skips invalid inputs during generation and excludes them during shrinking (failing loudly if too many inputs are rejected).
- **Per-test size & depth knobs**: `#[property(cases = 128, seed = 0x42, max_len = 32, max_depth = 6)]`, plus `VERITEST_CASES=<n>` alongside `VERITEST_SEED=0x...`.
- **Generics & recursive enums**: `#[derive(Arbitrary)]` supports generic type/const parameters (including bounds and `where` clauses) and terminates cleanly on `Box<Self>`-recursive enums by picking leaf variants when `depth == 0`.

## Benefits & Trade-offs

Compared with heavier property-testing crates like `proptest`, `veritest` combines type-driven property testing with bounded BFS model checking while keeping the dependency graph empty.

### When `veritest` shines

- **Property testing + model checking in one crate**: `#[model_check]` explores finite state machines breadth-first to guarantee a shortest failing action trace, with fail-closed `inconclusive` bounds.
- **Minimal footprint**: 2 crates (`veritest`, `veritest-macros`) and 0 external dependencies (vs. ~39 transitive crates for `proptest`), giving fast cold compiles, easy auditing, and zero version conflicts in multi-workspace or `no_std` repos.
- **Plain-Rust ergonomics**: Annotate ordinary typed functions with `#[property]` and derive `Arbitrary` (including generic types and `Box<Self>`-recursive enums) without a separate derive crate or strategy DSL; preserved source spans point failures at the exact line.
- **Zero-entropy reproducibility**: SplitMix64 replay with `VERITEST_SEED=0x...` and `VERITEST_CASES=...` produces identical runs locally and in CI without managing regression files.

### Trade-offs (when `proptest` is a better fit)

- **Complex dependent strategies**: `proptest`'s `Strategy` combinators (`prop_flat_map`, regex string generators) construct arbitrary dependent shapes without rejection sampling. `veritest` covers common constraints via wrapper types (`NonEmpty`, `InRange`, `FiniteF64`, etc.) and `assume!`.
- **Macro scope**: `#[property]` and `#[model_check]` themselves remain non-generic functions (though `#[derive(Arbitrary)]` supports generic/const-generic structs and enums).
- **Persistence & unwind**: Failures are not auto-saved to regression files, and panic capture during shrinking/invariants requires `panic = "unwind"` (the default for `cargo test`).

## License

Dual-licensed under [MIT](./LICENSE-MIT) or [Apache-2.0](./LICENSE-APACHE), at your option.
