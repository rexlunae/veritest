//! Deterministic seedable PRNG (SplitMix64). No OS entropy is ever used.

/// Deterministic SplitMix64 generator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Creates a generator from an explicit 64-bit seed.
    pub fn seed_from_u64(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Returns the next 64 pseudo-random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Returns the next 128 pseudo-random bits.
    pub fn next_u128(&mut self) -> u128 {
        let hi = u128::from(self.next_u64());
        let lo = u128::from(self.next_u64());
        (hi << 64) | lo
    }

    /// Returns a value in `0..bound` (or `0` when `bound <= 1`).
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound <= 1 {
            0
        } else {
            ((u128::from(self.next_u64()) * u128::from(bound)) >> 64) as u64
        }
    }
}

/// Parses a seed from decimal or `0x`-prefixed hex, allowing `_` separators.
pub fn parse_seed(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let cleaned = trimmed.replace('_', "");
    let parsed = if let Some(hex) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).ok()?
    } else {
        cleaned.parse::<u64>().ok()?
    };
    Some(parsed)
}

/// Resolves `VERITEST_SEED`, which overrides the attribute seed when set.
pub fn resolve_seed(attribute_seed: u64) -> u64 {
    match std::env::var("VERITEST_SEED") {
        Ok(raw) => parse_seed(&raw).unwrap_or_else(|| {
            panic!(
                "invalid VERITEST_SEED={raw:?}; expected a decimal or 0x-prefixed hexadecimal u64"
            )
        }),
        Err(_) => attribute_seed,
    }
}
