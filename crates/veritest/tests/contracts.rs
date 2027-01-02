use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use veritest::{
    check_model, check_property, ensures, invariant, requires, ModelCheckConfig, ModelOutcome,
};

#[requires(divisor != 0)]
#[ensures(|ret: &i32| *ret * divisor <= dividend)]
fn checked_div_nonneg(dividend: i32, divisor: i32) -> i32 {
    dividend / divisor
}

#[requires(x > 0)]
#[ensures(|ret| *ret == x)]
fn buggy_postcondition(x: i32) -> i32 {
    x + 1
}

#[test]
fn requires_passes_and_fails_with_message() {
    assert_eq!(checked_div_nonneg(10, 3), 3);
    let err = std::panic::catch_unwind(|| checked_div_nonneg(10, 0)).unwrap_err();
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .expect("string panic payload");
    assert!(msg.contains("precondition failed"), "got: {msg}");
    assert!(msg.contains("checked_div_nonneg"), "got: {msg}");
    assert!(msg.contains("divisor != 0"), "got: {msg}");
}

#[test]
fn ensures_passes_and_fails_with_message() {
    let err = std::panic::catch_unwind(|| buggy_postcondition(5)).unwrap_err();
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .expect("string panic payload");
    assert!(msg.contains("postcondition failed"), "got: {msg}");
    assert!(msg.contains("buggy_postcondition"), "got: {msg}");
}

#[ensures(|ret| *ret == old(xs[idx]))]
#[requires(idx < xs.len())]
fn read_at_stacked_reversed_attrs(xs: &[u32], idx: usize) -> u32 {
    xs[idx]
}

#[test]
fn requires_runs_before_old_even_when_listed_after_ensures() {
    assert_eq!(read_at_stacked_reversed_attrs(&[10, 20, 30], 1), 20);
    let err = std::panic::catch_unwind(|| read_at_stacked_reversed_attrs(&[10], 99)).unwrap_err();
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .expect("string panic payload");
    assert!(
        msg.contains("precondition failed"),
        "expected precondition before old() index, got: {msg}"
    );
}

#[derive(Clone, Debug)]
struct OldMethodHolder {
    val: u32,
}

impl OldMethodHolder {
    fn old(&self) -> u32 {
        self.val
    }
}

#[ensures(|ret| *ret == holder.old() + old(holder.val))]
fn old_method_call_is_not_rewritten(holder: &OldMethodHolder) -> u32 {
    holder.val * 2
}

#[test]
fn old_does_not_rewrite_method_calls() {
    let h = OldMethodHolder { val: 7 };
    assert_eq!(old_method_call_is_not_rewritten(&h), 14);
}

struct BoundedCounter {
    value: u32,
    max: u32,
}

#[invariant(self.value <= self.max)]
impl BoundedCounter {
    fn new(max: u32) -> Self {
        Self { value: 0, max }
    }

    fn into_inner(self) -> u32 {
        self.value
    }

    #[ensures(|ret| if *ret { self.value == old(self.value) + 1 } else { self.value == old(self.value) })]
    fn inc(&mut self) -> bool {
        if self.value < self.max {
            self.value += 1;
            true
        } else {
            false
        }
    }

    #[ensures(self.value == 0)]
    fn reset(&mut self) {
        self.value = 0;
    }

    #[ensures(|ret| *ret == self.value)]
    fn get(&self) -> u32 {
        self.value
    }

    fn corrupt_exit(&mut self) {
        self.value = self.max + 1;
    }
}

#[test]
fn impl_invariant_skips_new_and_consuming_self_and_checks_entry_exit() {
    let mut c = BoundedCounter::new(2);
    assert_eq!(c.get(), 0);
    assert!(c.inc());
    assert!(c.inc());
    assert!(!c.inc());
    assert_eq!(c.get(), 2);
    c.reset();
    assert_eq!(c.get(), 0);
    assert_eq!(c.into_inner(), 0);

    let mut bad_exit = BoundedCounter::new(1);
    let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bad_exit.corrupt_exit();
    }))
    .unwrap_err();
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .expect("string panic payload");
    assert!(msg.contains("exit invariant failed"), "got: {msg}");

    let bad_entry = BoundedCounter { value: 5, max: 1 };
    let err = std::panic::catch_unwind(|| bad_entry.get()).unwrap_err();
    let msg = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .expect("string panic payload");
    assert!(msg.contains("entry invariant failed"), "got: {msg}");
}

#[invariant(x < 10)]
#[ensures(|ret| *ret == old(x) + 1)]
#[requires(x < 9)]
fn single_fn_invariant_and_multiple_ensures(x: u32) -> u32 {
    x + 1
}

#[test]
fn stacked_single_fn_invariant_works() {
    assert_eq!(single_fn_invariant_and_multiple_ensures(3), 4);
}

#[requires(a <= 100)]
#[ensures(|ret| *ret >= a)]
const fn const_with_early_return(a: u32) -> u32 {
    if a == 0 {
        return 1;
    }
    a
}

#[requires(a <= 100)]
#[ensures(|ret| *ret == a + 1)]
const fn const_without_early_return(a: u32) -> u32 {
    a + 1
}

const CONST_EVAL_EARLY: u32 = const_with_early_return(0);
const CONST_EVAL_PLAIN: u32 = const_without_early_return(41);

#[test]
fn const_fn_contracts_evaluate_at_compile_time() {
    assert_eq!(CONST_EVAL_EARLY, 1);
    assert_eq!(CONST_EVAL_PLAIN, 42);
    assert_eq!(const_with_early_return(5), 5);
}

#[ensures(|ret| *ret >= a && *ret >= b)]
fn generic_max<'a, T, const N: usize>(a: &'a T, b: &'a T) -> &'a T
where
    T: Ord,
{
    let _ = N;
    if a >= b {
        a
    } else {
        b
    }
}

#[test]
fn generics_lifetimes_and_where_clauses_work() {
    assert_eq!(*generic_max::<u32, 4>(&3, &7), 7);
}

#[derive(Debug, PartialEq, Eq)]
struct ErrA;
#[derive(Debug, PartialEq, Eq)]
struct ErrB;
impl From<ErrA> for ErrB {
    fn from(_: ErrA) -> Self {
        Self
    }
}

fn fallible_a(ok: bool) -> Result<u32, ErrA> {
    if ok {
        Ok(10)
    } else {
        Err(ErrA)
    }
}

#[ensures(|ret| match ret { Ok(v) => *v == 20, Err(e) => *e == ErrB })]
fn fallible_b(ok: bool) -> Result<u32, ErrB> {
    let v = fallible_a(ok)?;
    Ok(v * 2)
}

#[test]
fn question_mark_from_conversion_works() {
    assert_eq!(fallible_b(true), Ok(20));
    assert_eq!(fallible_b(false), Err(ErrB));
}

#[requires(x < 10)]
#[ensures(|ret| *ret == x + 1)]
async fn async_inc(x: u32) -> u32 {
    x + 1
}

fn block_on_ready<F: Future>(mut fut: F) -> F::Output {
    fn noop(_: *const ()) {}
    fn clone_waker(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone_waker, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let pinned = unsafe { Pin::new_unchecked(&mut fut) };
    match pinned.poll(&mut cx) {
        Poll::Ready(val) => val,
        Poll::Pending => panic!("expected immediately ready future"),
    }
}

#[test]
fn async_fn_contracts_work() {
    assert_eq!(block_on_ready(async_inc(4)), 5);
}

#[requires(!ptr.is_null())]
#[ensures(|ret| *ret > 0)]
unsafe fn unsafe_read_pos(ptr: *const u32) -> u32 {
    unsafe { *ptr }
}

#[test]
fn unsafe_fn_contracts_work() {
    let v = 9u32;
    assert_eq!(unsafe { unsafe_read_pos(&v) }, 9);
}

#[ensures(|ret| *ret < 100)]
fn buggy_contract_for_property(x: u8) -> u8 {
    x
}

#[test]
fn property_and_model_check_catch_contract_failures() {
    let failure = check_property("contract_prop", 128, 0x99, |x: u8| {
        let _ = buggy_contract_for_property(x);
    })
    .expect("expected contract failure");
    assert_eq!(failure.minimal, 100);
    assert!(
        failure.message.contains("postcondition failed"),
        "got: {}",
        failure.message
    );

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Act {
        Step,
    }
    let cfg = ModelCheckConfig {
        name: "contract_mc",
        max_states: 16,
        max_depth: 5,
        seed: 0x1,
        invariant_expr: "true",
        invariant_file: file!(),
        invariant_line: line!(),
        invariant_column: column!(),
    };
    let outcome = check_model(
        cfg,
        || 98u8,
        || vec![Act::Step],
        |s, Act::Step| Some(s.saturating_add(1)),
        |s| {
            let _ = buggy_contract_for_property(*s);
            true
        },
    );
    match outcome {
        ModelOutcome::Failed(f) => {
            assert_eq!(f.trace, vec![Act::Step, Act::Step]);
        }
        other => panic!("expected model failure, got {other:?}"),
    }
}
