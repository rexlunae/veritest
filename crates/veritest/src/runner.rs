//! Deterministic property runner, shrinking loop, precondition filtering, and
//! structured failure output.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::sync::Once;

use crate::arbitrary::{
    with_gen_config, Arbitrary, GenConfig, MAX_DEPTH, MAX_STRING_LEN, MAX_VEC_LEN,
};
use crate::rng::{parse_seed, resolve_seed, Rng};

thread_local! {
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static PANIC_MSG: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct AssumeRejected;

/// Internal panic-unwind sentinel used by [`crate::assume!`].
#[doc(hidden)]
pub fn reject_assumption() -> ! {
    panic::panic_any(AssumeRejected)
}

/// Configuration for running a property test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyConfig {
    pub cases: u32,
    pub seed: u64,
    pub max_vec_len: usize,
    pub max_string_len: usize,
    pub max_depth: usize,
}

impl Default for PropertyConfig {
    fn default() -> Self {
        Self {
            cases: 256,
            seed: 0,
            max_vec_len: MAX_VEC_LEN,
            max_string_len: MAX_STRING_LEN,
            max_depth: MAX_DEPTH,
        }
    }
}

/// Resolves `VERITEST_CASES`, which overrides the attribute case count when set.
pub fn resolve_cases(attribute_cases: u32) -> u32 {
    match std::env::var("VERITEST_CASES") {
        Ok(raw) => {
            let parsed = parse_seed(&raw)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&v| v > 0);
            parsed.unwrap_or_else(|| {
                panic!(
                    "invalid VERITEST_CASES={raw:?}; expected a positive decimal or 0x-prefixed hexadecimal u32"
                )
            })
        }
        Err(_) => attribute_cases,
    }
}

/// Details of a failing property case after shrinking.
#[derive(Clone, Debug)]
pub struct Failure<P> {
    pub name: String,
    pub seed: u64,
    pub original: P,
    pub minimal: P,
    pub message: String,
}

pub(crate) fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let default_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if CAPTURE.with(Cell::get) {
                if !info.payload().is::<AssumeRejected>() {
                    let msg = panic_message(info);
                    PANIC_MSG.with(|slot| *slot.borrow_mut() = Some(msg));
                }
            } else {
                default_hook(info);
            }
        }));
    });
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

fn panic_message(info: &PanicHookInfo<'_>) -> String {
    let message = panic_text(info.payload());
    match info.location() {
        Some(loc) => format!(
            "{message} (at {}:{}:{})",
            loc.file(),
            loc.line(),
            loc.column()
        ),
        None => message,
    }
}

pub(crate) enum RunOutcome {
    Passed,
    Rejected,
    Failed(String),
}

pub(crate) fn run_capturing_outcome<F: FnOnce()>(f: F) -> RunOutcome {
    CAPTURE.with(|flag| flag.set(true));
    PANIC_MSG.with(|slot| *slot.borrow_mut() = None);
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    CAPTURE.with(|flag| flag.set(false));
    match result {
        Ok(()) => RunOutcome::Passed,
        Err(payload) => {
            if payload.is::<AssumeRejected>() {
                RunOutcome::Rejected
            } else {
                let captured = PANIC_MSG.with(|slot| slot.borrow_mut().take());
                RunOutcome::Failed(captured.unwrap_or_else(|| panic_text(payload.as_ref())))
            }
        }
    }
}

pub(crate) fn run_capturing<F: FnOnce()>(f: F) -> Result<(), String> {
    match run_capturing_outcome(f) {
        RunOutcome::Passed => Ok(()),
        RunOutcome::Rejected => Err("assumption rejected via veritest::assume!".to_string()),
        RunOutcome::Failed(message) => Err(message),
    }
}

fn minimize<P: Arbitrary, F: Fn(P)>(
    original: &P,
    property: &F,
    first_message: String,
) -> (P, String) {
    let mut current = original.clone();
    let mut message = first_message;
    // Defense in depth: never revisit a value already evaluated, even if a
    // shrinker emits a non-decreasing candidate and would otherwise cycle.
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(format!("{current:?}"));
    loop {
        let mut reduced = None;
        for candidate in current.shrink_candidates() {
            let key = format!("{candidate:?}");
            if !seen.insert(key) {
                continue;
            }
            if let RunOutcome::Failed(candidate_message) =
                run_capturing_outcome(|| property(candidate.clone()))
            {
                reduced = Some((candidate, candidate_message));
                break;
            }
        }
        match reduced {
            Some((next, next_message)) => {
                current = next;
                message = next_message;
            }
            None => break,
        }
    }
    (current, message)
}

/// Runs `property` using an explicit [`PropertyConfig`].
///
/// `VERITEST_SEED` overrides `config.seed` and `VERITEST_CASES` overrides
/// `config.cases` when set. Inputs rejected by [`crate::assume!`] are skipped
/// (and excluded during shrinking) up to a bounded rejection budget.
pub fn check_property_with_config<P, F>(
    name: &str,
    config: PropertyConfig,
    property: F,
) -> Option<Failure<P>>
where
    P: Arbitrary,
    F: Fn(P),
{
    install_panic_hook();
    let base_seed = resolve_seed(config.seed);
    let cases = resolve_cases(config.cases);
    let max_rejections = u64::from(cases).saturating_mul(10).max(64);
    let gen_cfg = GenConfig {
        max_vec_len: config.max_vec_len,
        max_string_len: config.max_string_len,
        max_depth: config.max_depth,
    };

    with_gen_config(gen_cfg, || {
        let mut accepted = 0u32;
        let mut rejected = 0u64;
        let mut attempt = 0u64;
        while accepted < cases {
            let case_seed = base_seed.wrapping_add(attempt);
            attempt = attempt.wrapping_add(1);
            let mut rng = Rng::seed_from_u64(case_seed);
            let input = <P as Arbitrary>::arbitrary(&mut rng);
            match run_capturing_outcome(|| property(input.clone())) {
                RunOutcome::Passed => {
                    accepted += 1;
                }
                RunOutcome::Rejected => {
                    rejected += 1;
                    if rejected > max_rejections {
                        return Some(Failure {
                            name: name.to_string(),
                            seed: case_seed,
                            original: input.clone(),
                            minimal: input,
                            message: format!(
                                "too many inputs rejected by veritest::assume! ({rejected} rejections before reaching {cases} accepted cases)"
                            ),
                        });
                    }
                }
                RunOutcome::Failed(message) => {
                    let (minimal, minimal_message) = minimize(&input, &property, message);
                    return Some(Failure {
                        name: name.to_string(),
                        seed: case_seed,
                        original: input,
                        minimal,
                        message: minimal_message,
                    });
                }
            }
        }
        None
    })
}

/// Runs `property` over deterministic inputs derived from `attribute_seed`.
///
/// `VERITEST_SEED` overrides `attribute_seed` and `VERITEST_CASES` overrides
/// `cases` when set. Returns the first failure after shrinking, or `None` if
/// every case passed.
pub fn check_property<P, F>(
    name: &str,
    cases: u32,
    attribute_seed: u64,
    property: F,
) -> Option<Failure<P>>
where
    P: Arbitrary,
    F: Fn(P),
{
    check_property_with_config(
        name,
        PropertyConfig {
            cases,
            seed: attribute_seed,
            ..PropertyConfig::default()
        },
        property,
    )
}

/// Formats a failure as the structured, reproducible diagnostic block.
pub fn render_failure<P: Arbitrary>(failure: &Failure<P>) -> String {
    format!(
        "property `{}` failed\nVERITEST_SEED=0x{:016x}\noriginal input: {:?}\nshrunk minimal witness: {:?}\nfailure: {}",
        failure.name, failure.seed, failure.original, failure.minimal, failure.message
    )
}

/// Runs a property from a `#[property]` test using an explicit [`PropertyConfig`].
pub fn run_property_with_config<P, F>(name: &str, config: PropertyConfig, property: F)
where
    P: Arbitrary,
    F: Fn(P),
{
    if let Some(failure) = check_property_with_config(name, config, property) {
        eprintln!("{}", render_failure(&failure));
        panic!(
            "property `{name}` failed; reproduce with VERITEST_SEED=0x{:016x}",
            failure.seed
        );
    }
}

/// Runs a property from a `#[property]` test, printing the structured failure
/// block and panicking when a case fails.
pub fn run_property<P, F>(name: &str, cases: u32, attribute_seed: u64, property: F)
where
    P: Arbitrary,
    F: Fn(P),
{
    run_property_with_config(
        name,
        PropertyConfig {
            cases,
            seed: attribute_seed,
            ..PropertyConfig::default()
        },
        property,
    );
}
