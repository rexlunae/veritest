//! Deterministic property runner, shrinking loop, and structured failure output.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::sync::Once;

use crate::arbitrary::Arbitrary;
use crate::rng::{resolve_seed, Rng};

thread_local! {
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static PANIC_MSG: RefCell<Option<String>> = const { RefCell::new(None) };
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
                let msg = panic_message(info);
                PANIC_MSG.with(|slot| *slot.borrow_mut() = Some(msg));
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

pub(crate) fn run_capturing<F: FnOnce()>(f: F) -> Result<(), String> {
    CAPTURE.with(|flag| flag.set(true));
    PANIC_MSG.with(|slot| *slot.borrow_mut() = None);
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    CAPTURE.with(|flag| flag.set(false));
    match result {
        Ok(()) => Ok(()),
        Err(payload) => {
            let captured = PANIC_MSG.with(|slot| slot.borrow_mut().take());
            Err(captured.unwrap_or_else(|| panic_text(payload.as_ref())))
        }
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
            if let Err(candidate_message) = run_capturing(|| property(candidate.clone())) {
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

/// Runs `property` over deterministic inputs derived from `attribute_seed`.
///
/// `VERITEST_SEED` overrides `attribute_seed` when set. Returns the first
/// failure after shrinking, or `None` if every case passed.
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
    install_panic_hook();
    let base_seed = resolve_seed(attribute_seed);
    for case in 0..cases {
        let case_seed = base_seed.wrapping_add(u64::from(case));
        let mut rng = Rng::seed_from_u64(case_seed);
        let input = <P as Arbitrary>::arbitrary(&mut rng);
        if let Err(message) = run_capturing(|| property(input.clone())) {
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
    None
}

/// Formats a failure as the structured, reproducible diagnostic block.
pub fn render_failure<P: Arbitrary>(failure: &Failure<P>) -> String {
    format!(
        "property `{}` failed\nVERITEST_SEED=0x{:016x}\noriginal input: {:?}\nshrunk minimal witness: {:?}\nfailure: {}",
        failure.name, failure.seed, failure.original, failure.minimal, failure.message
    )
}

/// Runs a property from a `#[property]` test, printing the structured failure
/// block and panicking when a case fails.
pub fn run_property<P, F>(name: &str, cases: u32, attribute_seed: u64, property: F)
where
    P: Arbitrary,
    F: Fn(P),
{
    if let Some(failure) = check_property(name, cases, attribute_seed, property) {
        eprintln!("{}", render_failure(&failure));
        panic!(
            "property `{name}` failed; reproduce with VERITEST_SEED=0x{:016x}",
            failure.seed
        );
    }
}
