use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroI16, NonZeroU32};

use veritest::{
    assume, check_property, property, Arbitrary, FiniteF32, FiniteF64, InRange, InRangeU, NonEmpty,
    NonEmptyString, Rng, UnicodeString, MAX_STRING_LEN, MAX_VEC_LEN,
};

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Pair<T, U> {
    left: T,
    right: U,
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Sorted<T: Ord>(BTreeSet<T>);

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
struct Fixed<T, const N: usize>([T; N]);

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
enum Either<L, R> {
    Left(L),
    Right(R),
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
enum Expr {
    Lit(i32),
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
}

#[derive(Arbitrary, Clone, Debug, PartialEq, Eq)]
enum Mode {
    Idle,
    Active(u8),
    Named { code: u16 },
}

fn expr_depth(expr: &Expr) -> usize {
    match expr {
        Expr::Lit(_) => 0,
        Expr::Neg(inner) => 1 + expr_depth(inner),
        Expr::Add(a, b) => 1 + expr_depth(a).max(expr_depth(b)),
    }
}

#[property(cases = 128, seed = 0x1001)]
fn constrained_wrappers_hold_invariants(
    ne: NonEmpty<u8>,
    nes: NonEmptyString,
    r_sym: InRange<-10, 10>,
    r_pos: InRange<5, 20>,
    r_neg: InRange<-20, -5>,
    ru: InRangeU<10, 50>,
    nzu: NonZeroU32,
    nzi: NonZeroI16,
    ff32: FiniteF32,
    ff64: FiniteF64,
) {
    assert!(!ne.is_empty());
    assert!(!nes.is_empty());
    assert!((-10..=10).contains(&r_sym.get()));
    assert!((5..=20).contains(&r_pos.get()));
    assert!((-20..=-5).contains(&r_neg.get()));
    assert!((10..=50).contains(&ru.get()));
    assert_ne!(nzu.get(), 0);
    assert_ne!(nzi.get(), 0);
    assert!(ff32.get().is_finite());
    assert!(ff64.get().is_finite());
}

#[test]
fn wrappers_preserve_invariants_when_shrinking() {
    let ne_fail = check_property("ne_shrink", 64, 1, |v: NonEmpty<u8>| {
        assert!(v.len() <= 2);
    })
    .expect("must fail");
    assert!(!ne_fail.minimal.is_empty());
    assert_eq!(ne_fail.minimal.len(), 3);
    for cand in ne_fail.minimal.shrink_candidates() {
        assert!(!cand.is_empty(), "NonEmpty must never shrink to empty");
    }

    let nes_fail = check_property("nes_shrink", 64, 2, |_s: NonEmptyString| panic!("always"))
        .expect("must fail");
    assert_eq!(nes_fail.minimal.as_str(), "\0");

    let r_pos = check_property("in_range_pos", 64, 3, |v: InRange<5, 20>| {
        assert!(v.get() < 12);
    })
    .expect("must fail");
    assert_eq!(r_pos.minimal.get(), 12);
    for cand in r_pos.minimal.shrink_candidates() {
        assert!((5..=20).contains(&cand.get()));
    }

    let r_neg = check_property("in_range_neg", 64, 4, |v: InRange<-20, -5>| {
        assert!(v.get() > -12);
    })
    .expect("must fail");
    assert_eq!(r_neg.minimal.get(), -12);
    for cand in r_neg.minimal.shrink_candidates() {
        assert!((-20..=-5).contains(&cand.get()));
    }

    let ru = check_property("in_range_u", 64, 5, |v: InRangeU<10, 50>| {
        assert!(v.get() < 25);
    })
    .expect("must fail");
    assert_eq!(ru.minimal.get(), 25);
    for cand in ru.minimal.shrink_candidates() {
        assert!((10..=50).contains(&cand.get()));
    }
}

#[test]
fn unicode_string_generates_multibyte_and_shrinks_safely() {
    let mut rng = Rng::seed_from_u64(0x55AA);
    let mut saw_multibyte = false;
    for _ in 0..128 {
        let s = UnicodeString::arbitrary(&mut rng);
        if s.len() > s.chars().count() {
            saw_multibyte = true;
            break;
        }
    }
    assert!(
        saw_multibyte,
        "UnicodeString should emit multi-byte UTF-8 chars"
    );

    let fail = check_property("unicode_shrink", 64, 7, |_s: UnicodeString| {
        panic!("always")
    })
    .expect("must fail");
    assert_eq!(fail.minimal.as_str(), "");
}

#[property(cases = 128, seed = 0x2002)]
fn new_stdlib_impls_work_in_property(
    arr: [u8; 4],
    boxed: Box<u16>,
    set: BTreeSet<u8>,
    map: BTreeMap<u8, bool>,
    fa: f32,
    fb: f64,
) {
    assert_eq!(arr.len(), 4);
    assert!(set.len() <= MAX_VEC_LEN);
    assert!(map.len() <= MAX_VEC_LEN);
    let _ = (boxed, fa, fb);
}

#[test]
fn float_shrinking_terminates_for_special_values() {
    for special in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0, 42.75] {
        let mut cur = special;
        for _ in 0..64 {
            let next = cur.shrink_candidates().into_iter().next();
            match next {
                Some(n) => cur = n,
                None => break,
            }
        }
        assert_eq!(cur.to_bits(), 0.0f64.to_bits());
    }
    for special in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0, -9.5] {
        let mut cur = special;
        for _ in 0..64 {
            let next = cur.shrink_candidates().into_iter().next();
            match next {
                Some(n) => cur = n,
                None => break,
            }
        }
        assert_eq!(cur.to_bits(), 0.0f32.to_bits());
    }
}

#[property(cases = 128, seed = 0x3003, max_len = 32, max_depth = 6)]
fn property_respects_custom_max_len_and_max_depth(items: Vec<u8>, text: String) {
    assert!(items.len() <= 32);
    assert!(text.len() <= 32);
}

#[test]
fn custom_max_len_actually_exceeds_default_caps() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let saw_big_vec = AtomicBool::new(false);
    let saw_big_str = AtomicBool::new(false);
    let cfg = veritest::PropertyConfig {
        cases: 128,
        seed: 0x3004,
        max_vec_len: 32,
        max_string_len: 32,
        max_depth: 6,
    };
    veritest::run_property_with_config("big_containers", cfg, |(v, s): (Vec<u8>, String)| {
        if v.len() > MAX_VEC_LEN {
            saw_big_vec.store(true, Ordering::Relaxed);
        }
        if s.len() > MAX_STRING_LEN {
            saw_big_str.store(true, Ordering::Relaxed);
        }
    });
    assert!(
        saw_big_vec.load(Ordering::Relaxed),
        "custom max_vec_len should exceed default MAX_VEC_LEN"
    );
    assert!(
        saw_big_str.load(Ordering::Relaxed),
        "custom max_string_len should exceed default MAX_STRING_LEN"
    );

    // Default run still respects MAX_VEC_LEN / MAX_STRING_LEN.
    assert!(
        check_property("default_caps", 128, 0x3004, |(v, s): (Vec<u8>, String)| {
            assert!(v.len() <= MAX_VEC_LEN);
            assert!(s.len() <= MAX_STRING_LEN);
        })
        .is_none()
    );
}

#[property(cases = 64, seed = 0x4004)]
fn generic_and_recursive_derives_work(
    pair: Pair<u8, bool>,
    sorted: Sorted<u8>,
    fixed: Fixed<u16, 3>,
    either: Either<i8, String>,
    expr: Expr,
    mode: Mode,
) {
    assert!(expr_depth(&expr) <= 4);
    assert_eq!(fixed.0.len(), 3);
    let _ = (pair, sorted, either, mode);
}

#[test]
fn enum_shrinks_to_leading_unit_variant() {
    let fail = check_property("mode_always_fail", 32, 0x4005, |_m: Mode| panic!("boom"))
        .expect("must fail");
    assert_eq!(fail.minimal, Mode::Idle);
}

#[test]
fn assume_filters_inputs_and_is_preserved_during_shrinking() {
    let fail = check_property("assume_ordered", 256, 0x5005, |(a, b): (u8, u8)| {
        assume!(a < b);
        assert!(b - a < 10);
    })
    .expect("must find failing pair");
    let (a, b) = fail.minimal;
    assert!(a < b, "minimal witness must still satisfy assume!(a < b)");
    assert_eq!(b - a, 10);

    let exhausted = check_property("assume_impossible", 16, 0x5006, |_x: u8| {
        assume!(false);
    })
    .expect("impossible assumption must fail loudly");
    assert!(exhausted.message.contains("too many inputs rejected"));
}

#[test]
#[ignore = "manual subprocess fixture for VERITEST_CASES"]
fn manual_veritest_cases_fixture() {
    let count = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count_clone = std::sync::Arc::clone(&count);
    veritest::run_property("cases_env_probe", 5, 1, move |_x: u8| {
        count_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    println!(
        "EXECUTED_CASES={}",
        count.load(std::sync::atomic::Ordering::Relaxed)
    );
}

#[test]
fn veritest_cases_env_overrides_and_validates() {
    let exe = std::env::current_exe().expect("current test binary");
    let ok = std::process::Command::new(&exe)
        .env("VERITEST_CASES", "19")
        .args([
            "--ignored",
            "--exact",
            "manual_veritest_cases_fixture",
            "--nocapture",
        ])
        .output()
        .expect("run VERITEST_CASES subprocess");
    assert!(ok.status.success());
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(
        stdout.contains("EXECUTED_CASES=19"),
        "expected VERITEST_CASES=19 to override 5, got:\n{stdout}"
    );

    let bad = std::process::Command::new(&exe)
        .env("VERITEST_CASES", "0")
        .args([
            "--ignored",
            "--exact",
            "manual_veritest_cases_fixture",
            "--nocapture",
        ])
        .output()
        .expect("run invalid VERITEST_CASES subprocess");
    assert!(!bad.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&bad.stdout),
        String::from_utf8_lossy(&bad.stderr)
    );
    assert!(
        combined.contains("invalid VERITEST_CASES"),
        "expected clear error for VERITEST_CASES=0, got:\n{combined}"
    );
}
