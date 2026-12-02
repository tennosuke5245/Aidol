//! 不靠 std 的數學：wasm 上沒有 libm，sin、cos 自己算；sqrt 用 wasm 指令（和 IEEE 一致）。

pub const PI: f64 = core::f64::consts::PI;

/// 與 JS Math.sqrt 一樣採用 IEEE 754 平方根；網格蒙皮每幀會用到數萬次。
#[inline]
pub fn sqrt(x: f64) -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        // no_std 下透過工具鏈的 C 數學內建取得 f64.sqrt，無須向 JS 匯入函式。
        extern "C" {
            #[link_name = "sqrt"]
            fn wasm_sqrt(value: f64) -> f64;
        }
        // SAFETY: C sqrt 接受任意 f64，沒有指標或外部狀態。
        unsafe { wasm_sqrt(x) }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        x.sqrt()
    }
}

#[inline]
pub fn floor(x: f64) -> f64 {
    let i = x as i64 as f64;
    if i > x { i - 1.0 } else { i }
}

#[inline]
pub fn ceil(x: f64) -> f64 {
    let i = x as i64 as f64;
    if i < x { i + 1.0 } else { i }
}

#[inline]
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo { lo } else if x > hi { hi } else { x }
}

#[inline]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// 和 idle_motion.mjs 的 smooth 完全一樣的寫法（golden 測試逐位比對）。
#[inline]
pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = (x - a) / (b - a);
    let t = if t < 0.0 { 0.0 } else if t > 1.0 { 1.0 } else { t };
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn abs(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

/// 自然對數（x > 0）：x = m·2^e，m 在 [1, 2)，ln m 用 atanh 級數（誤差約 1e-15）。
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7ff) as i64;
    let mut frac = bits & ((1u64 << 52) - 1);
    if e == 0 {
        // 次正規數
        let shift = frac.leading_zeros() as i64 - 11;
        frac = (frac << shift) & ((1u64 << 52) - 1);
        e = 1 - shift;
    }
    let m = f64::from_bits((1023u64 << 52) | frac);
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut term = s;
    let mut sum = 0.0;
    let mut k = 1.0;
    while k < 40.0 {
        sum += term / k;
        term *= s2;
        k += 2.0;
    }
    (e - 1023) as f64 * core::f64::consts::LN_2 + 2.0 * sum
}

/// e^x：x = k·ln2 + r，|r| <= ln2/2，e^r 用泰勒展開，再乘 2^k。
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -745.0 {
        return 0.0;
    }
    let k = floor(x / core::f64::consts::LN_2 + 0.5);
    let r = x - k * core::f64::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut i = 1.0;
    while i < 20.0 {
        term *= r / i;
        sum += term;
        i += 1.0;
    }
    let k = k as i64;
    // 2^k 分兩次乘，k 很小（次正規數）時也不會溢位
    let half = k / 2;
    let p1 = f64::from_bits(((half + 1023) as u64) << 52);
    let p2 = f64::from_bits(((k - half + 1023) as u64) << 52);
    sum * p1 * p2
}

/// x^p（x >= 0）
pub fn powf(x: f64, p: f64) -> f64 {
    if x <= 0.0 {
        return if p == 0.0 { 1.0 } else { 0.0 };
    }
    if p == 1.0 {
        return x;
    }
    if p == 2.0 {
        return x * x;
    }
    exp(p * ln(x))
}

// |y| <= π/4 的泰勒展開，誤差約 1e-14
#[inline]
fn sin_poly(y: f64) -> f64 {
    let y2 = y * y;
    y * (1.0 + y2 * (-1.0 / 6.0 + y2 * (1.0 / 120.0 + y2 * (-1.0 / 5040.0 + y2 * (1.0 / 362880.0
        + y2 * (-1.0 / 39916800.0 + y2 * (1.0 / 6227020800.0)))))))
}

#[inline]
fn cos_poly(y: f64) -> f64 {
    let y2 = y * y;
    1.0 + y2 * (-0.5 + y2 * (1.0 / 24.0 + y2 * (-1.0 / 720.0 + y2 * (1.0 / 40320.0
        + y2 * (-1.0 / 3628800.0 + y2 * (1.0 / 479001600.0 + y2 * (-1.0 / 87178291200.0)))))))
}

fn reduce(x: f64) -> (i64, f64) {
    let half_pi = PI / 2.0;
    let q = floor(x / half_pi + 0.5);
    (q as i64, x - q * half_pi)
}

pub fn sin(x: f64) -> f64 {
    let (q, y) = reduce(x);
    match q & 3 {
        0 => sin_poly(y),
        1 => cos_poly(y),
        2 => -sin_poly(y),
        _ => -cos_poly(y),
    }
}

pub fn cos(x: f64) -> f64 {
    let (q, y) = reduce(x);
    match q & 3 {
        0 => cos_poly(y),
        1 => -sin_poly(y),
        2 => -cos_poly(y),
        _ => sin_poly(y),
    }
}

/// atan(x)：先用 atan(x) = π/2 − atan(1/x) 縮到 |x| ≤ 1，再用 atan(a) = 2·atan(a / (1 + √(1 + a²))) 縮到 |a| ≤ 0.415，
/// 最後是泰勒級數到 a¹⁹（誤差 < 1e-9 弧度）。髮束鏈的軟性角度上限用。
pub fn atan(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    let (a, flip) = if abs(x) > 1.0 { (1.0 / x, true) } else { (x, false) };
    let b = a / (1.0 + sqrt(1.0 + a * a));
    let b2 = b * b;
    let mut term = b;
    let mut sum = 0.0;
    let mut k = 1.0;
    while k < 20.0 {
        sum += term / k;
        term *= -b2;
        k += 2.0;
    }
    let r = 2.0 * sum;
    if flip {
        if x > 0.0 { PI / 2.0 - r } else { -PI / 2.0 - r }
    } else {
        r
    }
}

/// atan2(y, x)：(x, y) 的角度，−π..π
pub fn atan2(y: f64, x: f64) -> f64 {
    if x > 0.0 {
        atan(y / x)
    } else if x < 0.0 {
        if y >= 0.0 { atan(y / x) + PI } else { atan(y / x) - PI }
    } else if y > 0.0 {
        PI / 2.0
    } else if y < 0.0 {
        -PI / 2.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trig_matches_std() {
        let mut x = -40.0;
        while x < 40.0 {
            assert!((sin(x) - x.sin()).abs() < 1e-12, "sin {x}");
            assert!((cos(x) - x.cos()).abs() < 1e-12, "cos {x}");
            x += 0.0137;
        }
        assert_eq!(floor(-1.5), -2.0);
        assert_eq!(ceil(1.0000001), 2.0);
        assert_eq!(ceil(3.0), 3.0);
    }

    #[test]
    fn atan2_matches_std() {
        let mut a: f64 = -3.14;
        while a < 3.14 {
            for r in [0.01, 1.0, 37.0, 1e4] {
                let (y, x) = (r * a.sin(), r * a.cos());
                assert!((atan2(y, x) - y.atan2(x)).abs() < 1e-9, "atan2 {y} {x}");
            }
            a += 0.0071;
        }
        for x in [-1e9f64, -3.0, -1.0, -0.4, 0.0, 0.2, 0.9999, 1.0, 1.0001, 7.0, 1e12] {
            assert!((atan(x) - x.atan()).abs() < 1e-9, "atan {x}");
        }
        assert_eq!(atan2(0.0, 0.0), 0.0);
    }

    #[test]
    fn ln_exp_pow_match_std() {
        let mut x = 1e-6;
        while x < 1e6 {
            assert!((ln(x) - x.ln()).abs() < 1e-12 * (1.0 + x.ln().abs()), "ln {x}");
            x *= 1.37;
        }
        let mut y = -30.0;
        while y < 30.0 {
            assert!((exp(y) - y.exp()).abs() <= 1e-13 * y.exp(), "exp {y}");
            y += 0.173;
        }
        for &p in &[0.5, 1.0, 1.3, 1.6, 2.0, 2.5, 3.0] {
            let mut t = 0.0;
            while t <= 1.0 {
                assert!((powf(t, p) - t.powf(p)).abs() < 1e-12, "pow {t} {p}");
                t += 0.01;
            }
        }
        assert_eq!(powf(0.0, 1.5), 0.0);
        assert_eq!(abs(-2.5), 2.5);
    }

    #[test]
    fn sqrt_is_correctly_rounded() {
        // 逐位和 IEEE 的 sqrt 比：亂數、整數、極小極大、次正規數
        let mut r = crate::idle::Rng::new(42);
        let check = |x: f64| assert_eq!(sqrt(x).to_bits(), x.sqrt().to_bits(), "sqrt({x:e})");
        for _ in 0..200_000 {
            let a = r.next();
            let b = r.next();
            check(a);
            check(a * 1e6);
            check(f64::from_bits(((b * 2046.0) as u64 + 1) << 52 | (a.to_bits() & ((1 << 52) - 1))));
        }
        for i in 1..5000u32 {
            check(i as f64);
            check(i as f64 * i as f64);
        }
        for x in [f64::MIN_POSITIVE, 5e-324, 1e-310, f64::MAX, 0.5, 2.0, 55.0, 260.0] {
            check(x);
        }
        assert!(sqrt(-1.0).is_nan() && sqrt(f64::NAN).is_nan());
        assert_eq!(sqrt(0.0), 0.0);
        assert_eq!(sqrt(f64::INFINITY), f64::INFINITY);
    }
}
