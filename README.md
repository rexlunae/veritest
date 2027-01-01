# veritest

Deterministic property-based testing, structural shrinking, and finite-state model checking for Rust with **zero external dependencies**.

## Features

- **`#[property]`**: Runs a test over deterministic SplitMix64-generated inputs and shrinks the first failing input to a minimal counterexample.
- **`#[model_check]`**: Explores finite state machines with breadth-first search (BFS), printing the shortest failing action trace or explicitly failing as `inconclusive` when `max_states` / `max_depth` bounds are exhausted.
- **`#[derive(Arbitrary)]`**: Pure-`std` proc macro deriving structural generation and shrinking for structs and enums (no `syn`/`quote` compile overhead).
- **100% deterministic replay**: No OS entropy is ever used. Every failure prints `VERITEST_SEED=0x...` for exact reproduction.

## Installation

Add `veritest` as a dev-dependency (it re-exports `#[property]`, `#[model_check]`, and `#[derive(Arbitrary)]`):

```toml
[dev-dependencies]
veritest = { git = "https://github.com/rexlunae/veritest" }
```

Requires Rust **1.82+** (`std::panic::PanicHookInfo`).

## Usage

### Property Testing

```rust
use veritest::{property, Arbitrary};

#[derive(Clone, Debug, PartialEq, Eq, Arbitrary)]
struct Packet {
    kind: u8,
    bytes: Vec<u8>,
}

#[property(cases = 256, seed = 0x1234)]
fn encode_decode_roundtrips(packet: Packet) {
    assert_eq!(packet.bytes.len(), packet.bytes.clone().len());
}
```

### Finite-State Model Checking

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

When a property or model check fails, it prints the exact seed:

```text
VERITEST_SEED=0x00000000c0ffee02
```

Replay it verbatim (decimal or `0x`-prefixed hexadecimal, optional `_` separators):

```bash
VERITEST_SEED=0x00000000c0ffee02 cargo test my_failing_test
```

## Examples & Verification

```bash
cargo run --example property_shrinking
cargo run --example model_checking
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --doc
```

## License

Dual-licensed under [MIT](./LICENSE-MIT) or [Apache-2.0](./LICENSE-APACHE), at your option.
