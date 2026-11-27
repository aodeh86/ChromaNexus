//! The reactive effects: lights that follow the PC's sound output.
//!
//! Each effect reads the latest [`Levels`](super::Levels) once per frame through its
//! [`Feed`]. The first frame opens the audio feed; dropping the effect (stop or replace) lets it
//! go. Without a sound device the effect shows a static dim glow; when it hears nothing it
//! breathes a faint idle glow, so the lights never look broken.
//!
//! The game effects (Muzzle Flash, Shockwave, Rev Sync, Dread, Shimmer) key off cues the analyzer
//! finds: a high-mid crack, a deep boom, an engine pitch. Every flash is limited to three a
//! second ([`FlashGate`]) and the effect asks the runner not to speed its clock up
//! (`max_speed_mul`), so the cap holds at every speed setting.

use std::time::Duration;

use super::analysis::BANDS;
use super::{Feed, Levels, Status};
use crate::effects::color::{hash01, hsv, lerp, palette, scale, smooth, to_hsv};
use crate::effects::library::each_led;
use crate::effects::{Def, Effect, Frame, Layout};
use crate::model::{Color, SceneCategory};

macro_rules! described {
    ($s:literal) => {
        concat!(
            $s,
            " Listens to your PC's sound output only while a Reactive scene is on. Nothing is recorded."
        )
    };
}

/// Catalog entries, appended to the effect catalog.
pub(in crate::effects) const DEFS: &[Def] = &[
    Def {
        id: "reactive_beat_pulse",
        name: "Beat Pulse",
        description: described!("Every light flashes on the beat of whatever your PC is playing."),
        labels: &["Flash", "Idle"],
        colors: &[(255, 0, 170), (40, 0, 110)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_spectrum_bars",
        name: "Spectrum Bars",
        description: described!(
            "Bass to treble spread along each device, rising and falling with the music."
        ),
        labels: &["Low", "High"],
        colors: &[(0, 229, 255), (255, 0, 170)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_bass_hit",
        name: "Bass Hit",
        description: described!("Bass makes the lights swell bright and push their color."),
        labels: &["Color"],
        colors: &[(0, 140, 255)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_volume_meter",
        name: "Volume Meter",
        description: described!("A level meter along each device, green to yellow to red."),
        labels: &[],
        colors: &[],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_muzzle_flash",
        name: "Muzzle Flash",
        description: described!(
            "Gunfire and other sharp cracks flash the lights for a split second. Voices and footsteps are ignored, and flashes are limited to three a second."
        ),
        labels: &["Flash", "Base"],
        colors: &[(255, 255, 255), (10, 20, 60)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_shockwave",
        name: "Shockwave",
        description: described!(
            "Loud, deep bass hits like explosions send a ring of light outward along each device, with a low glow under sustained rumble."
        ),
        labels: &["Ring", "Base"],
        colors: &[(255, 120, 20), (60, 10, 90)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_rev_sync",
        name: "Rev Sync",
        description: described!(
            "A rev counter that follows the pitch of an engine, flashing at the limiter at most twice a second."
        ),
        labels: &["Low", "Mid", "Top"],
        colors: &[(0, 255, 60), (255, 220, 0), (255, 0, 0)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_dread",
        name: "Dread",
        description: described!(
            "A dim, slow breathing glow that flashes when a sudden loud sound breaks the quiet, then fades over a second."
        ),
        labels: &["Scare", "Base"],
        colors: &[(255, 0, 0), (40, 0, 6)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
    Def {
        id: "reactive_shimmer",
        name: "Shimmer",
        description: described!(
            "Sparkles that get busier with high-pitched sound, over a soft glow that swells with deep bass."
        ),
        labels: &["Spark A", "Spark B", "Glow"],
        colors: &[(150, 60, 255), (40, 120, 255), (70, 30, 150)],
        animated: true,
        hw: &[],
        category: Some(SceneCategory::Reactive),
    },
];

/// Instantiate a reactive effect on the live audio feed.
pub fn create(id: &str, colors: &[Color]) -> Option<Box<dyn Effect>> {
    build(id, colors, Feed::live())
}

/// Instantiate a reactive effect on a given feed.
pub fn build(id: &str, colors: &[Color], feed: Feed) -> Option<Box<dyn Effect>> {
    let c = |i: usize, d: Color| colors.get(i).copied().unwrap_or(d);
    Some(match id {
        "reactive_beat_pulse" => Box::new(BeatPulse {
            ear: Ear::new(feed),
            flash: c(0, Color::new(255, 0, 170)),
            idle: c(1, Color::new(40, 0, 110)),
        }),
        "reactive_spectrum_bars" => Box::new(SpectrumBars {
            ear: Ear::new(feed),
            low: c(0, Color::new(0, 229, 255)),
            high: c(1, Color::new(255, 0, 170)),
        }),
        "reactive_bass_hit" => Box::new(BassHit {
            ear: Ear::new(feed),
            color: c(0, Color::new(0, 140, 255)),
        }),
        "reactive_volume_meter" => Box::new(VolumeMeter {
            ear: Ear::new(feed),
            hold: 0.0,
            hold_age: 0.0,
        }),
        "reactive_muzzle_flash" => Box::new(MuzzleFlash {
            ear: Ear::new(feed),
            gate: FlashGate::new(MIN_FLASH_GAP),
            flash: c(0, Color::new(255, 255, 255)),
            base: c(1, Color::new(10, 20, 60)),
            glare: 0.0,
        }),
        "reactive_shockwave" => Box::new(Shockwave {
            ear: Ear::new(feed),
            gate: FlashGate::new(MIN_FLASH_GAP),
            ring: c(0, Color::new(255, 120, 20)),
            base: c(1, Color::new(60, 10, 90)),
            rings: [None; 3],
        }),
        "reactive_rev_sync" => Box::new(RevSync {
            ear: Ear::new(feed),
            gate: FlashGate::new(MIN_FLASH_GAP),
            colors: [
                c(0, Color::new(0, 255, 60)),
                c(1, Color::new(255, 220, 0)),
                c(2, Color::new(255, 0, 0)),
            ],
            target: 0.0,
            hold: 0.0,
            fill: 0.0,
            limiter: false,
            flash_on: false,
        }),
        "reactive_dread" => Box::new(Dread {
            ear: Ear::new(feed),
            gate: FlashGate::new(1.0),
            scare: c(0, Color::new(255, 0, 0)),
            base: c(1, Color::new(40, 0, 6)),
            quiet: None,
            glare: 0.0,
        }),
        "reactive_shimmer" => Box::new(Shimmer {
            ear: Ear::new(feed),
            sparks: [
                c(0, Color::new(150, 60, 255)),
                c(1, Color::new(40, 120, 255)),
            ],
            glow: c(2, Color::new(70, 30, 150)),
        }),
        _ => return None,
    })
}

/// Flashes per second never exceed 3: events closer than this (seconds) are dropped.
const MIN_FLASH_GAP: f32 = 0.34;

/// Lets an event through at most once per `gap` seconds of effect time. With the clock capped at
/// real time (`max_speed_mul` 1) that bounds the real flash rate too.
struct FlashGate {
    gap: f32,
    last: f32,
}

impl FlashGate {
    fn new(gap: f32) -> Self {
        Self { gap, last: -100.0 }
    }

    fn allow(&mut self, t: f32) -> bool {
        // A clock that went backwards (a restart) starts a fresh window.
        if t < self.last || t - self.last >= self.gap {
            self.last = t;
            true
        } else {
            false
        }
    }
}

/// What an effect needs each frame: the levels, the time step and a decaying beat flash.
struct Ear {
    feed: Feed,
    last_t: Option<f32>,
    seen_seq: Option<u32>,
    seen_crack: Option<u32>,
    seen_boom: Option<u32>,
    beat: f32,
}

/// One frame of input.
struct Heard {
    lv: Levels,
    dt: f32,
    t: f32,
    /// 1 right after a beat, decaying over about a quarter second.
    beat: f32,
    /// Strength of a crack heard since the last frame, 0 if none.
    crack: f32,
    /// Strength of a boom heard since the last frame, 0 if none.
    boom: f32,
}

impl Heard {
    /// 0..1 phase of the idle breathing.
    fn breath(&self) -> f32 {
        ((self.glow() - 0.07) / 0.05).clamp(0.0, 1.0)
    }

    /// Floor brightness: a faint breathing glow when idle, a steady dim one without a device.
    fn glow(&self) -> f32 {
        match self.lv.status {
            Status::Active => 0.07 + 0.05 * (0.5 - 0.5 * (self.t * 0.9).cos()),
            _ => 0.22,
        }
    }

    /// No audio to react to (no device, or the feed is not up yet).
    fn deaf(&self) -> bool {
        self.lv.status != Status::Active
    }
}

impl Ear {
    fn new(feed: Feed) -> Self {
        Self {
            feed,
            last_t: None,
            seen_seq: None,
            seen_crack: None,
            seen_boom: None,
            beat: 0.0,
        }
    }

    fn listen(&mut self, t: Duration) -> Heard {
        let lv = self.feed.levels();
        let t = t.as_secs_f32();
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, 0.25));
        self.last_t = Some(t);
        // Beats that happened before this effect started do not flash.
        let seen = *self.seen_seq.get_or_insert(lv.beat_seq);
        if lv.beat_seq != seen {
            self.beat = self.beat.max(0.55 + 0.45 * lv.beat_strength);
            self.seen_seq = Some(lv.beat_seq);
        }
        self.beat *= (-dt / 0.2).exp();
        // Cracks and booms that happened before the effect started are ignored too.
        let seen = *self.seen_crack.get_or_insert(lv.crack_seq);
        let crack = if lv.crack_seq != seen {
            self.seen_crack = Some(lv.crack_seq);
            lv.crack_strength.max(0.05)
        } else {
            0.0
        };
        let seen = *self.seen_boom.get_or_insert(lv.boom_seq);
        let boom = if lv.boom_seq != seen {
            self.seen_boom = Some(lv.boom_seq);
            lv.boom_strength.max(0.05)
        } else {
            0.0
        };
        Heard {
            lv,
            dt,
            t,
            beat: self.beat,
            crack,
            boom,
        }
    }
}

// ---- Beat Pulse ----------------------------------------------------------------------------

struct BeatPulse {
    ear: Ear,
    flash: Color,
    idle: Color,
}

impl Effect for BeatPulse {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let rest = scale(
            self.idle,
            if h.deaf() {
                0.5
            } else {
                0.4 + 0.2 * h.breath()
            },
        );
        let c = lerp(rest, self.flash, smooth(h.beat));
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Spectrum Bars -------------------------------------------------------------------------

struct SpectrumBars {
    ear: Ear,
    low: Color,
    high: Color,
}

impl Effect for SpectrumBars {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let floor = h.glow() * 0.5;
        let (low, high) = (self.low, self.high);
        let bands = h.lv.bands;
        let deaf = h.deaf();
        each_led(layout, out, |_, _, u| {
            let v = if deaf { 0.0 } else { band_at(&bands, u) };
            let k = floor + (1.0 - floor) * v.powf(0.8);
            scale(lerp(low, high, u), k)
        });
    }
}

/// Spectrum value at position `u` (0..=1 across the device), interpolated between bands.
fn band_at(bands: &[f32; BANDS], u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0) * (BANDS - 1) as f32;
    let i = (x.floor() as usize).min(BANDS - 2);
    let f = x - i as f32;
    bands[i] * (1.0 - f) + bands[i + 1] * f
}

// ---- Bass Hit ------------------------------------------------------------------------------

struct BassHit {
    ear: Ear,
    color: Color,
}

impl Effect for BassHit {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let (hue, sat, _) = to_hsv(self.color);
        let punch = if h.deaf() {
            0.0
        } else {
            (h.lv.bass * 1.25)
                .clamp(0.0, 1.0)
                .powf(1.4)
                .max(h.beat * 0.9)
        };
        let glow = h.glow();
        let v = glow + (1.0 - glow) * punch;
        let c = scale(hsv(hue + 0.12 * punch, sat, 1.0), v);
        each_led(layout, out, |_, _, _| c);
    }
}

// ---- Volume Meter --------------------------------------------------------------------------

struct VolumeMeter {
    ear: Ear,
    hold: f32,
    hold_age: f32,
}

impl Effect for VolumeMeter {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let fill = if h.deaf() {
            0.0
        } else {
            (h.lv.level * 1.15).clamp(0.0, 1.0)
        };
        // Peak marker: holds for a moment, then falls.
        if fill >= self.hold {
            self.hold = fill;
            self.hold_age = 0.0;
        } else {
            self.hold_age += h.dt;
            if self.hold_age > 0.6 {
                self.hold = (self.hold - h.dt * 0.6).max(fill);
            }
        }
        let (hold, deaf, glow) = (self.hold, h.deaf(), h.glow());
        each_led(layout, out, |_, _, u| {
            let base = meter_color(u);
            if deaf {
                return scale(base, 0.25 * smooth(1.0 - u).max(0.2));
            }
            let lit = ((fill - u) / 0.05 + 0.5).clamp(0.0, 1.0);
            let mut k = glow * 0.5 + (1.0 - glow * 0.5) * lit;
            if hold > 0.03 && (u - hold).abs() < 0.04 {
                k = k.max(0.9);
            }
            scale(base, k)
        });
    }
}

/// Green at the low end through yellow to red at the top.
fn meter_color(u: f32) -> Color {
    let k = smooth(((u - 0.55) / 0.4).clamp(0.0, 1.0));
    hsv(0.333 * (1.0 - k), 1.0, 1.0)
}

// ---- Muzzle Flash --------------------------------------------------------------------------

struct MuzzleFlash {
    ear: Ear,
    gate: FlashGate,
    flash: Color,
    base: Color,
    /// 1 at a flash, falling to 0 in about 80 ms.
    glare: f32,
}

impl Effect for MuzzleFlash {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        self.glare = (self.glare - h.dt / 0.08).max(0.0);
        if !h.deaf() && h.crack > 0.0 && self.gate.allow(h.t) {
            self.glare = 0.65 + 0.35 * h.crack;
        }
        let rest = scale(
            self.base,
            if h.deaf() {
                0.5
            } else {
                0.4 + 0.2 * h.breath()
            },
        );
        let c = lerp(rest, self.flash, self.glare);
        each_led(layout, out, |_, _, _| c);
    }

    fn max_speed_mul(&self) -> f32 {
        1.0
    }
}

// ---- Shockwave -----------------------------------------------------------------------------

/// How long a ring lives (seconds).
const RING_LIFE: f32 = 0.75;

struct Shockwave {
    ear: Ear,
    gate: FlashGate,
    ring: Color,
    base: Color,
    /// (age in seconds, strength) of the rings in flight. Three fit: the gate allows 3 a second
    /// and a ring lives under a second.
    rings: [Option<(f32, f32)>; 3],
}

impl Effect for Shockwave {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        for slot in &mut self.rings {
            if let Some((age, _)) = slot {
                *age += h.dt;
                if *age > RING_LIFE {
                    *slot = None;
                }
            }
        }
        if !h.deaf() && h.boom > 0.0 && self.gate.allow(h.t) {
            let new = Some((0.0, h.boom.clamp(0.0, 1.0)));
            if let Some(free) = self.rings.iter_mut().find(|s| s.is_none()) {
                *free = new;
            } else {
                // Cannot happen with the gate, but never lose the newest ring.
                self.rings[0] = new;
            }
        }
        // Sustained bass: a soft, slowly swaying glow in the ring color.
        let rumble = if h.deaf() {
            0.0
        } else {
            smooth(((h.lv.bass - 0.35) / 0.5).clamp(0.0, 1.0))
        };
        let sway = 0.85 + 0.15 * (h.t * 2.3).sin();
        let rest = scale(
            self.base,
            if h.deaf() {
                0.5
            } else {
                0.4 + 0.2 * h.breath()
            },
        );
        let rest = lerp(rest, scale(self.ring, 0.6), 0.4 * rumble * sway);
        let (ring, rings) = (self.ring, self.rings);
        each_led(layout, out, |d, _, u| {
            let n = layout.devices[d].leds;
            let min_w = if n > 1 { 1.5 / (n - 1) as f32 } else { 1.0 };
            let mut v = 0.0f32;
            for (age, s) in rings.iter().flatten() {
                let x = (age / RING_LIFE).clamp(0.0, 1.0);
                // Fast out of the middle, slowing towards the ends; thinner and dimmer with age.
                let radius = (0.3 + 0.7 * s) * (1.0 - (1.0 - x) * (1.0 - x));
                let fade = (1.0 - x).powf(1.5) * (0.45 + 0.55 * s);
                let w = (0.07 + 0.05 * s).max(min_w);
                let d = ((u - 0.5).abs() - radius) / w;
                v = v.max(fade * (-d * d).exp());
            }
            lerp(rest, ring, v)
        });
    }

    fn max_speed_mul(&self) -> f32 {
        1.0
    }
}

// ---- Rev Sync ------------------------------------------------------------------------------

/// Lowest and highest engine pitch the meter spans (Hz).
const REV_LO: f32 = 80.0;
const REV_HI: f32 = 400.0;

struct RevSync {
    ear: Ear,
    gate: FlashGate,
    colors: [Color; 3],
    /// Where the bar is heading (0..1) and how long the last tone is still trusted (seconds).
    target: f32,
    hold: f32,
    fill: f32,
    /// Bar is at the limiter (with hysteresis).
    limiter: bool,
    flash_on: bool,
}

impl Effect for RevSync {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        if !h.deaf() && h.lv.pitch > 0.0 {
            self.target = ((h.lv.pitch - REV_LO) / (REV_HI - REV_LO)).clamp(0.0, 1.0);
            self.hold = 0.3;
        } else {
            self.hold -= h.dt;
            if self.hold <= 0.0 {
                self.target = 0.0;
            }
        }
        let tau = if self.target > self.fill { 0.1 } else { 0.35 };
        self.fill += (self.target - self.fill) * (1.0 - (-h.dt / tau).exp());
        if self.fill > 0.93 {
            self.limiter = true;
        } else if self.fill < 0.85 {
            self.limiter = false;
        }
        // At the limiter the bar flashes twice a second; each new flash passes the gate.
        let want = self.limiter && (h.t * 2.0).fract() < 0.45;
        if !want {
            self.flash_on = false;
        } else if !self.flash_on {
            self.flash_on = self.gate.allow(h.t);
        }
        let (cols, fill, flash) = (self.colors, self.fill, self.flash_on);
        let (deaf, floor) = (h.deaf(), h.glow() * 0.5);
        each_led(layout, out, |_, _, u| {
            let base = palette(&cols, u, false);
            if deaf {
                return scale(base, 0.25 * smooth(1.0 - u).max(0.2));
            }
            if flash {
                return cols[2];
            }
            let lit = ((fill - u) / 0.05 + 0.5).clamp(0.0, 1.0);
            scale(base, floor + (1.0 - floor) * lit)
        });
    }

    fn max_speed_mul(&self) -> f32 {
        1.0
    }
}

// ---- Dread ---------------------------------------------------------------------------------

struct Dread {
    ear: Ear,
    gate: FlashGate,
    scare: Color,
    base: Color,
    /// Slow average of the loudness: what "quiet" currently means.
    quiet: Option<f32>,
    /// 1 at a scare, falling to 0 over a second.
    glare: f32,
}

impl Effect for Dread {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        self.glare = (self.glare - h.dt / 1.0).max(0.0);
        if h.deaf() {
            self.quiet = None;
        } else {
            let level = h.lv.level;
            let quiet = *self.quiet.get_or_insert(level);
            // A jump scare: a loud sound out of relative quiet.
            if quiet < 0.4 && level > 0.35 && level - quiet > 0.3 && self.gate.allow(h.t) {
                self.glare = 1.0;
            }
            let a = 1.0 - (-h.dt / 1.5).exp();
            self.quiet = Some(quiet + (level - quiet) * a);
        }
        let breath = 0.5 - 0.5 * (h.t * 0.9).cos();
        let rest = scale(
            self.base,
            if h.deaf() { 0.75 } else { 0.55 + 0.45 * breath },
        );
        let c = lerp(rest, self.scare, smooth(self.glare));
        each_led(layout, out, |_, _, _| c);
    }

    fn max_speed_mul(&self) -> f32 {
        1.0
    }
}

// ---- Shimmer -------------------------------------------------------------------------------

/// Length of one sparkle slot (seconds): an LED sparkles at most 2.5 times a second.
const SPARK_SLOT: f32 = 0.4;

struct Shimmer {
    ear: Ear,
    sparks: [Color; 2],
    glow: Color,
}

impl Effect for Shimmer {
    fn render(&mut self, t: Duration, layout: &Layout, out: &mut Frame) {
        let h = self.ear.listen(t);
        let deaf = h.deaf();
        let treble = h.lv.bands[12..].iter().sum::<f32>() / (BANDS - 12) as f32;
        // More high-pitched sound, more LEDs sparkling at once; a few even in quiet.
        let density = if deaf {
            0.0
        } else {
            0.03 + 0.55 * (treble * 1.6).clamp(0.0, 1.0)
        };
        let bass = if deaf {
            0.0
        } else {
            smooth(((h.lv.bass - 0.3) / 0.6).clamp(0.0, 1.0))
        };
        let sway = 0.85 + 0.15 * (h.t * 1.7).sin();
        let bg = lerp(
            scale(self.sparks[0], h.glow() * 0.6),
            scale(self.glow, 0.7),
            0.5 * bass * sway,
        );
        let (sparks, now) = (self.sparks, h.t);
        each_led(layout, out, |d, i, _| {
            let key = (i + d * 65_537) as u32;
            let x = (now + hash01(key, 1) * SPARK_SLOT) / SPARK_SLOT;
            let slot = x.floor();
            let slot_id = slot as i64 as u32;
            if hash01(key, slot_id ^ 0x55) >= density {
                return bg;
            }
            let env = (std::f32::consts::PI * (x - slot)).sin().powi(4);
            let c = sparks[usize::from(hash01(key, slot_id ^ 0xA5) >= 0.5)];
            lerp(bg, c, env)
        });
    }

    fn max_speed_mul(&self) -> f32 {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::analysis::Features;
    use super::super::Shared;
    use super::*;
    use crate::effects::DeviceLayout;
    use crate::model::DeviceId;
    use std::sync::Arc;

    const IDS: &[&str] = &[
        "reactive_beat_pulse",
        "reactive_spectrum_bars",
        "reactive_bass_hit",
        "reactive_volume_meter",
        "reactive_muzzle_flash",
        "reactive_shockwave",
        "reactive_rev_sync",
        "reactive_dread",
        "reactive_shimmer",
    ];

    const GAME_IDS: &[&str] = &[
        "reactive_muzzle_flash",
        "reactive_shockwave",
        "reactive_rev_sync",
        "reactive_dread",
        "reactive_shimmer",
    ];

    fn layout() -> Layout {
        Layout {
            devices: vec![
                DeviceLayout::linear(DeviceId::new("mock", "a"), "mock", &[10, 12]),
                DeviceLayout::linear(DeviceId::new("mock", "b"), "mock", &[16]),
                DeviceLayout::linear(DeviceId::new("mock", "c"), "mock", &[1]),
            ],
        }
    }

    fn rig(id: &str) -> (Arc<Shared>, Box<dyn Effect>) {
        let s = Arc::new(Shared::new());
        let e = build(id, &[], Feed::fixed(s.clone())).unwrap();
        (s, e)
    }

    fn frame(e: &mut dyn Effect, ms: u64) -> Frame {
        let l = layout();
        let mut f = l.blank_frame();
        e.render(Duration::from_millis(ms), &l, &mut f);
        f
    }

    fn lum(c: Color) -> u32 {
        u32::from(c.r) + u32::from(c.g) + u32::from(c.b)
    }

    fn total(f: &Frame) -> u64 {
        f.iter()
            .flat_map(|(_, v)| v.iter())
            .map(|c| u64::from(lum(*c)))
            .sum()
    }

    fn feed_levels(s: &Shared, f: Features) {
        s.set_status(Status::Active);
        s.publish(&f);
    }

    #[test]
    fn descriptions_carry_the_privacy_note_and_category() {
        assert_eq!(DEFS.len(), IDS.len());
        for id in IDS {
            assert!(DEFS.iter().any(|d| d.id == *id), "{id} has a catalog entry");
        }
        for d in DEFS {
            assert!(
                d.description.ends_with(super::super::PRIVACY_NOTE),
                "{}",
                d.id
            );
            assert_eq!(d.category, Some(SceneCategory::Reactive));
            assert!(d.id.starts_with("reactive_"));
            assert_eq!(d.labels.len(), d.colors.len());
        }
    }

    #[test]
    fn every_effect_fills_every_led_without_a_device() {
        for id in IDS {
            let (_, mut e) = rig(id);
            let f = frame(&mut *e, 0);
            assert_eq!(f.len(), 3);
            assert_eq!((f[0].1.len(), f[1].1.len(), f[2].1.len()), (22, 16, 1));
            assert!(total(&f) > 0, "{id}: static fallback is visible");
            assert!(e.animated());
        }
        assert!(build("nope", &[], Feed::fixed(Arc::new(Shared::new()))).is_none());
    }

    #[test]
    fn silent_audio_gives_a_dim_but_visible_idle_glow() {
        for id in IDS {
            let (s, mut e) = rig(id);
            feed_levels(&s, Features::default());
            let a = total(&frame(&mut *e, 0));
            let b = total(&frame(&mut *e, 1_000));
            assert!(a > 0 && b > 0, "{id}");
            // Idle is much dimmer than full output.
            assert!(a < 39 * 765 / 2, "{id} idle too bright");
        }
    }

    #[test]
    fn beat_pulse_flashes_on_a_beat_and_fades() {
        let (s, mut e) = rig("reactive_beat_pulse");
        feed_levels(&s, Features::default());
        let idle = frame(&mut *e, 0)[0].1[0];
        s.publish(&Features {
            beat: true,
            beat_strength: 1.0,
            ..Features::default()
        });
        let hit = frame(&mut *e, 33)[0].1[0];
        assert!(
            hit.r > 225 && hit.g == 0 && hit.b > 150,
            "near full flash: {hit:?}"
        );
        let later = frame(&mut *e, 700)[0].1[0];
        assert!(lum(later) < lum(hit) / 2 + lum(idle), "faded");
        assert!(lum(hit) > lum(idle) * 2);
        // The same beat does not flash twice.
        let again = frame(&mut *e, 733)[0].1[0];
        assert!(lum(again) <= lum(later));
    }

    #[test]
    fn beats_from_before_the_effect_started_are_ignored() {
        let s = Arc::new(Shared::new());
        feed_levels(&s, Features::default());
        for _ in 0..5 {
            s.publish(&Features {
                beat: true,
                beat_strength: 1.0,
                ..Features::default()
            });
        }
        let mut e = build("reactive_beat_pulse", &[], Feed::fixed(s)).unwrap();
        let f = frame(&mut *e, 0);
        assert_ne!(f[0].1[0], Color::new(255, 0, 170));
    }

    #[test]
    fn spectrum_follows_the_bands_across_each_device() {
        let (s, mut e) = rig("reactive_spectrum_bars");
        let mut bands = [0.0; BANDS];
        bands[0] = 1.0;
        bands[1] = 0.8;
        feed_levels(
            &s,
            Features {
                bands,
                ..Features::default()
            },
        );
        // Let the smoothing in the analyzer be: the effect reads the bands directly.
        let f = frame(&mut *e, 0);
        for (_, px) in &f {
            if px.len() > 4 {
                assert!(
                    lum(px[0]) > lum(px[px.len() - 1]) * 4,
                    "low end lit, top dark"
                );
            }
        }
        // Moving energy to the top flips it.
        let mut hi = [0.0; BANDS];
        hi[15] = 1.0;
        s.publish(&Features {
            bands: hi,
            ..Features::default()
        });
        let f = frame(&mut *e, 33);
        let px = &f[1].1;
        assert!(lum(px[15]) > lum(px[0]) * 4);
    }

    #[test]
    fn bass_hit_brightens_and_shifts_hue() {
        let (s, mut e) = rig("reactive_bass_hit");
        feed_levels(&s, Features::default());
        let quiet = frame(&mut *e, 0)[0].1[0];
        s.publish(&Features {
            bass: 0.9,
            ..Features::default()
        });
        let loud = frame(&mut *e, 33)[0].1[0];
        assert!(lum(loud) > lum(quiet) * 3);
        let (h0, _, _) = to_hsv(Color::new(0, 140, 255));
        let (h1, _, _) = to_hsv(loud);
        assert!((h1 - h0).abs() > 0.03, "hue pushed: {h0} -> {h1}");
    }

    #[test]
    fn volume_meter_fills_green_to_red() {
        let (s, mut e) = rig("reactive_volume_meter");
        feed_levels(
            &s,
            Features {
                level: 0.4,
                ..Features::default()
            },
        );
        let f = frame(&mut *e, 0);
        let px = &f[1].1; // 16 LEDs
        let lit = px.iter().filter(|c| lum(**c) > 200).count();
        assert!((5..=8).contains(&lit), "{lit} lit at 40%");
        assert!(px[0].g > px[0].r, "bottom is green");
        feed_levels(
            &s,
            Features {
                level: 1.0,
                ..Features::default()
            },
        );
        let f = frame(&mut *e, 33);
        let px = &f[1].1;
        assert!(
            px.iter().all(|c| lum(*c) > 200),
            "full scale lights everything"
        );
        assert!(px[15].r > 200 && px[15].g < 60, "top is red: {:?}", px[15]);
        // Back to quiet: the fill drops at once, only the peak marker lingers.
        feed_levels(&s, Features::default());
        let f = frame(&mut *e, 66);
        let lit_now = f[1].1.iter().filter(|c| lum(**c) > 200).count();
        assert!(lit_now <= 3, "{lit_now}");
        let mut f = frame(&mut *e, 66);
        for ms in (100..4_000).step_by(100) {
            f = frame(&mut *e, ms);
        }
        assert_eq!(f[1].1.iter().filter(|c| lum(**c) > 200).count(), 0);
    }

    #[test]
    fn no_device_shows_a_static_fallback() {
        for id in IDS {
            let (s, mut e) = rig(id);
            s.set_status(Status::NoDevice);
            let a = frame(&mut *e, 0);
            let b = frame(&mut *e, 2_345);
            assert_eq!(a, b, "{id} stays still without a device");
            assert!(total(&a) > 0);
        }
    }

    // ---- game effects ---------------------------------------------------------------------

    use super::super::analysis::Analyzer;

    const SR: usize = 48_000;

    fn hash_noise(i: usize) -> f32 {
        let mut x = (i as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
        x ^= x >> 15;
        x = x.wrapping_mul(0x2C1B_3C6D);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297A_2D39);
        x ^= x >> 15;
        (x >> 8) as f32 / 8_388_608.0 - 1.0
    }

    /// Room tone plus `f(k)` from `at` seconds on, `secs` long.
    fn audio(secs: f32, at: f32, f: impl Fn(usize) -> f32) -> Vec<f32> {
        let start = (at * SR as f32) as usize;
        (0..(secs * SR as f32) as usize)
            .map(|i| {
                let hum = 0.01 * (std::f32::consts::TAU * 90.0 * i as f32 / SR as f32).sin();
                hum + if i >= start { f(i - start) } else { 0.0 }
            })
            .collect()
    }

    fn gunshot(k: usize) -> f32 {
        0.7 * hash_noise(k) * (-(k as f32) / (0.012 * SR as f32)).exp()
    }

    fn sine_at(hz: f32, amp: f32) -> impl Fn(usize) -> f32 {
        move |k| amp * (std::f32::consts::TAU * hz * k as f32 / SR as f32).sin()
    }

    /// Play `x` through the real analyzer into the effect at 30 frames a second. Returns the
    /// frames. The first frame is drawn in silence so earlier sounds do not count.
    fn play(e: &mut dyn Effect, s: &Shared, x: &[f32]) -> Vec<Frame> {
        let mut an = Analyzer::new(SR as u32);
        s.set_status(Status::Active);
        let mut frames = vec![frame(e, 0)];
        for (n, chunk) in x.chunks(SR / 30).enumerate() {
            an.push(chunk, |f| s.publish(f));
            frames.push(frame(e, ((n as u64 + 1) * 1000) / 30));
        }
        frames
    }

    fn peak_lum(frames: &[Frame], dev: usize) -> u32 {
        frames
            .iter()
            .flat_map(|f| f[dev].1.iter())
            .map(|c| lum(*c))
            .max()
            .unwrap()
    }

    /// Times (s) at which `lit(frame)` turns from false to true, frames 30 a second.
    fn rising_edges(frames: &[Frame], lit: impl Fn(&Frame) -> bool) -> Vec<f32> {
        let mut was = false;
        let mut out = vec![];
        for (i, f) in frames.iter().enumerate() {
            let now = lit(f);
            if now && !was {
                out.push(i as f32 / 30.0);
            }
            was = now;
        }
        out
    }

    /// No more than three in any one second.
    fn at_most_three_a_second(edges: &[f32]) -> bool {
        edges.windows(4).all(|w| w[3] - w[0] >= 1.0)
    }

    /// Publish `f` every frame for `secs` seconds and collect the frames.
    fn hammer(id: &str, f: Features, secs: u64) -> Vec<Frame> {
        let (s, mut e) = rig(id);
        feed_levels(&s, Features::default());
        let mut frames = vec![frame(&mut *e, 0)];
        for n in 1..=secs * 30 {
            s.publish(&f);
            frames.push(frame(&mut *e, n * 1000 / 30));
        }
        frames
    }

    #[test]
    fn flashing_effects_never_let_the_clock_run_faster_than_real_time() {
        for id in GAME_IDS {
            let (_, e) = rig(id);
            assert!(e.max_speed_mul() <= 1.0, "{id}");
        }
    }

    #[test]
    fn muzzle_flash_fires_on_a_crack_and_dies_in_about_80_ms() {
        let (s, mut e) = rig("reactive_muzzle_flash");
        feed_levels(&s, Features::default());
        let idle = frame(&mut *e, 0)[1].1[3];
        s.publish(&Features {
            crack: 0.9,
            ..Features::default()
        });
        let hit = frame(&mut *e, 33)[1].1[3];
        assert!(
            hit.r > 200 && hit.g > 200 && hit.b > 220,
            "white flash: {hit:?}"
        );
        let mid = frame(&mut *e, 66)[1].1[3];
        assert!(lum(mid) < lum(hit) && lum(mid) > lum(idle), "{mid:?}");
        let gone = frame(&mut *e, 133)[1].1[3];
        assert!(
            lum(gone) <= lum(idle) + 6,
            "back to the base glow: {gone:?} vs {idle:?}"
        );
        // The same crack does not flash twice.
        let again = frame(&mut *e, 166)[1].1[3];
        assert!(lum(again) <= lum(gone) + 6);
    }

    #[test]
    fn muzzle_flash_stays_calm_without_a_crack() {
        let (s, mut e) = rig("reactive_muzzle_flash");
        // Loud music, bass, treble, beats: none of it is a crack.
        feed_levels(
            &s,
            Features {
                level: 0.9,
                peak: 1.0,
                bass: 1.0,
                bands: [0.9; BANDS],
                ..Features::default()
            },
        );
        for _ in 0..5 {
            s.publish(&Features {
                beat: true,
                beat_strength: 1.0,
                level: 0.9,
                bands: [0.9; BANDS],
                ..Features::default()
            });
        }
        let mut peak = 0;
        for ms in (0..3_000).step_by(33) {
            peak = peak.max(lum(frame(&mut *e, ms)[1].1[3]));
        }
        assert!(peak < 90, "never brighter than the dim base: {peak}");
    }

    #[test]
    fn muzzle_flash_hears_gunfire_but_not_clicks_or_voices() {
        let (s, mut e) = rig("reactive_muzzle_flash");
        let shots = play(&mut *e, &s, &audio(2.0, 1.0, gunshot));
        assert!(peak_lum(&shots, 1) > 400, "gunshot flashes white");
        let click = |k: usize| {
            0.3 * (-(k as f32) / 300.0).exp()
                * (std::f32::consts::TAU * 300.0 * k as f32 / SR as f32).sin()
        };
        let (s, mut e) = rig("reactive_muzzle_flash");
        let clicks = play(&mut *e, &s, &audio(2.0, 1.0, click));
        assert!(peak_lum(&clicks, 1) < 90, "300 Hz click stays calm");
        let voice = |k: usize| {
            (1..=14)
                .map(|h| {
                    0.03 * (std::f32::consts::TAU * 140.0 * h as f32 * k as f32 / SR as f32).sin()
                })
                .sum::<f32>()
        };
        let (s, mut e) = rig("reactive_muzzle_flash");
        let talk = play(&mut *e, &s, &audio(2.0, 1.0, voice));
        assert!(peak_lum(&talk, 1) < 90, "a voice stays calm");
    }

    #[test]
    fn muzzle_flash_is_capped_at_three_a_second() {
        let frames = hammer(
            "reactive_muzzle_flash",
            Features {
                crack: 1.0,
                ..Features::default()
            },
            6,
        );
        let edges = rising_edges(&frames, |f| lum(f[1].1[3]) > 380);
        assert!(edges.len() >= 14, "keeps firing: {}", edges.len());
        assert!(at_most_three_a_second(&edges), "{edges:?}");
        // Rapid real gunfire is capped too.
        let (s, mut e) = rig("reactive_muzzle_flash");
        let burst: Vec<f32> = (0..SR * 4)
            .map(|i| {
                if i > SR / 2 {
                    gunshot(i % (SR / 10))
                } else {
                    0.0
                }
            })
            .collect();
        let frames = play(&mut *e, &s, &burst);
        let edges = rising_edges(&frames, |f| lum(f[1].1[3]) > 380);
        assert!(
            !edges.is_empty() && at_most_three_a_second(&edges),
            "{edges:?}"
        );
    }

    #[test]
    fn shockwave_sends_a_ring_outward_and_scales_with_strength() {
        let ring_at = |strength: f32, ms: u64| {
            let (s, mut e) = rig("reactive_shockwave");
            feed_levels(&s, Features::default());
            frame(&mut *e, 0);
            s.publish(&Features {
                boom: strength,
                ..Features::default()
            });
            // Steps of about a frame: one long step would be clamped by the effect's clock.
            let mut t = 33;
            let mut f = frame(&mut *e, t);
            while t < ms {
                t = (t + 33).min(ms);
                f = frame(&mut *e, t);
            }
            f
        };
        let f = ring_at(1.0, 150);
        let px = &f[1].1; // 16 LEDs, u = i / 15
        let center = lum(px[7]).max(lum(px[8]));
        let shoulder = (0..16)
            .filter(|i| ((*i as f32 / 15.0) - 0.5).abs() > 0.3)
            .map(|i| lum(px[i]))
            .max()
            .unwrap();
        assert!(
            shoulder > center * 3,
            "ring has left the middle: {shoulder} vs {center}"
        );
        let hot = px.iter().max_by_key(|c| lum(**c)).unwrap();
        assert!(
            hot.r > 150 && hot.r > hot.b,
            "ring color is orange: {hot:?}"
        );
        // Later it is further out, and it fades away.
        let early = ring_at(1.0, 66);
        let early_hot = (0..16).max_by_key(|i| lum(early[1].1[*i])).unwrap();
        let late_hot = (0..16).max_by_key(|i| lum(f[1].1[*i])).unwrap();
        assert!((late_hot as f32 - 7.5).abs() > (early_hot as f32 - 7.5).abs());
        let gone = ring_at(1.0, 1_200);
        assert!(peak_lum(&[gone], 1) < 120);
        // A weak boom is a smaller, dimmer ring.
        let weak = ring_at(0.35, 150);
        assert!(peak_lum(&[weak], 1) < peak_lum(&[f], 1));
    }

    #[test]
    fn shockwave_ignores_quiet_music_and_hi_hats_but_hears_explosions() {
        let (s, mut e) = rig("reactive_shockwave");
        let mut treble = [0.0; BANDS];
        treble[12..].fill(0.9);
        feed_levels(
            &s,
            Features {
                level: 0.6,
                bass: 0.1,
                bands: treble,
                ..Features::default()
            },
        );
        let mut peak = 0;
        for ms in (0..2_000).step_by(33) {
            peak = peak.max(lum(frame(&mut *e, ms)[1].1[3]));
        }
        assert!(peak < 130, "no ring, only the base: {peak}");
        let hat = |k: usize| 0.5 * hash_noise(k) * (-(k as f32) / (0.004 * SR as f32)).exp();
        let (s, mut e) = rig("reactive_shockwave");
        let hats = play(&mut *e, &s, &audio(2.0, 1.0, hat));
        assert!(peak_lum(&hats, 1) < 130, "hi-hat gives no ring");
        let boom = |k: usize| {
            0.8 * (-(k as f32) / (0.08 * SR as f32)).exp()
                * (std::f32::consts::TAU * 60.0 * k as f32 / SR as f32).sin()
        };
        let (s, mut e) = rig("reactive_shockwave");
        let blasts = play(&mut *e, &s, &audio(2.5, 1.0, boom));
        assert!(peak_lum(&blasts, 1) > 250, "explosion makes a ring");
    }

    #[test]
    fn shockwave_rumbles_under_sustained_bass() {
        let (s, mut e) = rig("reactive_shockwave");
        feed_levels(&s, Features::default());
        let calm = lum(frame(&mut *e, 0)[1].1[8]);
        s.publish(&Features {
            bass: 0.9,
            ..Features::default()
        });
        let rumble = lum(frame(&mut *e, 33)[1].1[8]);
        assert!(rumble > calm + 15, "{rumble} vs {calm}");
    }

    #[test]
    fn shockwave_rings_are_capped_at_three_a_second() {
        let frames = hammer(
            "reactive_shockwave",
            Features {
                boom: 1.0,
                ..Features::default()
            },
            6,
        );
        // The middle LEDs jump whenever a fresh ring starts there.
        let center = |f: &Frame| lum(f[1].1[7]).max(lum(f[1].1[8]));
        let edges: Vec<f32> = frames
            .windows(2)
            .enumerate()
            .filter(|(_, w)| center(&w[1]) > center(&w[0]) + 60)
            .map(|(i, _)| (i + 1) as f32 / 30.0)
            .collect();
        assert!(edges.len() >= 10, "{edges:?}");
        assert!(at_most_three_a_second(&edges), "{edges:?}");
    }

    #[test]
    fn rev_sync_follows_the_pitch_and_flashes_at_the_limiter() {
        let run_pitch = |pitch: f32, secs: u64| {
            hammer(
                "reactive_rev_sync",
                Features {
                    pitch,
                    ..Features::default()
                },
                secs,
            )
        };
        let lit = |f: &Frame| f[1].1.iter().filter(|c| lum(**c) > 200).count();
        let low = run_pitch(150.0, 3);
        let n = lit(low.last().unwrap());
        assert!((2..=6).contains(&n), "{n} lit at 150 Hz");
        let last = low.last().unwrap();
        assert!(last[1].1[0].g > last[1].1[0].r, "bottom is green");
        let mid = run_pitch(240.0, 3);
        let n_mid = lit(mid.last().unwrap());
        assert!(n_mid > n, "higher note, longer bar");
        let m = mid.last().unwrap()[1].1[(n_mid - 1).min(15)];
        assert!(m.r > 100 && m.g > 100, "yellowish in the middle: {m:?}");
        // Redline: flashing red, never faster than the cap, with normal frames in between.
        let top = run_pitch(395.0, 6);
        let red = |f: &Frame| f[1].1.iter().all(|c| *c == Color::new(255, 0, 0));
        let edges = rising_edges(&top, red);
        assert!(edges.len() >= 4, "limiter flashes: {edges:?}");
        assert!(at_most_three_a_second(&edges), "{edges:?}");
        assert!(top.iter().any(|f| !red(f)) && top.iter().any(red));
        // No flash below the limiter.
        assert!(!mid.iter().any(red));
    }

    #[test]
    fn rev_sync_is_smooth_and_falls_back_when_the_engine_stops() {
        let (s, mut e) = rig("reactive_rev_sync");
        feed_levels(&s, Features::default());
        frame(&mut *e, 0);
        let lit = |f: &Frame| f[1].1.iter().filter(|c| lum(**c) > 200).count();
        let mut counts = vec![];
        s.publish(&Features {
            pitch: 380.0,
            ..Features::default()
        });
        for n in 1..=45u64 {
            counts.push(lit(&frame(&mut *e, n * 33)));
        }
        // The bar climbs a little at a time, never jumping more than a few LEDs per frame.
        assert!(
            counts.windows(2).all(|w| w[1].abs_diff(w[0]) <= 4),
            "{counts:?}"
        );
        assert!(counts[0] < 8 && *counts.last().unwrap() >= 13);
        s.publish(&Features::default());
        let mut f = frame(&mut *e, 1_600);
        for n in 1..=90u64 {
            f = frame(&mut *e, 1_600 + n * 33);
        }
        assert_eq!(lit(&f), 0);
        assert!(total(&f) > 0, "never black");
    }

    #[test]
    fn rev_sync_tracks_a_real_engine_tone() {
        let (s, mut e) = rig("reactive_rev_sync");
        let x = audio(2.5, 0.2, sine_at(200.0, 0.3));
        let f = play(&mut *e, &s, &x);
        let n = f.last().unwrap()[1]
            .1
            .iter()
            .filter(|c| lum(**c) > 200)
            .count();
        assert!((4..=9).contains(&n), "{n} of 16 for 200 Hz");
        let (s, mut e) = rig("reactive_rev_sync");
        let quiet = play(&mut *e, &s, &audio(1.5, 9.0, |_| 0.0));
        assert_eq!(
            quiet.last().unwrap()[1]
                .1
                .iter()
                .filter(|c| lum(**c) > 200)
                .count(),
            0
        );
    }

    #[test]
    fn dread_breathes_dimly_and_flashes_on_a_jump_scare() {
        let (s, mut e) = rig("reactive_dread");
        feed_levels(
            &s,
            Features {
                level: 0.12,
                ..Features::default()
            },
        );
        let mut idle_peak = 0;
        let mut idle_low = u32::MAX;
        for ms in (0..6_000).step_by(33) {
            let l = lum(frame(&mut *e, ms)[1].1[3]);
            idle_peak = idle_peak.max(l);
            idle_low = idle_low.min(l);
        }
        assert!(
            idle_low > 0 && idle_peak > idle_low + 3,
            "breathes: {idle_low}..{idle_peak}"
        );
        assert!(idle_peak < 90, "dim: {idle_peak}");
        s.publish(&Features {
            level: 0.85,
            ..Features::default()
        });
        let boo = frame(&mut *e, 6_033)[1].1[3];
        assert!(boo.r > 200 && boo.g < 40, "red flash: {boo:?}");
        let half = frame(&mut *e, 6_533)[1].1[3];
        assert!(half.r < boo.r && half.r > 60, "still fading: {half:?}");
        let mut late = Color::BLACK;
        for ms in (6_566..7_400).step_by(33) {
            late = frame(&mut *e, ms)[1].1[3];
        }
        assert!(late.r < 90, "gone after about a second: {late:?}");
    }

    #[test]
    fn dread_ignores_steady_loudness_slow_swells_and_a_loud_start() {
        // Loud from the very first frame.
        let (s, mut e) = rig("reactive_dread");
        feed_levels(
            &s,
            Features {
                level: 0.85,
                ..Features::default()
            },
        );
        let mut peak = 0;
        for ms in (0..4_000).step_by(33) {
            peak = peak.max(lum(frame(&mut *e, ms)[1].1[3]));
        }
        assert!(peak < 90, "{peak}");
        // A slow rise from quiet to loud over ten seconds.
        let (s, mut e) = rig("reactive_dread");
        feed_levels(&s, Features::default());
        let mut peak = 0;
        for n in 0..300u64 {
            s.publish(&Features {
                level: 0.05 + 0.8 * n as f32 / 300.0,
                ..Features::default()
            });
            peak = peak.max(lum(frame(&mut *e, n * 33)[1].1[3]));
        }
        assert!(peak < 90, "{peak}");
    }

    #[test]
    fn dread_flashes_stay_under_the_cap_and_real_audio_scares() {
        let (s, mut e) = rig("reactive_dread");
        feed_levels(&s, Features::default());
        let mut frames = vec![frame(&mut *e, 0)];
        for n in 1..=240u64 {
            // Half a second quiet, half a second loud, over and over.
            let loud = (n / 15) % 2 == 1;
            s.publish(&Features {
                level: if loud { 0.9 } else { 0.1 },
                ..Features::default()
            });
            frames.push(frame(&mut *e, n * 33));
        }
        let edges = rising_edges(&frames, |f| f[1].1[3].r > 150);
        assert!(
            edges.len() >= 3 && at_most_three_a_second(&edges),
            "{edges:?}"
        );
        // Real audio: near silence, then something loud.
        let (s, mut e) = rig("reactive_dread");
        let f = play(&mut *e, &s, &audio(3.0, 2.0, sine_at(500.0, 0.6)));
        assert!(peak_lum(&f, 1) > 200);
    }

    #[test]
    fn shimmer_sparkles_follow_treble_and_bass_lifts_the_glow() {
        let sparkles = |bands: [f32; BANDS]| {
            let frames = hammer(
                "reactive_shimmer",
                Features {
                    level: 0.5,
                    bands,
                    ..Features::default()
                },
                4,
            );
            frames
                .iter()
                .map(|f| f[0].1.iter().filter(|c| lum(**c) > 150).count())
                .sum::<usize>()
        };
        let none = sparkles([0.0; BANDS]);
        let mut hi = [0.0; BANDS];
        hi[12..].fill(1.0);
        let busy = sparkles(hi);
        let mut lo = [0.0; BANDS];
        lo[..4].fill(1.0);
        let bass_only = sparkles(lo);
        assert!(busy > none * 4 + 50, "treble busies it: {busy} vs {none}");
        assert!(
            bass_only < busy / 3,
            "bass alone does not sparkle: {bass_only}"
        );
        // Bass lifts the dark background.
        let dark = |bass: f32| {
            let frames = hammer(
                "reactive_shimmer",
                Features {
                    bass,
                    ..Features::default()
                },
                2,
            );
            frames
                .iter()
                .skip(1)
                .map(|f| f[2].1.iter().map(|c| lum(*c)).sum::<u32>())
                .min()
                .unwrap()
        };
        assert!(dark(0.9) > dark(0.0) + 40, "{} vs {}", dark(0.9), dark(0.0));
    }

    #[test]
    fn shimmer_cycles_its_colors_and_sparkles_stay_under_the_cap() {
        let mut hi = [0.0; BANDS];
        hi[12..].fill(1.0);
        let frames = hammer(
            "reactive_shimmer",
            Features {
                bands: hi,
                level: 0.5,
                ..Features::default()
            },
            4,
        );
        let mut violet = 0;
        let mut blue = 0;
        for f in &frames {
            for c in &f[1].1 {
                if lum(*c) > 300 {
                    if c.r > c.g {
                        violet += 1;
                    } else {
                        blue += 1;
                    }
                }
            }
        }
        assert!(
            violet > 20 && blue > 20,
            "both colors appear: {violet} {blue}"
        );
        // No LED sparkles more than three times in any second.
        for led in 0..16 {
            let edges: Vec<f32> = rising_edges(&frames, |f| lum(f[1].1[led]) > 250);
            assert!(at_most_three_a_second(&edges), "led {led}: {edges:?}");
        }
    }

    #[test]
    fn game_effects_are_never_black_in_quiet() {
        for id in GAME_IDS {
            let (s, mut e) = rig(id);
            feed_levels(&s, Features::default());
            for ms in (0..4_000).step_by(100) {
                let f = frame(&mut *e, ms);
                for (_, px) in &f {
                    assert!(
                        px.iter().all(|c| lum(*c) > 0),
                        "{id} at {ms} ms has a dark LED"
                    );
                }
            }
        }
    }

    #[test]
    fn game_effects_are_deterministic() {
        for id in GAME_IDS {
            let run = || {
                let (s, mut e) = rig(id);
                feed_levels(&s, Features::default());
                let mut v = vec![];
                for n in 0..120u64 {
                    s.publish(&Features {
                        level: if n % 40 < 20 { 0.1 } else { 0.9 },
                        bass: (n % 7) as f32 / 7.0,
                        crack: if n % 9 == 0 { 0.8 } else { 0.0 },
                        boom: if n % 13 == 0 { 0.9 } else { 0.0 },
                        pitch: 100.0 + (n % 50) as f32 * 6.0,
                        bands: [(n % 5) as f32 / 5.0; BANDS],
                        ..Features::default()
                    });
                    v.push(frame(&mut *e, n * 33));
                }
                v
            };
            assert_eq!(run(), run(), "{id}");
        }
    }

    #[test]
    fn effects_survive_any_led_count_under_load() {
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
                let (s, mut e) = rig(id);
                feed_levels(&s, Features::default());
                for k in 0..60u64 {
                    s.publish(&Features {
                        level: if k % 20 < 10 { 0.1 } else { 0.9 },
                        bass: 0.8,
                        crack: if k % 5 == 0 { 1.0 } else { 0.0 },
                        boom: if k % 7 == 0 { 1.0 } else { 0.0 },
                        beat: k % 4 == 0,
                        beat_strength: 1.0,
                        pitch: 120.0 + k as f32 * 4.0,
                        bands: [0.7; BANDS],
                        ..Features::default()
                    });
                    let mut f = l.blank_frame();
                    e.render(Duration::from_millis(k * 33 + 7_200_000), &l, &mut f);
                    assert_eq!(f[0].1.len(), n, "{id}");
                }
            }
        }
    }

    #[test]
    fn no_device_game_effects_ignore_events() {
        for id in GAME_IDS {
            let (s, mut e) = rig(id);
            s.set_status(Status::NoDevice);
            let a = frame(&mut *e, 0);
            s.publish(&Features {
                crack: 1.0,
                boom: 1.0,
                pitch: 300.0,
                level: 1.0,
                bass: 1.0,
                bands: [1.0; BANDS],
                ..Features::default()
            });
            assert_eq!(a, frame(&mut *e, 500), "{id}");
        }
    }

    #[test]
    fn events_from_before_the_effect_started_are_ignored() {
        let s = Arc::new(Shared::new());
        feed_levels(&s, Features::default());
        for _ in 0..4 {
            s.publish(&Features {
                crack: 1.0,
                boom: 1.0,
                ..Features::default()
            });
        }
        for id in ["reactive_muzzle_flash", "reactive_shockwave"] {
            let mut e = build(id, &[], Feed::fixed(s.clone())).unwrap();
            let f = frame(&mut *e, 0);
            assert!(lum(f[1].1[3]) < 130, "{id}");
        }
    }
}
