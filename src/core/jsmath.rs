//! `Math.*` as Node 24 computes it, so wallpaper maths that feeds `floor` or a hash lands on the same pixels.
//!
//! `sin`, `cos`, `tan`, `atan`, `atan2`, `exp`, `log` and `log10` are ported from V8's `src/base/ieee754.cc`
//! (fdlibm, Copyright (C) 1993 Sun Microsystems, "Permission to use, copy, modify, and distribute this
//! software is freely granted, provided that this notice is preserved"; modifications Copyright 2016 the
//! V8 project authors, BSD-3-Clause). The `libm` crate follows newer FreeBSD kernels that round
//! differently. `hypot` follows V8's `MathHypot` builtin and `pow` its `math::pow`.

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

fn with_low_word(x: f64, low: u32) -> f64 {
    from_words(high_word(x) as u32, low)
}

const TWO_OVER_PI: [i32; 66] = [
    0xA2F983, 0x6E4E44, 0x1529FC, 0x2757D1, 0xF534DD, 0xC0DB62, 0x95993C, 0x439041, 0xFE5163,
    0xABDEBB, 0xC561B7, 0x246E3A, 0x424DD2, 0xE00649, 0x2EEA09, 0xD1921C, 0xFE1DEB, 0x1CB129,
    0xA73EE8, 0x8235F5, 0x2EBB44, 0x84E99C, 0x7026B4, 0x5F7E41, 0x3991D6, 0x398353, 0x39F49C,
    0x845F8B, 0xBDF928, 0x3B1FF8, 0x97FFDE, 0x05980F, 0xEF2F11, 0x8B5A0A, 0x6D1F6D, 0x367ECF,
    0x27CB09, 0xB74F46, 0x3F669E, 0x5FEA2D, 0x7527BA, 0xC7EBE5, 0xF17B3D, 0x0739F7, 0x8A5292,
    0xEA6BFB, 0x5FB11F, 0x8D5D08, 0x560330, 0x46FC7B, 0x6BABF0, 0xCFBC20, 0x9AF436, 0x1DA9E3,
    0x91615E, 0xE61B08, 0x659985, 0x5F14A0, 0x68408D, 0xFFD880, 0x4D7327, 0x310606, 0x1556CA,
    0x73A8C9, 0x60E27B, 0xC08C6B,
];

const NPIO2_HW: [i32; 32] = [
    0x3FF921FB, 0x400921FB, 0x4012D97C, 0x401921FB, 0x401F6A7A, 0x4022D97C, 0x4025FDBB, 0x402921FB,
    0x402C463A, 0x402F6A7A, 0x4031475C, 0x4032D97C, 0x40346B9C, 0x4035FDBB, 0x40378FDB, 0x403921FB,
    0x403AB41B, 0x403C463A, 0x403DD85A, 0x403F6A7A, 0x40407E4C, 0x4041475C, 0x4042106C, 0x4042D97C,
    0x4043A28C, 0x40446B9C, 0x404534AC, 0x4045FDBB, 0x4046C6CB, 0x40478FDB, 0x404858EB, 0x404921FB,
];

const TWO24: f64 = 16_777_216.0;
const TWON24: f64 = f64::from_bits(0x3E70000000000000);

/// `x` reduced modulo pi/2: the quadrant and the remainder as a head and tail.
fn rem_pio2(x: f64) -> (i32, f64, f64) {
    const INVPIO2: f64 = f64::from_bits(0x3FE45F306DC9C883);
    const PIO2_1: f64 = f64::from_bits(0x3FF921FB54400000);
    const PIO2_1T: f64 = f64::from_bits(0x3DD0B4611A626331);
    const PIO2_2: f64 = f64::from_bits(0x3DD0B4611A600000);
    const PIO2_2T: f64 = f64::from_bits(0x3BA3198A2E037073);
    const PIO2_3: f64 = f64::from_bits(0x3BA3198A2E000000);
    const PIO2_3T: f64 = f64::from_bits(0x397B839A252049C1);

    let hx = high_word(x);
    let ix = hx & 0x7FFFFFFF;
    if ix <= 0x3FE921FB {
        return (0, x, 0.0);
    }
    if ix < 0x4002D97C {
        return if hx > 0 {
            let z = x - PIO2_1;
            if ix != 0x3FF921FB {
                let y0 = z - PIO2_1T;
                (1, y0, (z - y0) - PIO2_1T)
            } else {
                let z = z - PIO2_2;
                let y0 = z - PIO2_2T;
                (1, y0, (z - y0) - PIO2_2T)
            }
        } else {
            let z = x + PIO2_1;
            if ix != 0x3FF921FB {
                let y0 = z + PIO2_1T;
                (-1, y0, (z - y0) + PIO2_1T)
            } else {
                let z = z + PIO2_2;
                let y0 = z + PIO2_2T;
                (-1, y0, (z - y0) + PIO2_2T)
            }
        };
    }
    if ix <= 0x413921FB {
        let t = x.abs();
        let n = fma(t, INVPIO2, 0.5) as i32;
        let fn_ = n as f64;
        let mut r = fma(-fn_, PIO2_1, t);
        let mut w = fn_ * PIO2_1T;
        let mut y0 = r - w;
        if !(n < 32 && ix != NPIO2_HW[(n - 1) as usize]) {
            let j = ix >> 20;
            let mut i = j - ((high_word(y0) >> 20) & 0x7FF);
            if i > 16 {
                let t = r;
                w = fn_ * PIO2_2;
                r = t - w;
                w = fma(fn_, PIO2_2T, -((t - r) - w));
                y0 = r - w;
                i = j - ((high_word(y0) >> 20) & 0x7FF);
                if i > 49 {
                    let t = r;
                    w = fn_ * PIO2_3;
                    r = t - w;
                    w = fma(fn_, PIO2_3T, -((t - r) - w));
                    y0 = r - w;
                }
            }
        }
        let y1 = (r - y0) - w;
        return if hx < 0 { (-n, -y0, -y1) } else { (n, y0, y1) };
    }
    if ix >= 0x7FF00000 {
        let nan = f64::NAN;
        return (0, nan, nan);
    }
    let e0 = (ix >> 20) - 1046;
    let mut z = from_words((ix - ((e0 as u32) << 20) as i32) as u32, low_word(x));
    let mut tx = [0.0; 3];
    for slot in tx.iter_mut().take(2) {
        *slot = (z as i32) as f64;
        z = (z - *slot) * TWO24;
    }
    tx[2] = z;
    let mut nx = 3;
    while tx[nx - 1] == 0.0 {
        nx -= 1;
    }
    let (n, y0, y1) = kernel_rem_pio2(&tx[..nx], e0);
    if hx < 0 { (-n, -y0, -y1) } else { (n, y0, y1) }
}

/// fdlibm's `__kernel_rem_pio2` at precision 2 (53 bits), the only one `rem_pio2` asks for.
fn kernel_rem_pio2(x: &[f64], e0: i32) -> (i32, f64, f64) {
    const PIO2: [f64; 8] = [
        f64::from_bits(0x3FF921FB40000000),
        f64::from_bits(0x3E74442D00000000),
        f64::from_bits(0x3CF8469880000000),
        f64::from_bits(0x3B78CC5160000000),
        f64::from_bits(0x39F01B8380000000),
        f64::from_bits(0x387A252040000000),
        f64::from_bits(0x36E3822280000000),
        f64::from_bits(0x3569F31D00000000),
    ];
    let jk: i32 = 4;
    let jp = jk;
    let jx = x.len() as i32 - 1;
    let jv = ((e0 - 3) / 24).max(0);
    let mut q0 = e0 - 24 * (jv + 1);

    let mut iq = [0i32; 20];
    let mut f = [0.0f64; 20];
    let mut fq = [0.0f64; 20];
    let mut q = [0.0f64; 20];

    for (j, slot) in (jv - jx..).zip(f.iter_mut().take((jx + jk + 1) as usize)) {
        *slot = if j < 0 {
            0.0
        } else {
            TWO_OVER_PI[j as usize] as f64
        };
    }
    for i in 0..=jk {
        let mut fw = 0.0;
        for j in 0..=jx {
            fw = fma(x[j as usize], f[(jx + i - j) as usize], fw);
        }
        q[i as usize] = fw;
    }

    let mut jz = jk;
    let (n, ih) = loop {
        let mut z = q[jz as usize];
        let mut i = 0;
        let mut j = jz;
        while j > 0 {
            let fw = ((TWON24 * z) as i32) as f64;
            iq[i] = fma(-TWO24, fw, z) as i32;
            z = q[(j - 1) as usize] + fw;
            i += 1;
            j -= 1;
        }

        z = libm::scalbn(z, q0);
        z = fma(-8.0, (z * 0.125).floor(), z);
        let mut n = z as i32;
        z -= n as f64;
        let mut ih = 0;
        let top = (jz - 1) as usize;
        if q0 > 0 {
            let i = iq[top] >> (24 - q0);
            n += i;
            iq[top] -= i << (24 - q0);
            ih = iq[top] >> (23 - q0);
        } else if q0 == 0 {
            ih = iq[top] >> 23;
        } else if z >= 0.5 {
            ih = 2;
        }

        if ih > 0 {
            n += 1;
            let mut carry = 0;
            for digit in iq.iter_mut().take(jz as usize) {
                let j = *digit;
                if carry == 0 {
                    if j != 0 {
                        carry = 1;
                        *digit = 0x1000000 - j;
                    }
                } else {
                    *digit = 0xFFFFFF - j;
                }
            }
            match q0 {
                1 => iq[top] &= 0x7FFFFF,
                2 => iq[top] &= 0x3FFFFF,
                _ => {}
            }
            if ih == 2 {
                z = 1.0 - z;
                if carry != 0 {
                    z -= libm::scalbn(1.0, q0);
                }
            }
        }

        if z == 0.0 && iq[jk as usize..jz as usize].iter().all(|&digit| digit == 0) {
            let mut k = 1;
            while jk >= k && iq[(jk - k) as usize] == 0 {
                k += 1;
            }
            for i in jz + 1..=jz + k {
                f[(jx + i) as usize] = TWO_OVER_PI[(jv + i) as usize] as f64;
                let mut fw = 0.0;
                for j in 0..=jx {
                    fw = fma(x[j as usize], f[(jx + i - j) as usize], fw);
                }
                q[i as usize] = fw;
            }
            jz += k;
            continue;
        }

        if z == 0.0 {
            jz -= 1;
            q0 -= 24;
            while iq[jz as usize] == 0 {
                jz -= 1;
                q0 -= 24;
            }
        } else {
            z = libm::scalbn(z, -q0);
            if z >= TWO24 {
                let fw = ((TWON24 * z) as i32) as f64;
                iq[jz as usize] = fma(-TWO24, fw, z) as i32;
                jz += 1;
                q0 += 24;
                iq[jz as usize] = fw as i32;
            } else {
                iq[jz as usize] = z as i32;
            }
        }
        break (n, ih);
    };

    let mut fw = libm::scalbn(1.0, q0);
    for i in (0..=jz as usize).rev() {
        q[i] = fw * iq[i] as f64;
        fw *= TWON24;
    }
    for i in (0..=jz).rev() {
        let mut fw = 0.0;
        let mut k = 0;
        while k <= jp && k <= jz - i {
            fw = fma(PIO2[k as usize], q[(i + k) as usize], fw);
            k += 1;
        }
        fq[(jz - i) as usize] = fw;
    }

    let mut fw = 0.0;
    for i in (0..=jz as usize).rev() {
        fw += fq[i];
    }
    let y0 = if ih == 0 { fw } else { -fw };
    let mut fw = fq[0] - fw;
    for value in fq.iter().take(jz as usize + 1).skip(1) {
        fw += value;
    }
    let y1 = if ih == 0 { fw } else { -fw };
    (n & 7, y0, y1)
}

fn kernel_cos(x: f64, y: f64) -> f64 {
    const C1: f64 = f64::from_bits(0x3FA555555555554C);
    const C2: f64 = f64::from_bits(0xBF56C16C16C15177);
    const C3: f64 = f64::from_bits(0x3EFA01A019CB1590);
    const C4: f64 = f64::from_bits(0xBE927E4F809C52AD);
    const C5: f64 = f64::from_bits(0x3E21EE9EBDB4B1C4);
    const C6: f64 = f64::from_bits(0xBDA8FAE9BE8838D4);

    let ix = high_word(x) & 0x7FFFFFFF;
    if ix < 0x3E400000 {
        return 1.0;
    }
    let z = x * x;
    let r = z * fma(z, fma(z, fma(z, fma(z, fma(z, C6, C5), C4), C3), C2), C1);
    if ix < 0x3FD33333 {
        return 1.0 - fma(0.5, z, -fma(z, r, -(x * y)));
    }
    let qx = if ix > 0x3FE90000 {
        0.28125
    } else {
        from_words((ix - 0x00200000) as u32, 0)
    };
    let iz = fma(0.5, z, -qx);
    let a = 1.0 - qx;
    a - (iz - fma(z, r, -(x * y)))
}

fn kernel_sin(x: f64, y: f64, tail: bool) -> f64 {
    const S1: f64 = f64::from_bits(0xBFC5555555555549);
    const S2: f64 = f64::from_bits(0x3F8111111110F8A6);
    const S3: f64 = f64::from_bits(0xBF2A01A019C161D5);
    const S4: f64 = f64::from_bits(0x3EC71DE357B1FE7D);
    const S5: f64 = f64::from_bits(0xBE5AE5E68A2B9CEB);
    const S6: f64 = f64::from_bits(0x3DE5D93A5ACFD57C);

    let ix = high_word(x) & 0x7FFFFFFF;
    if ix < 0x3E400000 {
        return x;
    }
    let z = x * x;
    let v = z * x;
    let r = fma(z, fma(z, fma(z, fma(z, S6, S5), S4), S3), S2);
    if !tail {
        fma(v, fma(z, r, S1), x)
    } else {
        x - fma(-v, S1, fma(z, fma(0.5, y, -(v * r)), -y))
    }
}

/// `iy` is 1 for tan and -1 for -1/tan.
fn kernel_tan(x: f64, y: f64, iy: i32) -> f64 {
    const T: [f64; 13] = [
        f64::from_bits(0x3FD5555555555563),
        f64::from_bits(0x3FC111111110FE7A),
        f64::from_bits(0x3FABA1BA1BB341FE),
        f64::from_bits(0x3F9664F48406D637),
        f64::from_bits(0x3F8226E3E96E8493),
        f64::from_bits(0x3F6D6D22C9560328),
        f64::from_bits(0x3F57DBC8FEE08315),
        f64::from_bits(0x3F4344D8F2F26501),
        f64::from_bits(0x3F3026F71A8D1068),
        f64::from_bits(0x3F147E88A03792A6),
        f64::from_bits(0x3F12B80F32F0A7E9),
        f64::from_bits(0xBEF375CBDB605373),
        f64::from_bits(0x3EFB2A7074BF7AD4),
    ];
    const PIO4: f64 = f64::from_bits(0x3FE921FB54442D18);
    const PIO4LO: f64 = f64::from_bits(0x3C81A62633145C07);

    let (mut x, mut y) = (x, y);
    let hx = high_word(x);
    let ix = hx & 0x7FFFFFFF;
    if ix < 0x3E300000 {
        if ((ix as u32) | low_word(x) | ((iy + 1) as u32)) == 0 {
            return 1.0 / x.abs();
        }
        if iy == 1 {
            return x;
        }
        let w = x + y;
        let z = with_low_word(w, 0);
        let v = y - (z - x);
        let a = -1.0 / w;
        let t = with_low_word(a, 0);
        let s = fma(t, z, 1.0);
        return fma(a, fma(t, v, s), t);
    }
    if ix >= 0x3FE59428 {
        if hx < 0 {
            x = -x;
            y = -y;
        }
        let z = PIO4 - x;
        let w = PIO4LO - y;
        x = z + w;
        y = 0.0;
    }
    let z = x * x;
    let w = z * z;
    let mut r = fma(
        w,
        fma(w, fma(w, fma(w, fma(w, T[11], T[9]), T[7]), T[5]), T[3]),
        T[1],
    );
    let v = z * fma(
        w,
        fma(w, fma(w, fma(w, fma(w, T[12], T[10]), T[8]), T[6]), T[4]),
        T[2],
    );
    let s = z * x;
    r = fma(z, fma(s, r + v, y), y);
    r = fma(T[0], s, r);
    let w = x + r;
    if ix >= 0x3FE59428 {
        let v = iy as f64;
        return (1 - ((hx >> 30) & 2)) as f64 * fma(-2.0, x - (w * w / (w + v) - r), v);
    }
    if iy == 1 {
        return w;
    }
    let z = with_low_word(w, 0);
    let v = r - (z - x);
    let a = -1.0 / w;
    let t = with_low_word(a, 0);
    let s = fma(t, z, 1.0);
    fma(a, fma(t, v, s), t)
}

pub fn sin(x: f64) -> f64 {
    let ix = high_word(x) & 0x7FFFFFFF;
    if ix <= 0x3FE921FB {
        return kernel_sin(x, 0.0, false);
    }
    if ix >= 0x7FF00000 {
        return f64::NAN;
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => kernel_sin(y0, y1, true),
        1 => kernel_cos(y0, y1),
        2 => -kernel_sin(y0, y1, true),
        _ => -kernel_cos(y0, y1),
    }
}

pub fn cos(x: f64) -> f64 {
    let ix = high_word(x) & 0x7FFFFFFF;
    if ix <= 0x3FE921FB {
        return kernel_cos(x, 0.0);
    }
    if ix >= 0x7FF00000 {
        return f64::NAN;
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => kernel_cos(y0, y1),
        1 => -kernel_sin(y0, y1, true),
        2 => -kernel_cos(y0, y1),
        _ => kernel_sin(y0, y1, true),
    }
}

pub fn tan(x: f64) -> f64 {
    let ix = high_word(x) & 0x7FFFFFFF;
    if ix <= 0x3FE921FB {
        return kernel_tan(x, 0.0, 1);
    }
    if ix >= 0x7FF00000 {
        return f64::NAN;
    }
    let (n, y0, y1) = rem_pio2(x);
    kernel_tan(y0, y1, 1 - ((n & 1) << 1))
}

pub fn atan(x: f64) -> f64 {
    const ATANHI: [f64; 4] = [
        f64::from_bits(0x3FDDAC670561BB4F),
        f64::from_bits(0x3FE921FB54442D18),
        f64::from_bits(0x3FEF730BD281F69B),
        f64::from_bits(0x3FF921FB54442D18),
    ];
    const ATANLO: [f64; 4] = [
        f64::from_bits(0x3C7A2B7F222F65E2),
        f64::from_bits(0x3C81A62633145C07),
        f64::from_bits(0x3C7007887AF0CBBD),
        f64::from_bits(0x3C91A62633145C07),
    ];
    const AT: [f64; 11] = [
        f64::from_bits(0x3FD555555555550D),
        f64::from_bits(0xBFC999999998EBC4),
        f64::from_bits(0x3FC24924920083FF),
        f64::from_bits(0xBFBC71C6FE231671),
        f64::from_bits(0x3FB745CDC54C206E),
        f64::from_bits(0xBFB3B0F2AF749A6D),
        f64::from_bits(0x3FB10D66A0D03D51),
        f64::from_bits(0xBFADDE2D52DEFD9A),
        f64::from_bits(0x3FA97B4B24760DEB),
        f64::from_bits(0xBFA2B4442C6A6C2F),
        f64::from_bits(0x3F90AD3AE322DA11),
    ];

    let mut x = x;
    let hx = high_word(x);
    let ix = hx & 0x7FFFFFFF;
    if ix >= 0x44100000 {
        if ix > 0x7FF00000 || (ix == 0x7FF00000 && low_word(x) != 0) {
            return x + x;
        }
        return if hx > 0 {
            ATANHI[3] + ATANLO[3]
        } else {
            -ATANHI[3] - ATANLO[3]
        };
    }
    let id: i32;
    if ix < 0x3FDC0000 {
        if ix < 0x3E400000 {
            return x;
        }
        id = -1;
    } else {
        x = x.abs();
        if ix < 0x3FF30000 {
            if ix < 0x3FE60000 {
                id = 0;
                x = fma(2.0, x, -1.0) / (2.0 + x);
            } else {
                id = 1;
                x = (x - 1.0) / (x + 1.0);
            }
        } else if ix < 0x40038000 {
            id = 2;
            x = (x - 1.5) / fma(1.5, x, 1.0);
        } else {
            id = 3;
            x = -1.0 / x;
        }
    }
    let z = x * x;
    let w = z * z;
    let s1 = z * fma(
        w,
        fma(
            w,
            fma(w, fma(w, fma(w, AT[10], AT[8]), AT[6]), AT[4]),
            AT[2],
        ),
        AT[0],
    );
    let s2 = w * fma(w, fma(w, fma(w, fma(w, AT[9], AT[7]), AT[5]), AT[3]), AT[1]);
    if id < 0 {
        return fma(-x, s1 + s2, x);
    }
    let id = id as usize;
    let z = ATANHI[id] - (fma(x, s1 + s2, -ATANLO[id]) - x);
    if hx < 0 { -z } else { z }
}

pub fn atan2(y: f64, x: f64) -> f64 {
    const TINY: f64 = 1.0e-300;
    const PI_O_4: f64 = f64::from_bits(0x3FE921FB54442D18);
    const PI_O_2: f64 = f64::from_bits(0x3FF921FB54442D18);
    const PI: f64 = f64::from_bits(0x400921FB54442D18);
    const PI_LO: f64 = f64::from_bits(0x3CA1A62633145C07);

    let (hx, lx) = (high_word(x), low_word(x));
    let ix = hx & 0x7FFFFFFF;
    let (hy, ly) = (high_word(y), low_word(y));
    let iy = hy & 0x7FFFFFFF;
    let nan_bit = |low: u32| (low | (low as i32).wrapping_neg() as u32) >> 31;
    if (ix as u32 | nan_bit(lx)) > 0x7FF00000 || (iy as u32 | nan_bit(ly)) > 0x7FF00000 {
        return x + y;
    }
    if (hx.wrapping_sub(0x3FF00000) as u32 | lx) == 0 {
        return atan(y);
    }
    let mut m = ((hy >> 31) & 1) | ((hx >> 30) & 2);

    if (iy as u32 | ly) == 0 {
        return match m {
            0 | 1 => y,
            2 => PI + TINY,
            _ => -PI - TINY,
        };
    }
    if (ix as u32 | lx) == 0 {
        return if hy < 0 {
            -PI_O_2 - TINY
        } else {
            PI_O_2 + TINY
        };
    }
    if ix == 0x7FF00000 {
        return if iy == 0x7FF00000 {
            match m {
                0 => PI_O_4 + TINY,
                1 => -PI_O_4 - TINY,
                2 => fma(3.0, PI_O_4, TINY),
                _ => fma(-3.0, PI_O_4, -TINY),
            }
        } else {
            match m {
                0 => 0.0,
                1 => -0.0,
                2 => PI + TINY,
                _ => -PI - TINY,
            }
        };
    }
    if iy == 0x7FF00000 {
        return if hy < 0 {
            -PI_O_2 - TINY
        } else {
            PI_O_2 + TINY
        };
    }

    let k = (iy - ix) >> 20;
    let z = if k > 60 {
        m &= 1;
        fma(0.5, PI_LO, PI_O_2)
    } else if hx < 0 && k < -60 {
        0.0
    } else {
        atan((y / x).abs())
    };
    match m {
        0 => z,
        1 => -z,
        2 => PI - (z - PI_LO),
        _ => (z - PI_LO) - PI,
    }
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

pub fn exp(x: f64) -> f64 {
    const O_THRESHOLD: f64 = f64::from_bits(0x40862E42FEFA39EF);
    const U_THRESHOLD: f64 = f64::from_bits(0xC0874910D52D3051);
    const LN2_HI: [f64; 2] = [
        f64::from_bits(0x3FE62E42FEE00000),
        f64::from_bits(0xBFE62E42FEE00000),
    ];
    const LN2_LO: [f64; 2] = [
        f64::from_bits(0x3DEA39EF35793C76),
        f64::from_bits(0xBDEA39EF35793C76),
    ];
    const HALF: [f64; 2] = [0.5, -0.5];
    const INVLN2: f64 = f64::from_bits(0x3FF71547652B82FE);
    const P1: f64 = f64::from_bits(0x3FC555555555553E);
    const P2: f64 = f64::from_bits(0xBF66C16C16BEBD93);
    const P3: f64 = f64::from_bits(0x3F11566AAF25DE2C);
    const P4: f64 = f64::from_bits(0xBEBBBD41C5D26BF1);
    const P5: f64 = f64::from_bits(0x3E66376972BEA4D0);
    const E: f64 = f64::from_bits(0x4005BF0A8B145769);
    const TWOM1000: f64 = f64::from_bits(0x0170000000000000);
    const TWO1023: f64 = f64::from_bits(0x7FE0000000000000);

    let mut x = x;
    let high = high_word(x) as u32;
    let xsb = (high >> 31) as usize;
    let hx = high & 0x7FFFFFFF;
    if hx >= 0x40862E42 {
        if hx >= 0x7FF00000 {
            if ((hx & 0xFFFFF) | low_word(x)) != 0 {
                return x + x;
            }
            return if xsb == 0 { x } else { 0.0 };
        }
        if x > O_THRESHOLD {
            return f64::INFINITY;
        }
        if x < U_THRESHOLD {
            return 0.0;
        }
    }

    let mut hi = 0.0;
    let mut lo = 0.0;
    let mut k: i32 = 0;
    if hx > 0x3FD62E42 {
        if hx < 0x3FF0A2B2 {
            if x == 1.0 {
                return E;
            }
            hi = x - LN2_HI[xsb];
            lo = LN2_LO[xsb];
            k = 1 - 2 * xsb as i32;
        } else {
            k = fma(INVLN2, x, HALF[xsb]) as i32;
            let t = k as f64;
            hi = fma(-t, LN2_HI[0], x);
            lo = t * LN2_LO[0];
        }
        x = hi - lo;
    } else if hx < 0x3E300000 {
        return 1.0 + x;
    }

    let t = x * x;
    let twopk = if k >= -1021 {
        from_words(0x3FF00000u32.wrapping_add((k as u32) << 20), 0)
    } else {
        from_words(0x3FF00000u32.wrapping_add(((k + 1000) as u32) << 20), 0)
    };
    let c = fma(-t, fma(t, fma(t, fma(t, fma(t, P5, P4), P3), P2), P1), x);
    if k == 0 {
        return 1.0 - ((x * c) / (c - 2.0) - x);
    }
    let y = 1.0 - ((lo - (x * c) / (2.0 - c)) - hi);
    if k >= -1021 {
        if k == 1024 {
            return y * 2.0 * TWO1023;
        }
        return y * twopk;
    }
    y * twopk * TWOM1000
}

pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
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

/// Two-argument `Math.hypot`: V8 scales by the larger magnitude and Kahan-sums the squares.
pub fn hypot(a: f64, b: f64) -> f64 {
    let values = [a.abs(), b.abs()];
    let mut max = 0.0;
    let mut any_nan = false;
    for value in values {
        if value.is_nan() {
            any_nan = true;
        } else if value > max {
            max = value;
        }
    }
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if any_nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for value in values {
        let n = value / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

#[cfg(test)]
mod tests {

    type Unary = fn(f64) -> f64;
    type Binary = fn(f64, f64) -> f64;

    /// The huge argument's range reduction rounds differently without the fused multiply-add
    /// arm64 builds contract to, by one ulp on x86-64.
    #[cfg(target_arch = "aarch64")]
    #[test]
    fn tan_of_a_huge_argument_matches_node() {
        let got = super::tan(f64::from_bits(0x4480f0cf064dd592));
        assert_eq!(got.to_bits(), 0xbffa0f79c1b6b257, "{got:e}");
    }

    #[test]
    fn special_values_match_node() {
        let unary: [(Unary, u64, u64); 17] = [
            (super::exp, 0x3ff0000000000000, 0x4005bf0a8b145769),
            (super::exp, 0xbff0000000000000, 0x3fd78b56362cef38),
            (super::exp, 0x40862d999999999a, 0x7fed75ae7a50ee14),
            (super::exp, 0xc08749999999999a, 0x0000000000000000),
            (super::exp, 0x39b4484bfeebc2a0, 0x3ff0000000000000),
            (super::sin, 0x7e37e43c8800759c, 0xbfea2c16b010e385),
            (super::cos, 0x4480f0cf064dd592, 0x3fe0be2cef01c8f4),
            (super::tan, 0x3ff921fb54442d18, 0x434d02967c31cdb5),
            (super::sin, 0x8000000000000000, 0x8000000000000000),
            (super::log, 0x3fe0000000000000, 0xbfe62e42fefa39ef),
            (super::log10, 0x408f400000000000, 0x4008000000000000),
            (super::log10, 0x000012688b70e62b, 0xc073600000000000),
            (super::log, 0x0000000000000001, 0xc0874385446d71c3),
            (super::exp, 0x7ff8000000000000, 0x7ff8000000000000),
            (super::log, 0xbff0000000000000, 0x7ff8000000000000),
            (super::sqrt, 0xbff0000000000000, 0x7ff8000000000000),
            (super::log10, 0xbff0000000000000, 0x7ff8000000000000),
        ];
        for (function, input, want) in unary {
            let (got, want) = (function(f64::from_bits(input)), f64::from_bits(want));
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{input:x}: {got:e} vs {want:e}"
            );
        }
        let binary: [(Binary, u64, u64, u64); 15] = [
            (
                super::atan2,
                0x7ff0000000000000,
                0xfff0000000000000,
                0x4002d97c7f3321d2,
            ),
            (
                super::atan2,
                0xfff0000000000000,
                0xfff0000000000000,
                0xc002d97c7f3321d2,
            ),
            (
                super::atan2,
                0x3ff0000000000000,
                0x8000000000000000,
                0x3ff921fb54442d18,
            ),
            (
                super::atan2,
                0x8000000000000000,
                0xbff0000000000000,
                0xc00921fb54442d18,
            ),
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
            (
                super::hypot,
                0x7ff0000000000000,
                0x7ff8000000000000,
                0x7ff0000000000000,
            ),
            (
                super::hypot,
                0x7ff8000000000000,
                0x3ff0000000000000,
                0x7ff8000000000000,
            ),
            (
                super::hypot,
                0x8000000000000000,
                0x0000000000000000,
                0x0000000000000000,
            ),
            (
                super::hypot,
                0x4008000000000000,
                0x4010000000000000,
                0x4014000000000000,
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
            let unary: [(&str, Unary); 7] = [
                ("sin", jsmath::sin),
                ("cos", jsmath::cos),
                ("tan", jsmath::tan),
                ("exp", jsmath::exp),
                ("log", jsmath::log),
                ("log10", jsmath::log10),
                ("sqrt", jsmath::sqrt),
            ];
            let binary: [(&str, Binary); 4] = [
                ("atan2", jsmath::atan2),
                ("pow", jsmath::pow),
                ("hypot", jsmath::hypot),
                ("**", jsmath::pow),
            ];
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
            assert_eq!(checked, 11 * 2000);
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
