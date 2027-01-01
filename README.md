# veritest

Deterministic property-based testing, structural shrinking, and finite-state model checking for Rust with **zero external dependencies**.

## Why `veritest`?

- **Zero external dependencies**: Just 2 crates (`veritest` and `veritest-macros`) — no `syn`, `quote`, `rand`, or `regex-syntax` in your dev-dependency graph. Keeps compile times tiny and builds easy to audit.
- **Deterministic replay**: Driven purely by a SplitMix64 PRNG with no OS entropy. Every failure prints `VERITEST_SEED=0x...` so you can reproduce it verbatim on any machine.
- **Minimal counterexamples**: `#[property]` shrinks failing inputs greedily toward a minimal witness; `#[model_check]` uses breadth-first search (BFS) to report the shortest failing action trace from `init`.
- **Fail-closed bounds**: When `#[model_check]` exhausts `max_states` or `max_depth`, it fails loudly as `inconclusive` instead of silently reporting a pass.
- **Preserved source spans**: Proc macros splice original token streams directly, so assertion and invariant failures point at the exact line in your test.

## Installation

Add `veritest` as a dev-dependency (it re-exports `#[property]`, `#[model_check]`, and `#[derive(Arbitrary)]`):

```toml
[dev-dependencies]
veritest = "0.1"
```

Requires Rust **1.82+** (`std::panic::PanicHookInfo`).

## Quick Start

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

## Scope & Limitations

- `#[property]`, `#[model_check]`, and `#[derive(Arbitrary)]` support non-generic functions and types (no generic parameters or `where` clauses).
- Panic capture during shrinking and invariant checks requires `panic = "unwind"` (the default for `cargo test`).
- Default container/recursion bounds are `MAX_VEC_LEN = 8`, `MAX_STRING_LEN = 16`, and `MAX_DEPTH = 4`.

## License

Dual-licensed under [MIT](./LICENSE-MIT) or [Apache-2.0](./LICENSE-APACHE), at your option.
