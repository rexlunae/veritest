//! Structural generators and shrinkers with boundary bias and constrained
//! wrapper types.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::num::{
    NonZeroI128, NonZeroI16, NonZeroI32, NonZeroI64, NonZeroI8, NonZeroIsize, NonZeroU128,
    NonZeroU16, NonZeroU32, NonZeroU64, NonZeroU8, NonZeroUsize,
};
use std::ops::Deref;

use crate::rng::Rng;

/// Default upper bound for generated `Vec`, `BTreeSet`, and `BTreeMap` lengths.
pub const MAX_VEC_LEN: usize = 8;
/// Default upper bound for generated `String` lengths.
pub const MAX_STRING_LEN: usize = 16;
/// Default maximum recursion depth for structural generation.
pub const MAX_DEPTH: usize = 4;

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _-";
/// Simple ordered characters used as shrink targets. All are sorted by
/// codepoint so candidate generation can filter for strict decrease.
const SIMPLE_CHARS: [char; 4] = ['\0', ' ', '0', 'a'];
/// Mixed multi-byte Unicode pool covering 2-byte, 3-byte, and 4-byte UTF-8.
const UNICODE_POOL: &[char] = &[
    'a', 'z', '0', ' ', '\n', '\t', 'é', 'ñ', 'Ω', 'Ж', '€', '中', '✓', 'λ', '😀', '🚀', '🏴', '🦀',
];

/// Active size and recursion bounds for structural generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenConfig {
    pub max_vec_len: usize,
    pub max_string_len: usize,
    pub max_depth: usize,
}

impl Default for GenConfig {
    fn default() -> Self {
        Self {
            max_vec_len: MAX_VEC_LEN,
            max_string_len: MAX_STRING_LEN,
            max_depth: MAX_DEPTH,
        }
    }
}

thread_local! {
    static ACTIVE_GEN_CONFIG: Cell<GenConfig> = const {
        Cell::new(GenConfig {
            max_vec_len: MAX_VEC_LEN,
            max_string_len: MAX_STRING_LEN,
            max_depth: MAX_DEPTH,
        })
    };
}

struct GenConfigGuard(GenConfig);

impl Drop for GenConfigGuard {
    fn drop(&mut self) {
        ACTIVE_GEN_CONFIG.with(|slot| slot.set(self.0));
    }
}

pub(crate) fn with_gen_config<R>(config: GenConfig, f: impl FnOnce() -> R) -> R {
    let prev = ACTIVE_GEN_CONFIG.with(|slot| slot.replace(config));
    let _guard = GenConfigGuard(prev);
    f()
}

pub(crate) fn active_max_vec_len() -> usize {
    ACTIVE_GEN_CONFIG.with(|slot| slot.get().max_vec_len)
}

pub(crate) fn active_max_string_len() -> usize {
    ACTIVE_GEN_CONFIG.with(|slot| slot.get().max_string_len)
}

pub(crate) fn active_max_depth() -> usize {
    ACTIVE_GEN_CONFIG.with(|slot| slot.get().max_depth)
}

/// A type that can be structurally generated and shrunk.
pub trait Arbitrary: Sized + Clone + std::fmt::Debug {
    /// Generates one deterministic value from `rng`, treating `depth` as the
    /// remaining nesting budget. Composites must decrement `depth` for nested
    /// values and produce a base value when `depth == 0`.
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self;

    /// Generates one deterministic value from `rng` within the active depth
    /// bound (`MAX_DEPTH` by default, configurable via `#[property(max_depth = ...)]`).
    fn arbitrary(rng: &mut Rng) -> Self {
        Self::arbitrary_at_depth(rng, active_max_depth())
    }

    /// Returns simpler candidate values ordered from simplest upward.
    ///
    /// Implementations must be well-founded: every candidate must be strictly
    /// smaller than `self` under a fixed total order so shrinking terminates.
    fn shrink_candidates(&self) -> Vec<Self> {
        Vec::new()
    }
}

fn pick_len(rng: &mut Rng, max_len: usize) -> usize {
    if max_len == 0 {
        return 0;
    }
    match rng.below(8) {
        0 => 0,
        1 => 1,
        2 => max_len,
        _ => rng.below(max_len as u64 + 1) as usize,
    }
}

fn pick_non_empty_len(rng: &mut Rng, max_len: usize) -> usize {
    let hi = max_len.max(1);
    if hi == 1 {
        return 1;
    }
    match rng.below(8) {
        0 | 1 => 1,
        2 => hi,
        _ => 1 + rng.below(hi as u64) as usize,
    }
}

fn shrink_string_candidates(s: &str, min_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    if min_chars == 0 && !chars.is_empty() {
        out.push(String::new());
    }
    if chars.len() > min_chars {
        for i in 0..chars.len() {
            let cand: String = chars
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, c)| *c)
                .collect();
            if cand != s && !out.contains(&cand) {
                out.push(cand);
            }
        }
    }
    for (i, original) in chars.iter().enumerate() {
        for replacement in SIMPLE_CHARS {
            if replacement >= *original {
                continue;
            }
            let mut cand: String = chars.iter().collect();
            if let Some((byte_idx, _)) = cand.char_indices().nth(i) {
                let end = byte_idx + original.len_utf8();
                cand.replace_range(byte_idx..end, &replacement.to_string());
                if cand != s && !out.contains(&cand) {
                    out.push(cand);
                }
            }
        }
    }
    out
}

impl Arbitrary for () {
    fn arbitrary_at_depth(_rng: &mut Rng, _depth: usize) -> Self {}

    fn shrink_candidates(&self) -> Vec<Self> {
        Vec::new()
    }
}

impl Arbitrary for bool {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        rng.below(2) == 1
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        if *self {
            vec![false]
        } else {
            Vec::new()
        }
    }
}

impl Arbitrary for char {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        if rng.below(8) == 0 {
            return b"azAZ09 "
                .get(rng.below(7) as usize)
                .copied()
                .unwrap_or(b'a') as char;
        }
        let idx = rng.below(ALPHABET.len() as u64) as usize;
        ALPHABET[idx] as char
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        SIMPLE_CHARS
            .iter()
            .copied()
            .filter(|candidate| candidate < self)
            .collect()
    }
}

macro_rules! impl_unsigned_arbitrary {
    ($($t:ty),* $(,)?) => { $(
        impl Arbitrary for $t {
            fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
                match rng.below(8) {
                    0 => 0,
                    1 => 1,
                    2 => <$t>::MIN,
                    3 => <$t>::MAX,
                    _ => rng.next_u128() as $t,
                }
            }

            fn shrink_candidates(&self) -> Vec<Self> {
                let v = *self;
                let mut out: Vec<$t> = Vec::new();
                if v != 0 {
                    out.push(0);
                }
                if v > 1 {
                    out.push(1);
                }
                let half = v / 2;
                if half != 0 && half != 1 && half != v && !out.contains(&half) {
                    out.push(half);
                }
                if v > 1 {
                    let mut step: $t = 1;
                    while step <= (v - 1) / 2 {
                        step <<= 1;
                    }
                    while step > 0 {
                        let cand = v - step;
                        if cand != 0 && cand != 1 && !out.contains(&cand) {
                            out.push(cand);
                        }
                        step >>= 1;
                    }
                }
                out
            }
        }
    )* };
}

macro_rules! impl_signed_arbitrary {
    ($($signed:ty => $unsigned:ty),* $(,)?) => { $(
        impl Arbitrary for $signed {
            fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
                match rng.below(8) {
                    0 => 0,
                    1 => 1,
                    2 => <$signed>::MIN,
                    3 => <$signed>::MAX,
                    _ => rng.next_u128() as $signed,
                }
            }

            fn shrink_candidates(&self) -> Vec<Self> {
                let v = *self;
                if v == 0 {
                    return Vec::new();
                }
                let magnitude: $unsigned = if v > 0 {
                    v as $unsigned
                } else {
                    v.wrapping_neg() as $unsigned
                };
                let mut out: Vec<$signed> = Vec::new();
                for cand in <$unsigned as Arbitrary>::shrink_candidates(&magnitude) {
                    let signed = if v > 0 {
                        cand as $signed
                    } else {
                        -(cand as $signed)
                    };
                    if !out.contains(&signed) {
                        out.push(signed);
                    }
                }
                out
            }
        }
    )* };
}

impl_unsigned_arbitrary!(u8, u16, u32, u64, u128, usize);
impl_signed_arbitrary!(
    i8 => u8,
    i16 => u16,
    i32 => u32,
    i64 => u64,
    i128 => u128,
    isize => usize,
);

macro_rules! impl_nonzero_unsigned_arbitrary {
    ($($nz:ty => $u:ty),* $(,)?) => { $(
        impl Arbitrary for $nz {
            fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
                let v = match rng.below(6) {
                    0 => 1,
                    1 => <$u>::MAX,
                    _ => {
                        let raw = rng.next_u128() as $u;
                        if raw == 0 { 1 } else { raw }
                    }
                };
                <$nz>::new(v).expect("value is nonzero")
            }

            fn shrink_candidates(&self) -> Vec<Self> {
                self.get()
                    .shrink_candidates()
                    .into_iter()
                    .filter_map(<$nz>::new)
                    .collect()
            }
        }
    )* };
}

macro_rules! impl_nonzero_signed_arbitrary {
    ($($nz:ty => $s:ty),* $(,)?) => { $(
        impl Arbitrary for $nz {
            fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
                let v = match rng.below(6) {
                    0 => 1,
                    1 => -1,
                    2 => <$s>::MIN,
                    3 => <$s>::MAX,
                    _ => {
                        let raw = rng.next_u128() as $s;
                        if raw == 0 { 1 } else { raw }
                    }
                };
                <$nz>::new(v).expect("value is nonzero")
            }

            fn shrink_candidates(&self) -> Vec<Self> {
                self.get()
                    .shrink_candidates()
                    .into_iter()
                    .filter_map(<$nz>::new)
                    .collect()
            }
        }
    )* };
}

impl_nonzero_unsigned_arbitrary!(
    NonZeroU8 => u8,
    NonZeroU16 => u16,
    NonZeroU32 => u32,
    NonZeroU64 => u64,
    NonZeroU128 => u128,
    NonZeroUsize => usize,
);

impl_nonzero_signed_arbitrary!(
    NonZeroI8 => i8,
    NonZeroI16 => i16,
    NonZeroI32 => i32,
    NonZeroI64 => i64,
    NonZeroI128 => i128,
    NonZeroIsize => isize,
);

impl Arbitrary for f32 {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        match rng.below(16) {
            0 => 0.0,
            1 => -0.0,
            2 => 1.0,
            3 => -1.0,
            4 => f32::MIN,
            5 => f32::MAX,
            6 => f32::EPSILON,
            7 => f32::INFINITY,
            8 => f32::NEG_INFINITY,
            9 => f32::NAN,
            _ => {
                let bits = rng.next_u64() as u32;
                let v = f32::from_bits(bits);
                if v.is_finite() {
                    v
                } else {
                    (bits as i32) as f32 * 0.25
                }
            }
        }
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let v = *self;
        if v.is_nan() {
            return vec![0.0];
        }
        if v.is_infinite() {
            return vec![0.0, if v.is_sign_positive() { 1.0 } else { -1.0 }];
        }
        if v.to_bits() == 0.0f32.to_bits() {
            return Vec::new();
        }
        if v.to_bits() == (-0.0f32).to_bits() {
            return vec![0.0];
        }
        let abs = v.abs();
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for cand in [0.0, v.signum(), v.trunc(), v * 0.5] {
            let bits = cand.to_bits();
            if cand.is_finite() && cand.abs() < abs && !seen.contains(&bits) {
                seen.push(bits);
                out.push(cand);
            }
        }
        out
    }
}

impl Arbitrary for f64 {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        match rng.below(16) {
            0 => 0.0,
            1 => -0.0,
            2 => 1.0,
            3 => -1.0,
            4 => f64::MIN,
            5 => f64::MAX,
            6 => f64::EPSILON,
            7 => f64::INFINITY,
            8 => f64::NEG_INFINITY,
            9 => f64::NAN,
            _ => {
                let bits = rng.next_u64();
                let v = f64::from_bits(bits);
                if v.is_finite() {
                    v
                } else {
                    (bits as i64) as f64 * 0.25
                }
            }
        }
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let v = *self;
        if v.is_nan() {
            return vec![0.0];
        }
        if v.is_infinite() {
            return vec![0.0, if v.is_sign_positive() { 1.0 } else { -1.0 }];
        }
        if v.to_bits() == 0.0f64.to_bits() {
            return Vec::new();
        }
        if v.to_bits() == (-0.0f64).to_bits() {
            return vec![0.0];
        }
        let abs = v.abs();
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for cand in [0.0, v.signum(), v.trunc(), v * 0.5] {
            let bits = cand.to_bits();
            if cand.is_finite() && cand.abs() < abs && !seen.contains(&bits) {
                seen.push(bits);
                out.push(cand);
            }
        }
        out
    }
}

impl<T: Arbitrary> Arbitrary for Box<T> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        Box::new(T::arbitrary_at_depth(rng, depth.saturating_sub(1)))
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        (**self)
            .shrink_candidates()
            .into_iter()
            .map(Box::new)
            .collect()
    }
}

impl<T: Arbitrary, const N: usize> Arbitrary for [T; N] {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        let inner_depth = depth.saturating_sub(1);
        std::array::from_fn(|_| T::arbitrary_at_depth(rng, inner_depth))
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let mut out = Vec::new();
        for i in 0..N {
            for replacement in self[i].shrink_candidates() {
                let mut cand = self.clone();
                cand[i] = replacement;
                out.push(cand);
            }
        }
        out
    }
}

impl<T: Arbitrary> Arbitrary for Option<T> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        if depth == 0 || rng.below(4) == 0 {
            None
        } else {
            Some(<T as Arbitrary>::arbitrary_at_depth(rng, depth - 1))
        }
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        match self {
            None => Vec::new(),
            Some(value) => {
                let mut out = vec![None];
                for cand in <T as Arbitrary>::shrink_candidates(value) {
                    out.push(Some(cand));
                }
                out
            }
        }
    }
}

impl<T: Arbitrary, E: Arbitrary> Arbitrary for Result<T, E> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        if depth == 0 {
            return Ok(<T as Arbitrary>::arbitrary_at_depth(rng, 0));
        }
        if rng.below(2) == 0 {
            Ok(<T as Arbitrary>::arbitrary_at_depth(rng, depth - 1))
        } else {
            Err(<E as Arbitrary>::arbitrary_at_depth(rng, depth - 1))
        }
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        match self {
            Ok(value) => <T as Arbitrary>::shrink_candidates(value)
                .into_iter()
                .map(Ok)
                .collect(),
            Err(value) => <E as Arbitrary>::shrink_candidates(value)
                .into_iter()
                .map(Err)
                .collect(),
        }
    }
}

impl<T: Arbitrary> Arbitrary for Vec<T> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        if depth == 0 {
            return Vec::new();
        }
        let len = pick_len(rng, active_max_vec_len());
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(<T as Arbitrary>::arbitrary_at_depth(rng, depth - 1));
        }
        out
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if !self.is_empty() {
            out.push(Vec::new());
        }
        for i in 0..self.len() {
            let mut cand = self.clone();
            cand.remove(i);
            out.push(cand);
        }
        for i in 0..self.len() {
            for replacement in <T as Arbitrary>::shrink_candidates(&self[i]) {
                let mut cand = self.clone();
                cand[i] = replacement;
                out.push(cand);
            }
        }
        out
    }
}

impl<T: Arbitrary + Ord> Arbitrary for BTreeSet<T> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        if depth == 0 {
            return BTreeSet::new();
        }
        let target = pick_len(rng, active_max_vec_len());
        let mut out = BTreeSet::new();
        for _ in 0..target {
            out.insert(T::arbitrary_at_depth(rng, depth - 1));
        }
        out
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if !self.is_empty() {
            out.push(BTreeSet::new());
        }
        let items: Vec<T> = self.iter().cloned().collect();
        for item in &items {
            let mut cand = self.clone();
            cand.remove(item);
            out.push(cand);
        }
        for item in &items {
            for replacement in item.shrink_candidates() {
                if replacement < *item && !self.contains(&replacement) {
                    let mut cand = self.clone();
                    cand.remove(item);
                    cand.insert(replacement);
                    out.push(cand);
                }
            }
        }
        out
    }
}

impl<K: Arbitrary + Ord, V: Arbitrary> Arbitrary for BTreeMap<K, V> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        if depth == 0 {
            return BTreeMap::new();
        }
        let target = pick_len(rng, active_max_vec_len());
        let mut out = BTreeMap::new();
        for _ in 0..target {
            let k = K::arbitrary_at_depth(rng, depth - 1);
            let v = V::arbitrary_at_depth(rng, depth - 1);
            out.insert(k, v);
        }
        out
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if !self.is_empty() {
            out.push(BTreeMap::new());
        }
        let keys: Vec<K> = self.keys().cloned().collect();
        for key in &keys {
            let mut cand = self.clone();
            cand.remove(key);
            out.push(cand);
        }
        for (key, value) in self {
            for replacement in value.shrink_candidates() {
                let mut cand = self.clone();
                cand.insert(key.clone(), replacement);
                out.push(cand);
            }
        }
        out
    }
}

impl Arbitrary for String {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let len = pick_len(rng, active_max_string_len());
        let mut out = String::with_capacity(len);
        for _ in 0..len {
            let idx = rng.below(ALPHABET.len() as u64) as usize;
            out.push(ALPHABET[idx] as char);
        }
        out
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        shrink_string_candidates(self, 0)
    }
}

/// A non-empty `Vec<T>` whose generation and shrinking always preserve
/// `len() >= 1`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NonEmpty<T>(pub Vec<T>);

impl<T> NonEmpty<T> {
    /// Returns the inner vector.
    pub fn into_inner(self) -> Vec<T> {
        self.0
    }

    /// Borrows the inner elements as a slice.
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }
}

impl<T> Deref for NonEmpty<T> {
    type Target = [T];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: Arbitrary> Arbitrary for NonEmpty<T> {
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
        let inner_depth = depth.saturating_sub(1);
        let len = if depth == 0 {
            1
        } else {
            pick_non_empty_len(rng, active_max_vec_len())
        };
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(T::arbitrary_at_depth(rng, inner_depth));
        }
        Self(out)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if self.0.len() > 1 {
            for i in 0..self.0.len() {
                let mut cand = self.0.clone();
                cand.remove(i);
                out.push(Self(cand));
            }
        }
        for i in 0..self.0.len() {
            for replacement in self.0[i].shrink_candidates() {
                let mut cand = self.0.clone();
                cand[i] = replacement;
                out.push(Self(cand));
            }
        }
        out
    }
}

/// A non-empty `String` whose generation and shrinking always preserve
/// `!is_empty()`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NonEmptyString(pub String);

impl NonEmptyString {
    /// Returns the inner string.
    pub fn into_inner(self) -> String {
        self.0
    }

    /// Borrows the inner string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for NonEmptyString {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Arbitrary for NonEmptyString {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let len = pick_non_empty_len(rng, active_max_string_len());
        let mut out = String::with_capacity(len);
        for _ in 0..len {
            let idx = rng.below(ALPHABET.len() as u64) as usize;
            out.push(ALPHABET[idx] as char);
        }
        Self(out)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        shrink_string_candidates(&self.0, 1)
            .into_iter()
            .map(Self)
            .collect()
    }
}

/// A `String` mixing ASCII with 2-byte, 3-byte, and 4-byte UTF-8 characters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnicodeString(pub String);

impl UnicodeString {
    /// Returns the inner string.
    pub fn into_inner(self) -> String {
        self.0
    }

    /// Borrows the inner string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for UnicodeString {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Arbitrary for UnicodeString {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let len = pick_len(rng, active_max_string_len());
        let mut out = String::with_capacity(len * 2);
        for _ in 0..len {
            if rng.below(2) == 0 {
                let idx = rng.below(UNICODE_POOL.len() as u64) as usize;
                out.push(UNICODE_POOL[idx]);
            } else {
                let idx = rng.below(ALPHABET.len() as u64) as usize;
                out.push(ALPHABET[idx] as char);
            }
        }
        Self(out)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        shrink_string_candidates(&self.0, 0)
            .into_iter()
            .map(Self)
            .collect()
    }
}

fn sample_u128_inclusive(rng: &mut Rng, span: u128) -> u128 {
    if span == 0 {
        0
    } else if span < u64::MAX as u128 {
        u128::from(rng.below(span as u64 + 1))
    } else if span == u128::MAX {
        rng.next_u128()
    } else {
        let bound = span + 1;
        let zone = u128::MAX - (u128::MAX % bound);
        loop {
            let v = rng.next_u128();
            if v < zone || zone == u128::MAX {
                return v % bound;
            }
        }
    }
}

/// Signed `i64` constrained to the inclusive range `MIN..=MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InRange<const MIN: i64, const MAX: i64>(i64);

impl<const MIN: i64, const MAX: i64> InRange<MIN, MAX> {
    /// Returns the wrapped value, guaranteed to lie in `MIN..=MAX`.
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl<const MIN: i64, const MAX: i64> Arbitrary for InRange<MIN, MAX> {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        const {
            assert!(MIN <= MAX, "InRange requires MIN <= MAX");
        }
        if MIN == MAX {
            return Self(MIN);
        }
        let span = (i128::from(MAX) - i128::from(MIN)) as u128;
        let v = match rng.below(8) {
            0 => MIN,
            1 => MAX,
            2 if MIN <= 0 && MAX >= 0 => 0,
            3 => MIN.saturating_add(1).min(MAX),
            4 => MAX.saturating_sub(1).max(MIN),
            _ => {
                let offset = sample_u128_inclusive(rng, span);
                (i128::from(MIN) + offset as i128) as i64
            }
        };
        Self(v)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        const {
            assert!(MIN <= MAX, "InRange requires MIN <= MAX");
        }
        let v = self.0;
        let anchor = if MIN <= 0 && MAX >= 0 {
            0
        } else if MIN > 0 {
            MIN
        } else {
            MAX
        };
        if v == anchor {
            return Vec::new();
        }
        let dist = (i128::from(v) - i128::from(anchor)).unsigned_abs();
        let mut out = Vec::new();
        let push_if_closer = |cand: i64, out: &mut Vec<Self>| {
            if cand >= MIN && cand <= MAX {
                let cdist = (i128::from(cand) - i128::from(anchor)).unsigned_abs();
                if cdist < dist && !out.contains(&Self(cand)) {
                    out.push(Self(cand));
                }
            }
        };
        push_if_closer(anchor, &mut out);
        let dir: i128 = if v > anchor { 1 } else { -1 };
        let half = (i128::from(anchor) + dir * (dist / 2) as i128) as i64;
        push_if_closer(half, &mut out);
        let step_one = (i128::from(v) - dir) as i64;
        push_if_closer(step_one, &mut out);
        out
    }
}

/// Unsigned `u64` constrained to the inclusive range `MIN..=MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InRangeU<const MIN: u64, const MAX: u64>(u64);

impl<const MIN: u64, const MAX: u64> InRangeU<MIN, MAX> {
    /// Returns the wrapped value, guaranteed to lie in `MIN..=MAX`.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl<const MIN: u64, const MAX: u64> Arbitrary for InRangeU<MIN, MAX> {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        const {
            assert!(MIN <= MAX, "InRangeU requires MIN <= MAX");
        }
        if MIN == MAX {
            return Self(MIN);
        }
        let span = u128::from(MAX) - u128::from(MIN);
        let v = match rng.below(8) {
            0 => MIN,
            1 => MAX,
            2 => MIN.saturating_add(1).min(MAX),
            3 => MAX.saturating_sub(1).max(MIN),
            _ => {
                let offset = sample_u128_inclusive(rng, span);
                (u128::from(MIN) + offset) as u64
            }
        };
        Self(v)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        const {
            assert!(MIN <= MAX, "InRangeU requires MIN <= MAX");
        }
        let v = self.0;
        if v <= MIN {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cand in (v - MIN).shrink_candidates() {
            let shifted = MIN + cand;
            if shifted >= MIN && shifted < v && !out.contains(&Self(shifted)) {
                out.push(Self(shifted));
            }
        }
        out
    }
}

/// Finite `f32` wrapper (never generates `NaN` or infinities).
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct FiniteF32(pub f32);

impl FiniteF32 {
    /// Returns the wrapped finite value.
    pub const fn get(self) -> f32 {
        self.0
    }
}

impl Arbitrary for FiniteF32 {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let v = match rng.below(12) {
            0 => 0.0,
            1 => -0.0,
            2 => 1.0,
            3 => -1.0,
            4 => f32::MIN,
            5 => f32::MAX,
            6 => f32::EPSILON,
            _ => {
                let bits = rng.next_u64() as u32;
                let cand = f32::from_bits(bits);
                if cand.is_finite() {
                    cand
                } else {
                    (bits as i32) as f32 * 0.25
                }
            }
        };
        Self(v)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        self.0.shrink_candidates().into_iter().map(Self).collect()
    }
}

/// Finite `f64` wrapper (never generates `NaN` or infinities).
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct FiniteF64(pub f64);

impl FiniteF64 {
    /// Returns the wrapped finite value.
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl Arbitrary for FiniteF64 {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let v = match rng.below(12) {
            0 => 0.0,
            1 => -0.0,
            2 => 1.0,
            3 => -1.0,
            4 => f64::MIN,
            5 => f64::MAX,
            6 => f64::EPSILON,
            _ => {
                let bits = rng.next_u64();
                let cand = f64::from_bits(bits);
                if cand.is_finite() {
                    cand
                } else {
                    (bits as i64) as f64 * 0.25
                }
            }
        };
        Self(v)
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        self.0.shrink_candidates().into_iter().map(Self).collect()
    }
}

macro_rules! impl_arbitrary_tuple {
    ($($T:ident => $f:ident),+ $(,)?) => {
        impl<$($T: Arbitrary),+> Arbitrary for ($($T,)+) {
            fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self {
                let depth = depth.saturating_sub(1);
                ($(<$T as Arbitrary>::arbitrary_at_depth(rng, depth),)+)
            }

            fn shrink_candidates(&self) -> Vec<Self> {
                let mut out: Vec<Self> = Vec::new();
                let ($($f,)+) = self.clone();
                impl_arbitrary_tuple!(@each out; []; [$($f),+]);
                out
            }
        }
    };
    (@each $out:ident; [$($done:ident),*]; [$head:ident $(, $tail:ident)*]) => {
        for cand in $head.shrink_candidates() {
            $out.push(($($done.clone(),)* cand $(, $tail.clone())*,));
        }
        impl_arbitrary_tuple!(@each $out; [$($done,)* $head]; [$($tail),*]);
    };
    (@each $out:ident; [$($done:ident),*]; []) => {};
}

impl_arbitrary_tuple!(A => a);
impl_arbitrary_tuple!(A => a, B => b);
impl_arbitrary_tuple!(A => a, B => b, C => c);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g, H => h);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g, H => h, I => i);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g, H => h, I => i, J => j);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g, H => h, I => i, J => j, K => k);
impl_arbitrary_tuple!(A => a, B => b, C => c, D => d, E => e, F => f, G => g, H => h, I => i, J => j, K => k, L => l);
