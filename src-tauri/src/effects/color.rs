//! Small color and noise helpers shared by the effects. All pure and allocation free.

use crate::model::Color;

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// HSV (hue in turns, wrapping) to RGB.
pub fn hsv(h: f32, s: f32, v: f32) -> Color {
    let h = h - h.floor();
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let x = h * 6.0;
    let i = x.floor();
    let f = x - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as u32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Color::new(to_u8(r), to_u8(g), to_u8(b))
}

/// RGB to (hue in turns, saturation, value).
pub fn to_hsv(c: Color) -> (f32, f32, f32) {
    let r = f32::from(c.r) / 255.0;
    let g = f32::from(c.g) / 255.0;
    let b = f32::from(c.b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        (((g - b) / d) % 6.0 + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// Linear blend, `t` clamped to 0..=1.
pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| to_u8((f32::from(x) + (f32::from(y) - f32::from(x)) * t) / 255.0);
    Color::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

/// Multiply by a factor (clamped to 0..=1).
pub fn scale(c: Color, k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color::new(
        (f32::from(c.r) * k + 0.5) as u8,
        (f32::from(c.g) * k + 0.5) as u8,
        (f32::from(c.b) * k + 0.5) as u8,
    )
}

/// Blend along an evenly spaced palette; `cyclic` wraps the last color back to the first.
pub fn palette(colors: &[Color], x: f32, cyclic: bool) -> Color {
    match colors.len() {
        0 => Color::BLACK,
        1 => colors[0],
        n => {
            if cyclic {
                let x = x - x.floor();
                let p = x * n as f32;
                let i = p.floor() as usize % n;
                lerp(colors[i], colors[(i + 1) % n], smooth(p - p.floor()))
            } else {
                let x = x.clamp(0.0, 1.0);
                let p = x * (n - 1) as f32;
                let i = (p.floor() as usize).min(n - 2);
                lerp(colors[i], colors[i + 1], p - i as f32)
            }
        }
    }
}

#[inline]
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deterministic hash of two integers to 0..1.
#[inline]
pub fn hash01(a: u32, b: u32) -> f32 {
    let mut x = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ 0xC2B2_AE3D;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / 16_777_216.0
}

/// Smooth 1-D value noise in 0..1, seeded per lane.
pub fn noise(x: f32, lane: u32) -> f32 {
    let i = x.floor();
    let f = smooth(x - i);
    let i = i as i32 as u32;
    let a = hash01(i, lane);
    let b = hash01(i.wrapping_add(1), lane);
    a + (b - a) * f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_primaries() {
        assert_eq!(hsv(0.0, 1.0, 1.0), Color::new(255, 0, 0));
        assert_eq!(hsv(1.0 / 3.0, 1.0, 1.0), Color::new(0, 255, 0));
        assert_eq!(hsv(2.0 / 3.0, 1.0, 1.0), Color::new(0, 0, 255));
        assert_eq!(hsv(1.0, 1.0, 1.0), hsv(0.0, 1.0, 1.0));
        assert_eq!(hsv(-0.25, 0.0, 1.0), Color::new(255, 255, 255));
    }

    #[test]
    fn hsv_roundtrip() {
        let (h, s, v) = to_hsv(Color::new(0, 200, 255));
        let c = hsv(h, s, v);
        assert!((i32::from(c.g) - 200).abs() <= 1 && c.r == 0 && c.b == 255);
    }

    #[test]
    fn lerp_and_palette() {
        let a = Color::new(0, 0, 0);
        let b = Color::new(200, 100, 50);
        assert_eq!(lerp(a, b, 0.0), a);
        assert_eq!(lerp(a, b, 1.0), b);
        assert_eq!(lerp(a, b, 9.0), b);
        assert_eq!(palette(&[a, b], 0.0, false), a);
        assert_eq!(palette(&[a, b], 1.0, false), b);
        assert_eq!(palette(&[a, b], 0.0, true), palette(&[a, b], 1.0, true));
        assert_eq!(palette(&[], 0.3, true), Color::BLACK);
    }

    #[test]
    fn noise_is_deterministic_and_bounded() {
        for i in 0..200 {
            let x = i as f32 * 0.37 - 20.0;
            let n = noise(x, 3);
            assert!((0.0..=1.0).contains(&n));
            assert_eq!(n, noise(x, 3));
        }
        assert_ne!(noise(1.5, 1), noise(1.5, 2));
    }
}
