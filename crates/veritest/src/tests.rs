use crate::arbitrary::Arbitrary;
use crate::rng::{parse_seed, Rng};

fn sequence(seed: u64) -> Vec<u64> {
    let mut rng = Rng::seed_from_u64(seed);
    (0..16).map(|_| rng.next_u64()).collect()
}

#[test]
fn same_seed_identical_sequence() {
    assert_eq!(sequence(0x1234), sequence(0x1234));
    assert_eq!(sequence(0), sequence(0));
}

#[test]
fn different_seeds_differ() {
    assert_ne!(sequence(1), sequence(2));
    assert_ne!(sequence(0xDEAD_BEEF), sequence(0xDEAD_BEEE));
}

#[test]
fn parse_seed_accepts_hex_and_decimal() {
    assert_eq!(parse_seed("42"), Some(42));
    assert_eq!(parse_seed("0x2A"), Some(42));
    assert_eq!(parse_seed("0X2a"), Some(42));
    assert_eq!(parse_seed("1_000"), Some(1000));
    assert_eq!(parse_seed("nope"), None);
}

#[test]
fn integer_boundary_bias_is_reachable() {
    let mut seen = std::collections::BTreeSet::new();
    let mut rng = Rng::seed_from_u64(0xABCD);
    for _ in 0..512 {
        seen.insert(i16::arbitrary(&mut rng));
    }
    for boundary in [0i16, 1, i16::MIN, i16::MAX] {
        assert!(
            seen.contains(&boundary),
            "boundary value {boundary} was never generated"
        );
    }
}

#[test]
fn shrink_u8_converges_to_threshold() {
    let mut current = 250u8;
    loop {
        let next = current
            .shrink_candidates()
            .into_iter()
            .find(|cand| *cand >= 100);
        match next {
            Some(cand) => current = cand,
            None => break,
        }
    }
    assert_eq!(current, 100);
}
