//! `Math.*` as Node 24 computes it, so maths that feeds `floor` or rounding lands where 0.1.0's did.
//!
//! `log` and `log10` are ported from V8's `src/base/ieee754.cc`
//! (fdlibm, Copyright (C) 1993 Sun Microsystems, "Permission to use, copy, modify, and distribute this
//! software is freely granted, provided that this notice is preserved"; modifications Copyright 2016 the
//! V8 project authors, BSD-3-Clause). The `libm` crate follows newer FreeBSD kernels that round
//! differently. `pow` follows V8's `math::pow`.

/// `a * b + c` as clang compiles it inside one C expression: fused on arm64, where FP_CONTRACT is on by
/// default and Node builds V8 without `-ffp-contract=off`; rounded twice on x86-64, which has no FMA baseline.
#[inline(always)]
fn fma(a: f64, b: f64, c: f64) -> f64 {
    if cfg!(target_arch = "aarch64") {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

fn high_word(x: f64) -> i32 {
    (x.to_bits() >> 32) as u32 as i32
}

fn low_word(x: f64) -> u32 {
    x.to_bits() as u32
}

fn from_words(high: u32, low: u32) -> f64 {
    f64::from_bits(((high as u64) << 32) | low as u64)
}

fn with_high_word(x: f64, high: u32) -> f64 {
    from_words(high, low_word(x))
}

pub fn log(x: f64) -> f64 {
    const LN2_HI: f64 = f64::from_bits(0x3FE62E42FEE00000);
    const LN2_LO: f64 = f64::from_bits(0x3DEA39EF35793C76);
    const TWO54: f64 = f64::from_bits(0x4350000000000000);
    const LG1: f64 = f64::from_bits(0x3FE5555555555593);
    const LG2: f64 = f64::from_bits(0x3FD999999997FA04);
    const LG3: f64 = f64::from_bits(0x3FD2492494229359);
    const LG4: f64 = f64::from_bits(0x3FCC71C51D8E78AF);
    const LG5: f64 = f64::from_bits(0x3FC7466496CB03DE);
    const LG6: f64 = f64::from_bits(0x3FC39A09D078C69F);
    const LG7: f64 = f64::from_bits(0x3FC2F112DF3E5244);

    let mut x = x;
    let mut hx = high_word(x);
    let lx = low_word(x);
    let mut k = 0;
    if hx < 0x00100000 {
        if ((hx & 0x7FFFFFFF) as u32 | lx) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        k -= 54;
        x *= TWO54;
        hx = high_word(x);
    }
    if hx >= 0x7FF00000 {
        return x + x;
    }
    k += (hx >> 20) - 1023;
    hx &= 0x000FFFFF;
    let i = (hx + 0x95F64) & 0x100000;
    x = with_high_word(x, (hx | (i ^ 0x3FF00000)) as u32);
    k += i >> 20;
    let f = x - 1.0;
    if (0x000FFFFF & (2 + hx)) < 3 {
        if f == 0.0 {
            if k == 0 {
                return 0.0;
            }
            let dk = k as f64;
            return fma(dk, LN2_HI, dk * LN2_LO);
        }
        let r = f * f * fma(f64::from_bits(0xBFD5555555555555), f, 0.5);
        if k == 0 {
            return f - r;
        }
        let dk = k as f64;
        return fma(dk, LN2_HI, -(fma(-dk, LN2_LO, r) - f));
    }
    let s = f / (2.0 + f);
    let dk = k as f64;
    let z = s * s;
    let mut i = hx - 0x6147A;
    let w = z * z;
    let j = 0x6B851 - hx;
    let t1 = w * fma(w, fma(w, LG6, LG4), LG2);
    let t2 = z * fma(w, fma(w, fma(w, LG7, LG5), LG3), LG1);
    i |= j;
    let r = t2 + t1;
    if i > 0 {
        let hfsq = 0.5 * f * f;
        if k == 0 {
            f - fma(-s, hfsq + r, hfsq)
        } else {
            fma(dk, LN2_HI, -((hfsq - fma(s, hfsq + r, dk * LN2_LO)) - f))
        }
    } else if k == 0 {
        fma(-s, f - r, f)
    } else {
        fma(dk, LN2_HI, -(fma(s, f - r, -(dk * LN2_LO)) - f))
    }
}

pub fn log10(x: f64) -> f64 {
    const TWO54: f64 = f64::from_bits(0x4350000000000000);
    const IVLN10: f64 = f64::from_bits(0x3FDBCB7B1526E50E);
    const LOG10_2HI: f64 = f64::from_bits(0x3FD34413509F6000);
    const LOG10_2LO: f64 = f64::from_bits(0x3D59FEF311F12B36);

    let mut x = x;
    let mut hx = high_word(x);
    let mut lx = low_word(x);
    let mut k = 0;
    if hx < 0x00100000 {
        if ((hx & 0x7FFFFFFF) as u32 | lx) == 0 {
            return f64::NEG_INFINITY;
        }
        if hx < 0 {
            return f64::NAN;
        }
        k -= 54;
        x *= TWO54;
        hx = high_word(x);
        lx = low_word(x);
    }
    if hx >= 0x7FF00000 {
        return x + x;
    }
    if hx == 0x3FF00000 && lx == 0 {
        return 0.0;
    }
    k += (hx >> 20) - 1023;
    let i = i32::from(k < 0);
    hx = (hx & 0x000FFFFF) | ((0x3FF - i) << 20);
    let y = (k + i) as f64;
    x = from_words(hx as u32, lx);
    let z = fma(y, LOG10_2LO, IVLN10 * log(x));
    fma(y, LOG10_2HI, z)
}

/// `Math.pow` and `**`: V8 calls the platform `pow` except where ECMAScript and its optimising compilers
/// decide the answer first.
pub fn pow(x: f64, y: f64) -> f64 {
    if y.is_nan() || (y.is_infinite() && (x == 1.0 || x == -1.0)) {
        return f64::NAN;
    }
    if y == 2.0 {
        return x * x;
    }
    if y == 0.5 {
        return if x.is_infinite() {
            f64::INFINITY
        } else {
            (x + 0.0).sqrt()
        };
    }
    x.powf(y)
}

#[cfg(test)]
mod tests {

    type Unary = fn(f64) -> f64;
    type Binary = fn(f64, f64) -> f64;

    #[test]
    fn special_values_match_node() {
        let unary: [(Unary, u64, u64); 6] = [
            (super::log, 0x3fe0000000000000, 0xbfe62e42fefa39ef),
            (super::log10, 0x408f400000000000, 0x4008000000000000),
            (super::log10, 0x000012688b70e62b, 0xc073600000000000),
            (super::log, 0x0000000000000001, 0xc0874385446d71c3),
            (super::log, 0xbff0000000000000, 0x7ff8000000000000),
            (super::log10, 0xbff0000000000000, 0x7ff8000000000000),
        ];
        for (function, input, want) in unary {
            let (got, want) = (function(f64::from_bits(input)), f64::from_bits(want));
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{input:x}: {got:e} vs {want:e}"
            );
        }
        let binary: [(Binary, u64, u64, u64); 7] = [
            (
                super::pow,
                0x3ff0000000000000,
                0x7ff8000000000000,
                0x7ff8000000000000,
            ),
            (
                super::pow,
                0xbff0000000000000,
                0x7ff0000000000000,
                0x7ff8000000000000,
            ),
            (
                super::pow,
                0x4000000000000000,
                0x3fe0000000000000,
                0x3ff6a09e667f3bcd,
            ),
            (
                super::pow,
                0xfff0000000000000,
                0x3fe0000000000000,
                0x7ff0000000000000,
            ),
            (
                super::pow,
                0x8000000000000000,
                0x3fe0000000000000,
                0x0000000000000000,
            ),
            (
                super::pow,
                0x4008000000000000,
                0x4000000000000000,
                0x4022000000000000,
            ),
            (
                super::pow,
                0x7ff8000000000000,
                0x0000000000000000,
                0x3ff0000000000000,
            ),
        ];
        for (function, a, b, want) in binary {
            let (got, want) = (
                function(f64::from_bits(a), f64::from_bits(b)),
                f64::from_bits(want),
            );
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{a:x} {b:x}: {got:e} vs {want:e}"
            );
        }
    }

    /// Recorded with Node on arm64 macOS, where V8's fdlibm is FMA-contracted and `pow` is Apple's
    /// libm; other systems' `pow` and x86-64 are unverified.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    mod golden {
        use super::{Binary, Unary};
        use crate::core::jsmath;
        use serde_json::Value;

        fn bits(hex: &Value) -> f64 {
            f64::from_bits(
                u64::from_str_radix(hex.as_str().expect("hex string"), 16).expect("hex bits"),
            )
        }

        #[test]
        fn jsmath_matches_node_bit_for_bit() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/jsmath.json");
            let golden: serde_json::Map<String, Value> =
                serde_json::from_str(&std::fs::read_to_string(path).expect("read jsmath.json"))
                    .expect("parse jsmath.json");
            let unary: [(&str, Unary); 2] = [("log", jsmath::log), ("log10", jsmath::log10)];
            let binary: [(&str, Binary); 2] = [("pow", jsmath::pow), ("**", jsmath::pow)];
            let mut mismatches = Vec::new();
            let mut checked = 0;
            for (name, function) in unary {
                for row in golden[name].as_array().expect("rows") {
                    let row = row.as_array().expect("row");
                    let (got, want) = (function(bits(&row[0])), bits(&row[1]));
                    checked += 1;
                    if got.to_bits() != want.to_bits() {
                        mismatches.push(format!(
                            "{name}({:e}) = {got:e}, node {want:e}",
                            bits(&row[0])
                        ));
                    }
                }
            }
            for (name, function) in binary {
                for row in golden[name].as_array().expect("rows") {
                    let row = row.as_array().expect("row");
                    let (a, b) = (bits(&row[0]), bits(&row[1]));
                    let (got, want) = (function(a, b), bits(&row[2]));
                    checked += 1;
                    if got.to_bits() != want.to_bits() {
                        mismatches.push(format!("{name}({a:e}, {b:e}) = {got:e}, node {want:e}"));
                    }
                }
            }
            assert_eq!(checked, 4 * 2000);
            let mut counts = std::collections::BTreeMap::new();
            for mismatch in &mismatches {
                *counts
                    .entry(&mismatch[..mismatch.find('(').unwrap_or(0)])
                    .or_insert(0) += 1;
            }
            assert!(
                mismatches.is_empty(),
                "mismatches per function {counts:?}, first:\n{}",
                mismatches[..mismatches.len().min(10)].join("\n")
            );
        }
    }
}
