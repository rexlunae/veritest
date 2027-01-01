//! Proc macros for veritest verification harnesses: `#[property]`,
//! `#[model_check]`, and `#[derive(Arbitrary)]`. Token parsing is std-only (no
//! syn/quote).

extern crate proc_macro;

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
