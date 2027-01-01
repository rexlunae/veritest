//! Structural generators and shrinkers with boundary bias.

use crate::rng::Rng;

/// Upper bound for generated `Vec` lengths.
pub const MAX_VEC_LEN: usize = 8;
/// Upper bound for generated `String` lengths.
pub const MAX_STRING_LEN: usize = 16;
/// Default maximum recursion depth for structural generation.
pub const MAX_DEPTH: usize = 4;

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _-";
/// Simple ordered characters used as shrink targets. All are sorted by
/// codepoint so candidate generation can filter for strict decrease.
const SIMPLE_CHARS: [char; 4] = ['\0', ' ', '0', 'a'];

/// A type that can be structurally generated and shrunk.
pub trait Arbitrary: Sized + Clone + std::fmt::Debug {
    /// Generates one deterministic value from `rng`, treating `depth` as the
    /// remaining nesting budget. Composites must decrement `depth` for nested
    /// values and produce a base value when `depth == 0`.
    fn arbitrary_at_depth(rng: &mut Rng, depth: usize) -> Self;

    /// Generates one deterministic value from `rng` within the default depth
    /// bound (`MAX_DEPTH`).
    fn arbitrary(rng: &mut Rng) -> Self {
        Self::arbitrary_at_depth(rng, MAX_DEPTH)
    }

    /// Returns simpler candidate values ordered from simplest upward.
    ///
    /// Implementations must be well-founded: every candidate must be strictly
    /// smaller than `self` under a fixed total order so shrinking terminates.
    fn shrink_candidates(&self) -> Vec<Self> {
        Vec::new()
    }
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
        // Strictly decreasing under codepoint order.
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
        let len = match rng.below(8) {
            0 => 0,
            1 => 1,
            2 => MAX_VEC_LEN,
            _ => rng.below(MAX_VEC_LEN as u64 + 1) as usize,
        };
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

impl Arbitrary for String {
    fn arbitrary_at_depth(rng: &mut Rng, _depth: usize) -> Self {
        let len = match rng.below(8) {
            0 => 0,
            1 => 1,
            2 => MAX_STRING_LEN,
            _ => rng.below(MAX_STRING_LEN as u64 + 1) as usize,
        };
        let mut out = String::with_capacity(len);
        for _ in 0..len {
            let idx = rng.below(ALPHABET.len() as u64) as usize;
            out.push(ALPHABET[idx] as char);
        }
        out
    }

    fn shrink_candidates(&self) -> Vec<Self> {
        // Well-founded under (length, then codepoint-lexicographic) order:
        // every candidate is strictly shorter or has a strictly smaller char
        // at its first differing position, so shrinking cannot cycle.
        let mut out = Vec::new();
        if !self.is_empty() {
            out.push(String::new());
        }
        let chars: Vec<char> = self.chars().collect();
        for i in 0..chars.len() {
            let cand: String = chars
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, c)| *c)
                .collect();
            if cand != *self && !out.contains(&cand) {
                out.push(cand);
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
                    if cand != *self && !out.contains(&cand) {
                        out.push(cand);
                    }
                }
            }
        }
        out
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
