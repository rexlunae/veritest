//! Proc macros for veritest verification harnesses: `#[property]`,
//! `#[model_check]`, `#[derive(Arbitrary)]`, and `no_std` Design-by-Contract
//! attributes (`#[requires]`, `#[ensures]`, `#[invariant]`). Token parsing is
//! std-only (no syn/quote).

extern crate proc_macro;

mod contracts;
mod derive;
mod model_check;
mod parse;
mod property;

use proc_macro::TokenStream;

/// Runs a test function as a property test over deterministic generated inputs.
///
/// `#[property(cases = 64, seed = 0x1234)]` rewrites the annotated function into
/// a plain `#[test]` that calls the runtime driver.
#[proc_macro_attribute]
pub fn property(attr: TokenStream, item: TokenStream) -> TokenStream {
    match property::expand_property(attr, item) {
        Ok(tokens) => tokens,
        Err(message) => parse::error_ts(&format!("#[property] error: {message}")),
    }
}

/// Expands a finite-state machine spec into a deterministic model-check test.
///
/// `#[model_check(max_states = 50_000, max_depth = 32)]` rewrites the annotated
/// function into a plain `#[test]` that calls the runtime driver. The function
/// body contains `init! { ... }`, `actions! { ... }`, `step! { ... }`, and
/// `invariant! { ... }` items.
#[proc_macro_attribute]
pub fn model_check(attr: TokenStream, item: TokenStream) -> TokenStream {
    match model_check::expand_model_check(attr, item) {
        Ok(tokens) => tokens,
        Err(message) => parse::error_ts(&format!("#[model_check] error: {message}")),
    }
}

/// Derives structural generation and shrinking for structs and enums.
#[proc_macro_derive(Arbitrary)]
pub fn derive_arbitrary(item: TokenStream) -> TokenStream {
    match derive::expand_derive(item) {
        Ok(code) => code
            .parse()
            .unwrap_or_else(|_| parse::error_ts("#[derive(Arbitrary)] generated invalid tokens")),
        Err(message) => parse::error_ts(&format!("#[derive(Arbitrary)] error: {message}")),
    }
}

/// Checks a precondition on function entry using `core::assert!`.
///
/// By default the check runs under `cfg(any(test, debug_assertions))` and
/// compiles out in release builds. Enable the `always-check-contracts` feature
/// to keep checks active unconditionally.
#[proc_macro_attribute]
pub fn requires(attr: TokenStream, item: TokenStream) -> TokenStream {
    match contracts::expand_contract(contracts::ContractKind::Requires, attr, item) {
        Ok(tokens) => tokens,
        Err(message) => parse::error_ts(&format!("#[requires] error: {message}")),
    }
}

/// Checks a postcondition on function exit using `core::assert!`.
///
/// Supports `#[ensures(|ret| cond)]`, `#[ensures(|ret: &T| cond)]`, and
/// `#[ensures(cond)]` (without a return binding), as well as `old(expr)` entry
/// snapshots. By default the check runs under `cfg(any(test, debug_assertions))`
/// and compiles out in release builds.
#[proc_macro_attribute]
pub fn ensures(attr: TokenStream, item: TokenStream) -> TokenStream {
    match contracts::expand_contract(contracts::ContractKind::Ensures, attr, item) {
        Ok(tokens) => tokens,
        Err(message) => parse::error_ts(&format!("#[ensures] error: {message}")),
    }
}

/// Checks an invariant on both entry and exit of a function, or of every
/// `&self` / `&mut self` method inside an `impl` block.
///
/// By default the check runs under `cfg(any(test, debug_assertions))` and
/// compiles out in release builds.
#[proc_macro_attribute]
pub fn invariant(attr: TokenStream, item: TokenStream) -> TokenStream {
    match contracts::expand_contract(contracts::ContractKind::Invariant, attr, item) {
        Ok(tokens) => tokens,
        Err(message) => parse::error_ts(&format!("#[invariant] error: {message}")),
    }
}
