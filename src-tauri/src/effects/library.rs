//! The effects. Each is a pure function of effect time `t` (seconds, already speed scaled).

use std::f32::consts::TAU;
use std::time::Duration;

use super::color::{hsv, lerp, noise, palette, scale, smooth, to_hsv};
use super::{Effect, Frame, Layout};
use crate::model::Color;

/// Instantiate an effect with its resolved color slots.
pub fn create(id: &str, colors: Vec<Color>) -> Option<Box<dyn Effect>> {
    let c = |i: usize| colors.get(i).copied().unwrap_or(Color::BLACK);
    Some(match id {
        "neon" => Box::new(Neon::new(c(0))),
        "neon_pulse" => Box::new(NeonPulse {
            a: neonize(c(0)),
            b: neonize(c(1)),
        }),
        "breathing" => Box::new(Breathing { color: c(0) }),
        "color_cycle" => Box::new(ColorCycle),
        "rainbow_wave" => Box::new(RainbowWave),
        "comet" => Box::new(Comet {
            head: c(0),
            tail: c(1),
        }),
        "fire" => Box::new(Fire {
            base: c(0),
            tip: c(1),
        }),
        "aurora" => Box::new(Aurora { colors }),
        "static_gradient" => Box::new(StaticGradient { a: c(0), b: c(1) }),
        _ => {
            if let Some(e) = super::extra::create(id, &colors) {
                return Some(e);
            }
            // reactive effects are registered below
            return super::audio::reactive::create(id, &colors);
        }
    })
}

#[inline]
fn secs(t: Duration) -> f32 {
    t.as_secs_f32()
}

/// Push saturation and value up so the color glows; near-white colors stay white.
fn neonize(c: Color) -> Color {
    let (h, s, _) = to_hsv(c);
    hsv(h, if s < 0.15 { s } else { s.max(0.9) }, 1.0)
}

/// Run `f(device_index, led_index, u)` over every LED.
#[inline]
pub(super) fn each_led(
    layout: &Layout,
    out: &mut Frame,
    mut f: impl FnMut(usize, usize, f32) -> Color,
) {
    for (d, (dl, (_, buf))) in layout.devices.iter().zip(out.iter_mut()).enumerate() {
        for (i, px) in buf.iter_mut().enumerate().take(dl.leds) {
            *px = f(d, i, dl.u[i]);
        }
    }
}

// ---- Neon ----------------------------------------------------------------------------------

struct Neon {
    h: f32,
    s: f32,
}

impl Neon {
    fn new(c: Color) -> Self {
        let (h, s, _) = to_hsv(c);
        Self {
            h,
            s: if s < 0.15 { s } else { s.max(0.9) },
        }
    }
}

impl Effect for Neon {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let (h, s) = (self.h, self.s);
        each_led(layout, out, |d, _, u| {
            let lane = d as u32 * 3;
            let shimmer = noise(t * 0.35 + u * 2.0 + d as f32 * 7.0, lane + 1);
            let drift = (noise(t * 0.2 + u * 1.3, lane + 2) - 0.5) * 0.02;
            hsv(h + drift, s, 0.85 + 0.15 * shimmer)
        });
    }
}

// ---- Neon Pulse ----------------------------------------------------------------------------

struct NeonPulse {
    a: Color,
    b: Color,
}

impl Effect for NeonPulse {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        // One cycle (a -> b -> a) takes 6 s; brightest at the pure colors, dimmest between.
        let phase = secs(t) / 6.0;
        let m = 0.5 - 0.5 * (phase * TAU).cos();
        let level = 0.3 + 0.7 * (2.0 * m - 1.0).abs();
        let c = scale(lerp(self.a, self.b, smooth(m)), level);
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Breathing -----------------------------------------------------------------------------

struct Breathing {
    color: Color,
}

impl Effect for Breathing {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let phase = secs(t) / 4.0;
        let b = (0.5 - 0.5 * (phase * TAU).cos()).powf(1.6);
        let c = scale(self.color, 0.06 + 0.94 * b);
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Color Cycle ---------------------------------------------------------------------------

struct ColorCycle;

impl Effect for ColorCycle {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let c = hsv(secs(t) / 12.0, 1.0, 1.0);
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Rainbow Wave --------------------------------------------------------------------------

struct RainbowWave;

impl Effect for RainbowWave {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let shift = secs(t) / 6.0;
        each_led(layout, out, |_, _, u| hsv(u - shift, 1.0, 1.0));
    }
}

// ---- Comet ---------------------------------------------------------------------------------

struct Comet {
    head: Color,
    tail: Color,
}

impl Effect for Comet {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let phase = secs(t) / 2.4;
        let phase = phase - phase.floor();
        let faint = scale(self.tail, 0.04);
        for (dl, (_, buf)) in layout.devices.iter().zip(out.iter_mut()) {
            for span in &dl.zones {
                let len = span.len as f32;
                if span.len == 0 {
                    continue;
                }
                let tail_len = (len * 0.45).max(3.0);
                let head = phase * (len + tail_len + 1.0) - 1.0;
                for i in 0..span.len {
                    let d = head - i as f32;
                    let k = if d < -1.0 || d > tail_len {
                        0.0
                    } else if d < 0.0 {
                        1.0 + d
                    } else {
                        let x = 1.0 - d / tail_len;
                        x * x
                    };
                    buf[span.start + i] = if k <= 0.0 {
                        faint
                    } else {
                        scale(lerp(self.tail, self.head, k), 0.04 + 0.96 * k)
                    };
                }
            }
        }
    }
}

// ---- Fire ----------------------------------------------------------------------------------

struct Fire {
    base: Color,
    tip: Color,
}

impl Effect for Fire {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let (base, tip) = (self.base, self.tip);
        let ember = scale(base, 0.12);
        each_led(layout, out, |d, i, _| {
            let x = i as f32 * 1.7 + d as f32 * 13.3;
            let h = 0.6 * noise(t * 3.2 + x, 10) + 0.4 * noise(t * 7.1 + x * 1.9, 11);
            let h = (h * 1.15).clamp(0.0, 1.0);
            if h < 0.5 {
                lerp(ember, base, h * 2.0)
            } else {
                lerp(base, tip, (h - 0.5) * 2.0)
            }
        });
    }
}

// ---- Aurora --------------------------------------------------------------------------------

struct Aurora {
    colors: Vec<Color>,
}

impl Effect for Aurora {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let t = secs(t);
        let colors = &self.colors;
        each_led(layout, out, |d, _, u| {
            let x = u * 0.9 + t * 0.04 + 0.15 * (t * 0.21 + u * 3.0 + d as f32).sin();
            let glow = 0.55 + 0.45 * noise(t * 0.15 + u * 2.5 + d as f32 * 5.0, 5);
            scale(palette(colors, x, true), glow)
        });
    }
}

// ---- Static Gradient -----------------------------------------------------------------------

struct StaticGradient {
    a: Color,
    b: Color,
}

impl Effect for StaticGradient {
    fn render(&mut self, _t: Duration, layout: &Layout, out: &mut Frame) {
        let (a, b) = (self.a, self.b);
        each_led(layout, out, |_, _, u| lerp(a, b, u));
    }

    fn animated(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::{create as make, DeviceLayout, EffectParams};
    use super::*;
    use crate::model::DeviceId;

    fn layout() -> Layout {
        Layout {
            devices: vec![
                DeviceLayout::linear(DeviceId::new("mock", "a"), "mock", &[10, 12]),
                DeviceLayout::linear(DeviceId::new("mock", "b"), "mock", &[16]),
                DeviceLayout::linear(DeviceId::new("mock", "c"), "mock", &[1]),
            ],
        }
    }

    const IDS: &[&str] = &[
        "neon",
        "neon_pulse",
        "breathing",
        "color_cycle",
        "rainbow_wave",
        "comet",
        "fire",
        "aurora",
        "static_gradient",
        "heartbeat",
        "strobe",
        "scanner",
        "police_siren",
        "lightning",
        "rain",
        "plasma",
        "lava_lamp",
        "waves",
        "twinkle",
        "meteor",
        "ripple",
        "tachometer",
        "radar",
        "glitch",
        "candle",
        "fireworks",
        "team_split",
        "flashbang",
    ];

    fn render(id: &str, t_ms: u64) -> Frame {
        let l = layout();
        let mut e = make(id, &EffectParams::default()).unwrap();
        let mut f = l.blank_frame();
        e.render(Duration::from_millis(t_ms), &l, &mut f);
        f
    }

    #[test]
    fn every_effect_is_deterministic_and_fills_every_led() {
        for id in IDS {
            for t in [0, 133, 2_000, 61_234, 3_600_000] {
                let a = render(id, t);
                let b = render(id, t);
                assert_eq!(a, b, "{id} at {t} ms");
                assert_eq!(a.len(), 3);
                assert_eq!(a[0].1.len(), 22);
                assert_eq!(a[1].1.len(), 16);
                assert_eq!(a[2].1.len(), 1);
            }
        }
    }

    #[test]
    fn rendering_does_not_depend_on_history() {
        // The same instance rendered at t after other times equals a fresh instance.
        let l = layout();
        for id in IDS {
            let mut e = make(id, &EffectParams::default()).unwrap();
            let mut f = l.blank_frame();
            e.render(Duration::from_secs(7), &l, &mut f);
            e.render(Duration::from_millis(1234), &l, &mut f);
            assert_eq!(f, render(id, 1234), "{id}");
        }
    }

    #[test]
    fn animated_effects_change_and_static_does_not() {
        for id in IDS {
            let a = render(id, 0);
            let b = render(id, 1_500);
            if *id == "static_gradient" {
                assert_eq!(a, b);
                assert!(!make(id, &EffectParams::default()).unwrap().animated());
            } else {
                assert_ne!(a, b, "{id} should move");
                assert!(make(id, &EffectParams::default()).unwrap().animated());
            }
        }
    }

    #[test]
    fn every_catalog_effect_is_covered_by_the_list_above() {
        for e in super::super::catalog() {
            if e.id.starts_with("reactive_") {
                continue; // covered by the audio module's own tests
            }
            assert!(IDS.contains(&e.id.as_str()), "{} missing from IDS", e.id);
        }
    }

    #[test]
    fn no_panic_on_any_led_count() {
        for n in [0usize, 1, 2, 3, 1000] {
            let zones: Vec<usize> = if n == 0 { vec![] } else { vec![n] };
            let l = Layout {
                devices: vec![
                    DeviceLayout::linear(DeviceId::new("mock", "x"), "mock", &zones),
                    DeviceLayout::linear(
                        DeviceId::new("mock", "y"),
                        "mock",
                        &[n.div_ceil(2), n / 2],
                    ),
                ],
            };
            for id in IDS {
                let mut e = make(id, &EffectParams::default()).unwrap();
                for t in [0u64, 1, 777, 123_456, 7_200_000] {
                    let mut f = l.blank_frame();
                    e.render(Duration::from_millis(t), &l, &mut f);
                    assert_eq!(f[0].1.len(), n, "{id}");
                }
            }
        }
    }

    #[test]
    fn effects_respect_their_colors() {
        // Painting with a pure red must not leak green or blue in effects that use one color.
        let red = EffectParams {
            colors: vec![Color::new(255, 0, 0)],
            ..EffectParams::default()
        };
        let l = layout();
        for id in ["heartbeat", "strobe", "scanner", "candle", "rain"] {
            let mut e = make(id, &red).unwrap();
            for t in [0u64, 400, 1_500, 2_300] {
                let mut f = l.blank_frame();
                e.render(Duration::from_millis(t), &l, &mut f);
                for dev in &f {
                    for px in &dev.1 {
                        let max_other = if id == "scanner" || id == "rain" {
                            140
                        } else {
                            0
                        };
                        assert!(px.g <= max_other && px.b <= max_other, "{id}: {px:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn strobe_declares_a_flash_cap() {
        let e = make("strobe", &EffectParams::default()).unwrap();
        assert!(e.max_speed_mul() * super::super::extra::STROBE_BASE_HZ <= 8.0 + 1e-4);
        // Natural rate: 3 flashes in the first second of effect time.
        let l = layout();
        let mut on = 0;
        let mut was = false;
        for ms in (0..1000).step_by(5) {
            let mut f = l.blank_frame();
            let mut e = make("strobe", &EffectParams::default()).unwrap();
            e.render(Duration::from_millis(ms), &l, &mut f);
            let now = f[0].1[0] != Color::BLACK;
            if now && !was {
                on += 1;
            }
            was = now;
        }
        assert_eq!(on, 3);
    }

    #[test]
    fn team_split_halves() {
        let l = layout();
        let mut f = l.blank_frame();
        make("team_split", &EffectParams::default())
            .unwrap()
            .render(Duration::ZERO, &l, &mut f);
        // Three devices: first two are team A (red), the last is team B (blue).
        assert!(f[0].1[0].r > f[0].1[0].b && f[1].1[0].r > f[1].1[0].b);
        assert!(f[2].1[0].b > f[2].1[0].r);
        // One device: LED halves.
        let one = Layout {
            devices: vec![DeviceLayout::linear(
                DeviceId::new("mock", "a"),
                "mock",
                &[20],
            )],
        };
        let mut g = one.blank_frame();
        make("team_split", &EffectParams::default())
            .unwrap()
            .render(Duration::ZERO, &one, &mut g);
        assert!(g[0].1[0].r > g[0].1[0].b && g[0].1[19].b > g[0].1[19].r);
    }

    #[test]
    fn tachometer_fills_and_flashes_red() {
        let early = render("tachometer", 1_000)[1].1.clone();
        let late = render("tachometer", 3_500)[1].1.clone();
        let lit = |v: &[Color]| {
            v.iter()
                .filter(|c| u32::from(c.r) + u32::from(c.g) > 150)
                .count()
        };
        assert!(lit(&late) > lit(&early));
        // 4.2 s is inside the redline window: the whole bar is red or dark.
        let red = render("tachometer", 4_100)[1].1.clone();
        assert!(red.iter().all(|c| c.g == 0 && c.b == 0));
    }

    #[test]
    fn flashbang_peaks_white_then_fades() {
        let peak = render("flashbang", 300)[1].1[3];
        let late = render("flashbang", 4_500)[1].1[3];
        let idle = render("flashbang", 8_000)[1].1[3];
        assert_eq!(peak, Color::new(255, 255, 255));
        assert!(late.r < 255 && late.r > idle.r);
        assert!(idle.r < 30);
    }

    #[test]
    fn gradient_hits_both_ends() {
        let f = render("static_gradient", 0);
        let px = &f[1].1;
        assert_eq!(px[0], Color::new(255, 0, 170));
        assert_eq!(px[15], Color::new(0, 200, 255));
    }

    #[test]
    fn rainbow_is_continuous_across_zones() {
        let f = render("rainbow_wave", 0);
        let px = &f[0].1;
        // 22 LEDs across 2 zones: hue is monotonic over the index, no restart at the zone edge.
        let hues: Vec<f32> = px.iter().map(|c| to_hsv(*c).0).collect();
        let jumps = hues
            .windows(2)
            .filter(|w| (w[1] - w[0]).abs() > 0.2)
            .count();
        assert!(jumps <= 1, "only the 1.0 -> 0.0 wrap may jump, got {jumps}");
        assert_ne!(px[9], px[10]);
    }

    #[test]
    fn comet_has_one_bright_head_per_zone() {
        let l = layout();
        let mut e = make("comet", &EffectParams::default()).unwrap();
        let mut f = l.blank_frame();
        e.render(Duration::from_millis(1_000), &l, &mut f);
        for (d, span_idx) in [(0usize, 0usize), (0, 1), (1, 0)] {
            let s = l.devices[d].zones[span_idx];
            let z = &f[d].1[s.start..s.start + s.len];
            let max = z
                .iter()
                .map(|c| u32::from(c.r) + u32::from(c.g) + u32::from(c.b))
                .max()
                .unwrap();
            let bright = z
                .iter()
                .filter(|c| u32::from(c.r) + u32::from(c.g) + u32::from(c.b) == max)
                .count();
            assert!(max > 200 && bright == 1, "device {d} zone {span_idx}");
        }
    }

    #[test]
    fn fire_stays_warm() {
        for t in [0, 500, 4_321] {
            for c in render("fire", t)[0].1.iter() {
                assert!(c.r >= c.g && c.g >= c.b, "{c:?}");
            }
        }
    }

    #[test]
    fn neon_keeps_saturation_and_white_stays_white() {
        let l = layout();
        let p = EffectParams {
            colors: vec![Color::new(200, 40, 140)],
            ..EffectParams::default()
        };
        let mut f = l.blank_frame();
        make("neon", &p).unwrap().render(Duration::ZERO, &l, &mut f);
        assert!(f[0].1.iter().all(|c| to_hsv(*c).1 > 0.85));
        let p = EffectParams {
            colors: vec![Color::new(255, 255, 255)],
            ..EffectParams::default()
        };
        make("neon", &p).unwrap().render(Duration::ZERO, &l, &mut f);
        assert!(f[0].1.iter().all(|c| to_hsv(*c).1 < 0.2));
    }

    #[test]
    fn breathing_spans_dim_to_full() {
        let lo = render("breathing", 0)[0].1[0];
        let hi = render("breathing", 2_000)[0].1[0];
        assert!(u32::from(hi.b) > 200 && u32::from(lo.b) < 30);
    }
}
