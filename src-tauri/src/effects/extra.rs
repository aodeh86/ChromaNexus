//! More software effects (Heartbeat, Strobe, Scanner, ...). Same rules as `library`: each is a
//! pure function of effect time `t`, cheap, and allocation free per frame. Random looking
//! behavior (lightning, fireworks, glitch) comes from hashing time slots, never from state.

use std::f32::consts::{PI, TAU};
use std::time::Duration;

use super::color::{hash01, lerp, noise, palette, scale, smooth};
use super::{DeviceLayout, Effect, Frame, Layout};
use crate::model::Color;

/// Hard ceiling for the strobe, in flashes per second, at every speed setting. The default is
/// [`STROBE_BASE_HZ`].
pub const MAX_FLASH_HZ: f32 = 8.0;
/// The strobe's flash rate at the natural speed (speed 50).
pub const STROBE_BASE_HZ: f32 = 3.0;

pub fn create(id: &str, colors: &[Color]) -> Option<Box<dyn Effect>> {
    let c = |i: usize| colors.get(i).copied().unwrap_or(Color::BLACK);
    Some(match id {
        "heartbeat" => Box::new(Heartbeat { color: c(0) }),
        "strobe" => Box::new(Strobe { color: c(0) }),
        "scanner" => Box::new(Scanner { color: c(0) }),
        "police_siren" => Box::new(PoliceSiren { a: c(0), b: c(1) }),
        "lightning" => Box::new(Lightning { bolt: c(0) }),
        "rain" => Box::new(Rain { color: c(0) }),
        "plasma" => Box::new(Plasma {
            colors: [c(0), c(1), c(2)],
        }),
        "lava_lamp" => Box::new(LavaLamp {
            hot: c(0),
            cool: c(1),
        }),
        "waves" => Box::new(Waves {
            crest: c(0),
            trough: c(1),
        }),
        "twinkle" => Box::new(Twinkle {
            star: c(0),
            sky: c(1),
        }),
        "meteor" => Box::new(Meteor {
            head: c(0),
            tail: c(1),
        }),
        "ripple" => Box::new(Ripple {
            inner: c(0),
            outer: c(1),
        }),
        "tachometer" => Box::new(Tachometer {
            colors: [c(0), c(1), c(2)],
        }),
        "radar" => Box::new(Radar {
            sweep: c(0),
            blip: c(1),
        }),
        "glitch" => Box::new(Glitch {
            base: c(0),
            glitch: c(1),
            accent: c(2),
        }),
        "candle" => Box::new(Candle { color: c(0) }),
        "fireworks" => Box::new(Fireworks {
            colors: [c(0), c(1), c(2)],
        }),
        "team_split" => Box::new(TeamSplit { a: c(0), b: c(1) }),
        "flashbang" => Box::new(Flashbang {
            flash: c(0),
            tint: c(1),
        }),
        _ => return None,
    })
}

// ---- helpers -------------------------------------------------------------------------------

#[inline]
fn secs(t: Duration) -> f32 {
    t.as_secs_f32()
}

#[inline]
fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// Gaussian bump of `x` around `center`.
#[inline]
fn bump(x: f32, center: f32, width: f32) -> f32 {
    let d = (x - center) / width;
    (-d * d).exp()
}

/// Hash of two small indices to 0..1.
#[inline]
fn h(a: usize, b: usize) -> f32 {
    hash01(a as u32, b as u32)
}

/// Smallest feature width (in 0..1 position units) that still spans about 1.5 LEDs.
#[inline]
fn min_w(dl: &DeviceLayout) -> f32 {
    if dl.leds > 1 {
        1.5 / (dl.leds - 1) as f32
    } else {
        1.0
    }
}

/// Per-channel maximum: light from two sources, never darker than either.
#[inline]
fn brighten(a: Color, b: Color) -> Color {
    Color::new(a.r.max(b.r), a.g.max(b.g), a.b.max(b.b))
}

fn each_dev(
    layout: &Layout,
    out: &mut Frame,
    mut f: impl FnMut(usize, &DeviceLayout, &mut [Color]),
) {
    for (d, (dl, (_, buf))) in layout.devices.iter().zip(out.iter_mut()).enumerate() {
        let n = dl.leds.min(buf.len());
        f(d, dl, &mut buf[..n]);
    }
}

/// `f(device, layout, led)` for every LED.
fn paint(
    layout: &Layout,
    out: &mut Frame,
    mut f: impl FnMut(usize, &DeviceLayout, usize) -> Color,
) {
    each_dev(layout, out, |d, dl, buf| {
        for (i, px) in buf.iter_mut().enumerate() {
            *px = f(d, dl, i);
        }
    });
}

fn fill(layout: &Layout, out: &mut Frame, c: Color) {
    each_dev(layout, out, |_, _, buf| buf.fill(c));
}

// ---- Heartbeat -----------------------------------------------------------------------------

struct Heartbeat {
    color: Color,
}

impl Effect for Heartbeat {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        // lub-dub, then rest: one beat every 1.1 s.
        let p = fract(secs(t) / 1.1);
        let k = bump(p, 0.07, 0.045).max(0.7 * bump(p, 0.27, 0.05));
        fill(layout, out, scale(self.color, 0.05 + 0.95 * k));
    }
}

// ---- Strobe --------------------------------------------------------------------------------

struct Strobe {
    color: Color,
}

impl Effect for Strobe {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let on = fract(secs(t) * STROBE_BASE_HZ) < 0.2;
        fill(layout, out, if on { self.color } else { Color::BLACK });
    }

    /// Keeps the flash rate at or under [`MAX_FLASH_HZ`] whatever the speed setting.
    fn max_speed_mul(&self) -> f32 {
        MAX_FLASH_HZ / STROBE_BASE_HZ
    }
}

// ---- Scanner -------------------------------------------------------------------------------

struct Scanner {
    color: Color,
}

impl Effect for Scanner {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let ph = fract(secs(t) / 2.4) * 2.0;
        let pos = 0.5 - 0.5 * (PI * ph).cos();
        let dir = if ph < 1.0 { 1.0 } else { -1.0 };
        let col = self.color;
        paint(layout, out, |_, dl, i| {
            let w = 0.045_f32.max(min_w(dl));
            let d = dl.u[i] - pos;
            let eye = bump(d, 0.0, w);
            let behind = -d * dir;
            let tail = if behind > 0.0 {
                0.8 * (-behind / (w * 5.0)).exp()
            } else {
                0.0
            };
            let k = eye.max(tail);
            let c = scale(col, 0.03 + 0.97 * k);
            lerp(c, Color::new(255, 255, 255), 0.4 * eye * eye)
        });
    }
}

// ---- Police Siren --------------------------------------------------------------------------

struct PoliceSiren {
    a: Color,
    b: Color,
}

impl Effect for PoliceSiren {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        // 1.6 s cycle, eight 0.2 s slots: side A flashes twice, then side B twice.
        let slot = (fract(secs(t) / 1.6) * 8.0) as u32;
        let (a, b) = (self.a, self.b);
        let (a_on, b_on) = (slot == 0 || slot == 2, slot == 4 || slot == 6);
        paint(layout, out, |_, dl, i| {
            if i * 2 < dl.leds {
                if a_on {
                    a
                } else {
                    scale(a, 0.04)
                }
            } else if b_on {
                b
            } else {
                scale(b, 0.04)
            }
        });
    }

    /// At most 3 x natural speed: each side flashes under 4 times a second.
    fn max_speed_mul(&self) -> f32 {
        3.0
    }
}

// ---- Lightning -----------------------------------------------------------------------------

struct Lightning {
    bolt: Color,
}

impl Effect for Lightning {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        const SLOT: f32 = 2.6;
        let t = secs(t);
        let s = (t / SLOT).floor();
        let age = t - s * SLOT;
        let slot = s as u32;
        // One strike in most slots, never in the first 0.3 s so two strikes never touch.
        let strikes = hash01(slot, 3) > 0.25;
        let start = 0.3 + 1.3 * hash01(slot, 1);
        let center = hash01(slot, 2);
        let a = age - start;
        let decay = |a: f32| if a < 0.0 { 0.0 } else { (-a * 7.0).exp() };
        let k = if strikes {
            decay(a).max(0.7 * decay(a - 0.14))
        } else {
            0.0
        };
        let bolt = self.bolt;
        let sky = lerp(bolt, Color::new(40, 60, 200), 0.6);
        paint(layout, out, |d, dl, i| {
            let spatial = (1.0 - 0.8 * (dl.u[i] - center).abs()).max(0.2);
            // Slow cloud shimmer so the sky is never perfectly still.
            let cloud = 0.03 + 0.06 * noise(t * 0.5 + dl.u[i] * 2.0 + d as f32 * 5.0, 41);
            lerp(scale(sky, cloud), bolt, k * spatial)
        });
    }

    fn max_speed_mul(&self) -> f32 {
        2.0
    }
}

// ---- Rain ----------------------------------------------------------------------------------

struct Rain {
    color: Color,
}

impl Effect for Rain {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let col = self.color;
        let head_col = lerp(col, Color::new(255, 255, 255), 0.55);
        let bg = scale(col, 0.03);
        each_dev(layout, out, |d, dl, buf| {
            buf.fill(bg);
            let n = dl.leds as f32;
            let tail = (4.0 + n * 0.03).min(20.0);
            let drops = (dl.leds / 9).clamp(1, 8);
            for j in 0..drops {
                let speed = 0.22 + 0.2 * h(j, d + 50);
                let phase = h(j, d + 90);
                let head = fract(t * speed + phase) * (n + tail + 2.0) - 1.0;
                let lo = (head - tail).ceil().max(0.0) as usize;
                let hi = (head + 0.5).floor().max(-1.0);
                if hi < 0.0 {
                    continue;
                }
                let hi = (hi as usize).min(dl.leds.saturating_sub(1));
                for (i, px) in buf.iter_mut().enumerate().take(hi + 1).skip(lo) {
                    let dd = head - i as f32;
                    let (k, c) = if dd < 0.5 {
                        (1.0, head_col)
                    } else {
                        let x = 1.0 - dd / tail;
                        (x * x, col)
                    };
                    *px = brighten(*px, scale(c, k));
                }
            }
        });
    }
}

// ---- Plasma --------------------------------------------------------------------------------

struct Plasma {
    colors: [Color; 3],
}

impl Effect for Plasma {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let colors = self.colors;
        paint(layout, out, |d, dl, i| {
            let u = dl.u[i];
            let df = d as f32;
            let v = (u * 7.0 + t * 0.8 + df).sin()
                + (u * 11.0 - t * 1.3).sin()
                + ((u * 5.0 + t * 0.5) * 1.3 + df * 2.0).sin();
            palette(&colors, v / 6.0 + 0.5 + t * 0.03, true)
        });
    }
}

// ---- Lava Lamp -----------------------------------------------------------------------------

struct LavaLamp {
    hot: Color,
    cool: Color,
}

impl Effect for LavaLamp {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let (hot, cool) = (self.hot, self.cool);
        let bg = scale(cool, 0.1);
        paint(layout, out, |d, dl, i| {
            let u = dl.u[i];
            let n1 = noise(u * 2.4 - t * 0.10 + d as f32 * 5.0, 21);
            let n2 = noise(u * 4.8 + t * 0.16 + d as f32 * 3.0, 22);
            let v = 0.65 * n1 + 0.35 * n2;
            let blob = smooth((v - 0.5) / 0.18);
            let heat = smooth((v - 0.62) / 0.2);
            lerp(bg, lerp(cool, hot, heat), blob)
        });
    }
}

// ---- Waves ---------------------------------------------------------------------------------

struct Waves {
    crest: Color,
    trough: Color,
}

impl Effect for Waves {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let (crest, trough) = (self.crest, self.trough);
        paint(layout, out, |d, dl, i| {
            let u = dl.u[i];
            let w1 = 0.5 + 0.5 * (TAU * (u * 1.6 - t * 0.22 + d as f32 * 0.17)).sin();
            let w2 = 0.5 + 0.5 * (TAU * (u * 2.9 + t * 0.15)).sin();
            let m = 0.6 * w1 + 0.4 * w2;
            scale(lerp(trough, crest, m), 0.3 + 0.7 * m)
        });
    }
}

// ---- Twinkle -------------------------------------------------------------------------------

struct Twinkle {
    star: Color,
    sky: Color,
}

impl Effect for Twinkle {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let (star, sky) = (self.star, self.sky);
        paint(layout, out, |d, _, i| {
            let key = i + d * 65_537;
            let period = 1.2 + 2.8 * h(key, 7);
            let x = (t + h(key, 8) * period) / period;
            let s = x.floor();
            let b = if hash01(key as u32, s as u32 ^ 0x55) < 0.3 {
                (PI * (x - s)).sin().powi(4)
            } else {
                0.0
            };
            lerp(sky, star, b)
        });
    }
}

// ---- Meteor --------------------------------------------------------------------------------

struct Meteor {
    head: Color,
    tail: Color,
}

impl Effect for Meteor {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        const TAIL: f32 = 0.35;
        let t = secs(t);
        let (head, tail) = (self.head, self.tail);
        let bg = scale(tail, 0.04);
        let flick = (t * 18.0) as u32;
        paint(layout, out, |d, dl, i| {
            // 3.4 s cycle; the streak runs for the first 65 % and the rest is pause.
            let p = fract(t / 3.4 + h(d, 3) * 0.6);
            let q = p / 0.65;
            if q > 1.0 {
                return bg;
            }
            let pos = q * (1.0 + TAIL + 0.1) - 0.05;
            let w = 0.03_f32.max(min_w(dl));
            let dd = pos - dl.u[i];
            let k = if dd < -w {
                0.0
            } else if dd < 0.0 {
                1.0 + dd / w
            } else if dd <= TAIL {
                let x = 1.0 - dd / TAIL;
                x * x
            } else {
                0.0
            };
            if k <= 0.0 {
                return bg;
            }
            let k = k * (0.75 + 0.25 * hash01((i + d * 977) as u32, flick));
            scale(lerp(tail, head, k), 0.04 + 0.96 * k)
        });
    }
}

// ---- Ripple --------------------------------------------------------------------------------

struct Ripple {
    inner: Color,
    outer: Color,
}

impl Effect for Ripple {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        const REACH: f32 = 1.4;
        let t = secs(t);
        let (inner, outer) = (self.inner, self.outer);
        let bg = scale(inner, 0.03);
        let p1 = fract(t / 2.6);
        let p2 = fract(t / 2.6 + 0.5);
        paint(layout, out, |_, dl, i| {
            let dist = (dl.u[i] - 0.5).abs() * 2.0;
            let w = 0.1_f32.max(min_w(dl));
            let ring = |p: f32| {
                let r = p * REACH;
                let k = bump(dist, r, w) * (1.0 - p);
                scale(lerp(inner, outer, p), k)
            };
            brighten(bg, brighten(ring(p1), ring(p2)))
        });
    }
}

// ---- Tachometer ----------------------------------------------------------------------------

struct Tachometer {
    colors: [Color; 3],
}

impl Effect for Tachometer {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        // 5 s cycle: revs up for 80 %, then two redline flashes, then back to idle.
        let p = fract(secs(t) / 5.0);
        let (level, flash_off) = if p < 0.8 {
            ((p / 0.8).powf(1.5), false)
        } else {
            (1.0, fract((p - 0.8) / 0.2 * 2.0) >= 0.5)
        };
        let redline = p >= 0.8;
        let colors = self.colors;
        let bg = scale(colors[0], 0.03);
        paint(layout, out, |_, dl, i| {
            let u = dl.u[i];
            if redline {
                return if flash_off { bg } else { colors[2] };
            }
            let lit = smooth((level - u) / 0.04 + 0.5);
            let c = palette(&colors, u, false);
            lerp(bg, c, lit)
        });
    }
}

// ---- Radar ---------------------------------------------------------------------------------

struct Radar {
    sweep: Color,
    blip: Color,
}

impl Effect for Radar {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let head = fract(secs(t) / 3.0);
        let (sweep, blip) = (self.sweep, self.blip);
        let bg = scale(sweep, 0.03);
        paint(layout, out, |d, dl, i| {
            let since = fract(head - dl.u[i]);
            let ks = (-since * 6.0).exp();
            let mut c = brighten(bg, scale(sweep, ks));
            if h(i + d * 4_099, 77) > 0.9 {
                c = brighten(c, scale(blip, 0.9 * (-since * 1.6).exp()));
            }
            c
        });
    }
}

// ---- Glitch --------------------------------------------------------------------------------

struct Glitch {
    base: Color,
    glitch: Color,
    accent: Color,
}

impl Effect for Glitch {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let tick = (secs(t) * 8.0) as u32;
        let (base, glitch, accent) = (self.base, self.glitch, self.accent);
        paint(layout, out, |d, dl, i| {
            let bs = (dl.leds / 8).max(1);
            let blk = (i / bs) as u32 + d as u32 * 257;
            let r = hash01(blk, tick);
            if r > 0.8 {
                let pick = if hash01(blk, tick ^ 0xAAAA) > 0.5 {
                    glitch
                } else {
                    accent
                };
                scale(pick, 0.9)
            } else if r < 0.06 {
                scale(base, 0.08)
            } else {
                scale(base, 0.35 + 0.2 * hash01(blk, tick ^ 0x5555))
            }
        });
    }

    fn max_speed_mul(&self) -> f32 {
        3.0
    }
}

// ---- Candle --------------------------------------------------------------------------------

struct Candle {
    color: Color,
}

impl Effect for Candle {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let col = self.color;
        each_dev(layout, out, |d, _, buf| {
            let df = d as f32;
            let l = 0.55
                + 0.45
                    * (0.5 * noise(t * 4.1 + df * 9.0, 31)
                        + 0.3 * noise(t * 9.7 + df * 3.0, 32)
                        + 0.2 * noise(t * 17.3 + df, 33));
            for (i, px) in buf.iter_mut().enumerate() {
                let local = l * (0.9 + 0.1 * noise(t * 6.0 + i as f32 * 0.9 + df * 4.0, 34));
                *px = scale(col, 0.2 + 0.8 * local);
            }
        });
    }
}

// ---- Fireworks -----------------------------------------------------------------------------

struct Fireworks {
    colors: [Color; 3],
}

#[derive(Clone, Copy)]
struct Burst {
    center: f32,
    radius: f32,
    fade: f32,
    core: f32,
    color: Color,
}

impl Effect for Fireworks {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        const SLOT: f32 = 1.7;
        let t = secs(t);
        let s = (t / SLOT).floor() as usize;
        let colors = self.colors;
        each_dev(layout, out, |d, dl, buf| {
            let burst = |slot: usize| -> Option<Burst> {
                let age = t - slot as f32 * SLOT - h(slot, d * 13 + 2) * 0.5;
                if !(0.0..=2.2).contains(&age) {
                    return None;
                }
                Some(Burst {
                    center: 0.1 + 0.8 * h(slot, d * 13 + 3),
                    radius: age * 0.45,
                    fade: (-age * 1.8).exp(),
                    core: (-age * 8.0).exp(),
                    color: colors[(h(slot, d * 13 + 4) * 3.0) as usize % 3],
                })
            };
            let b0 = burst(s);
            let b1 = if s > 0 { burst(s - 1) } else { None };
            let w = 0.07_f32.max(min_w(dl));
            for (i, px) in buf.iter_mut().enumerate() {
                let u = dl.u[i];
                let mut c = Color::BLACK;
                for b in [b0, b1].into_iter().flatten() {
                    let dist = (u - b.center).abs();
                    let k = bump(dist, b.radius, w) * b.fade + 0.9 * bump(dist, 0.0, 0.04) * b.core;
                    c = brighten(c, scale(b.color, k));
                }
                *px = c;
            }
        });
    }
}

// ---- Team Split ----------------------------------------------------------------------------

struct TeamSplit {
    a: Color,
    b: Color,
}

impl Effect for TeamSplit {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let pulse = 0.92 + 0.08 * (TAU * secs(t) / 4.0).sin();
        let (a, b) = (self.a, self.b);
        let devices = layout.devices.len();
        paint(layout, out, |d, dl, i| {
            // Several devices: the first half of the list is team A. One device: split its LEDs.
            let c = if devices >= 2 {
                if d * 2 < devices {
                    a
                } else {
                    b
                }
            } else {
                lerp(a, b, smooth((dl.u[i] - 0.5) / 0.06 + 0.5))
            };
            scale(c, pulse)
        });
    }
}

// ---- Flashbang -----------------------------------------------------------------------------

struct Flashbang {
    flash: Color,
    tint: Color,
}

impl Effect for Flashbang {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        // 9 s cycle: full white for 0.9 s, a slow 4.5 s fade, then a dim idle.
        let a = fract(secs(t) / 9.0) * 9.0;
        let level = if a < 0.9 {
            1.0
        } else {
            let x = ((a - 0.9) / 4.5).min(1.0);
            (1.0 - x).powf(2.2)
        };
        fill(layout, out, lerp(scale(self.tint, 0.06), self.flash, level));
    }
}
