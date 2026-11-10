// SPDX-License-Identifier: GPL-3.0-or-later
//! Float to integer conversion with seeded TPDF dither (SPEC-EXP-010 AC3, SPEC-EXP-002 AC1).

/// Fixed seed: repeated renders are byte-identical.
pub const DITHER_SEED: u64 = 0x5EED_D17E_0000_0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Dither {
    #[default]
    Tpdf,
    None,
}

struct Rng(u64);

impl Rng {
    /// xorshift64*, uniform in [0, 1).
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Quantise to signed `bits`-bit integers. TPDF dither is +-1 LSB (two uniform draws).
pub fn quantize(samples: &[f32], bits: u32, dither: Dither) -> Vec<i32> {
    let scale = f64::from(1u32 << (bits - 1));
    let mut rng = Rng(DITHER_SEED);
    samples
        .iter()
        .map(|&x| {
            let d = if dither == Dither::Tpdf {
                rng.next() - rng.next()
            } else {
                0.0
            };
            (f64::from(x) * scale + d)
                .round()
                .clamp(-scale, scale - 1.0) as i32
        })
        .collect()
}
