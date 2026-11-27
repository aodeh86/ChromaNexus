//! Which onboard keyboard animation (if any) stands in for an app effect. Pure code, no I/O.
//! Author: Adel Odeh (AO).
//!
//! The keyboard plays four built-in animations (see `proto::OnboardEffect`): a moving wave, a
//! whole-keyboard fade, a color cycle and a two-color flow. An app effect maps to one of them, or
//! to a single static color when nothing on the keyboard resembles it.

use super::proto::{speed_byte, OnboardEffect, Stop, Stops};
use crate::effects::{primary_color, resolve_colors, EffectParams};
use crate::model::Color;

/// What the keyboard should show for a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Static(Color),
    Onboard(OnboardEffect),
}

impl Plan {
    pub fn is_onboard(&self) -> bool {
        matches!(self, Plan::Onboard(_))
    }
}

/// Effects shown as the keyboard's moving wave (mode 0a). `static_gradient` (two different
/// colors) and `neon` (two or more colors) join them in [`plan`]. The UI keeps a copy of the
/// animated ids (`KEYBOARD_ANIMATED` in `src/lib/effects.ts`); a test keeps both in step.
pub const WAVE_IDS: &[&str] = &[
    "rainbow_wave",
    "waves",
    "aurora",
    "plasma",
    "comet",
    "scanner",
    "meteor",
    "rain",
    "lava_lamp",
    "twinkle",
    "radar",
    "ripple",
    "tachometer",
    "fireworks",
    "glitch",
];
/// Effects shown as the whole-keyboard fade (mode 03).
pub const FADE_IDS: &[&str] = &["breathing", "heartbeat", "neon_pulse", "candle"];
/// Effects shown as the color cycle (mode 04).
pub const CYCLE_IDS: &[&str] = &["color_cycle"];
/// Effects shown as the two-color flow (mode 0b).
pub const DUO_IDS: &[&str] = &["team_split", "police_siren"];

/// The ten colors CAM sends for its color cycle.
const CYCLE: [(u8, u8, u8); 10] = [
    (0xff, 0x00, 0x00),
    (0xff, 0x7f, 0x00),
    (0xff, 0xff, 0x00),
    (0x7f, 0xff, 0x00),
    (0x00, 0xff, 0x00),
    (0x00, 0xff, 0x7f),
    (0x00, 0xff, 0xff),
    (0x00, 0x7f, 0xff),
    (0x00, 0x00, 0xff),
    (0x8b, 0x00, 0xff),
];

/// Five-stop rainbow used when a wave scene has fewer than two colors.
const RAINBOW: [(u8, u8, u8); 5] = [
    (0xff, 0x00, 0x00),
    (0xff, 0xff, 0x00),
    (0x00, 0xff, 0x00),
    (0x00, 0xff, 0xff),
    (0xff, 0x00, 0xff),
];

fn stops_from(colors: &[Color]) -> Stops {
    let n = colors.len().min(5);
    let list: Vec<Stop> = colors[..n]
        .iter()
        .enumerate()
        .map(|(i, c)| Stop {
            color: *c,
            pos: ((i * 255 + (n - 1) / 2) / (n - 1)) as u8,
        })
        .collect();
    Stops::new(&list).expect("2..=5 stops")
}

/// `c` at a quarter of its brightness, so a one-color wave still shows motion.
fn dim(c: Color) -> Color {
    Color::new(c.r / 4, c.g / 4, c.b / 4)
}

/// Wave stops that follow the scene: its own colors; one color becomes bright/dim bands;
/// only the rainbow scene (or a scene with no color at all) uses the rainbow.
fn wave(id: &str, colors: &[Color], fallback: Color, speed: u8) -> OnboardEffect {
    let stops = if colors.len() >= 2 {
        stops_from(colors)
    } else if id == "rainbow_wave" || (colors.is_empty() && fallback == Color::new(255, 255, 255)) {
        let r: Vec<Color> = RAINBOW
            .iter()
            .map(|&(r, g, b)| Color::new(r, g, b))
            .collect();
        stops_from(&r)
    } else {
        let c = colors.first().copied().unwrap_or(fallback);
        stops_from(&[c, dim(c), c, dim(c), c])
    };
    OnboardEffect::Wave {
        dir: 0,
        speed: speed_byte(speed),
        stops,
    }
}

/// Fade stops: the scene's own colors; one color fades between itself and a dim copy.
fn fade(colors: &[Color], fallback: Color, speed: u8) -> OnboardEffect {
    let stops = if colors.len() >= 2 {
        stops_from(colors)
    } else {
        let c = colors.first().copied().unwrap_or(fallback);
        stops_from(&[c, dim(c)])
    };
    OnboardEffect::Fade {
        speed: speed_byte(speed),
        stops,
    }
}

/// The keyboard's plan for effect `id` with `params`.
pub fn plan(id: &str, params: &EffectParams) -> Plan {
    let colors = resolve_colors(id, params);
    let fallback = || Plan::Static(primary_color(id, params));
    if WAVE_IDS.contains(&id) {
        return Plan::Onboard(wave(id, &colors, primary_color(id, params), params.speed));
    }
    if FADE_IDS.contains(&id) {
        return Plan::Onboard(fade(&colors, primary_color(id, params), params.speed));
    }
    if CYCLE_IDS.contains(&id) {
        return Plan::Onboard(OnboardEffect::ColorCycle {
            speed: speed_byte(params.speed),
            colors: CYCLE.map(|(r, g, b)| Color::new(r, g, b)),
        });
    }
    if DUO_IDS.contains(&id) {
        return match colors.as_slice() {
            [a, b, ..] => Plan::Onboard(OnboardEffect::Duo {
                stops: [
                    Stop { color: *a, pos: 0 },
                    Stop {
                        color: *b,
                        pos: 0xff,
                    },
                ],
            }),
            _ => fallback(),
        };
    }
    match id {
        // One color is no gradient, and two equal colors are a solid.
        "static_gradient" => match colors.as_slice() {
            [a, b] if a != b => {
                Plan::Onboard(wave(id, &colors, primary_color(id, params), params.speed))
            }
            _ => fallback(),
        },
        "neon" if colors.len() >= 2 => {
            Plan::Onboard(wave(id, &colors, primary_color(id, params), params.speed))
        }
        // strobe, flashbang, fire, lightning, reactive_*, solid and anything unknown: no matching animation, so one static color.
        _ => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::catalog;

    fn red() -> Color {
        Color::new(255, 0, 0)
    }

    fn with(colors: Vec<Color>) -> EffectParams {
        EffectParams {
            colors,
            ..EffectParams::default()
        }
    }

    fn kind(id: &str, p: &EffectParams) -> &'static str {
        match plan(id, p) {
            Plan::Static(_) => "static",
            Plan::Onboard(OnboardEffect::Wave { .. }) => "wave",
            Plan::Onboard(OnboardEffect::Fade { .. }) => "fade",
            Plan::Onboard(OnboardEffect::ColorCycle { .. }) => "cycle",
            Plan::Onboard(OnboardEffect::Duo { .. }) => "duo",
        }
    }

    #[test]
    fn every_catalog_effect_has_a_plan() {
        let cat = catalog();
        assert_eq!(cat.len(), 37);
        for e in &cat {
            let p = plan(&e.id, &EffectParams::default());
            let want = match e.id.as_str() {
                "color_cycle" => "cycle",
                "team_split" | "police_siren" => "duo",
                "breathing" | "heartbeat" | "neon_pulse" | "candle" => "fade",
                "rainbow_wave" | "waves" | "aurora" | "plasma" | "comet" | "scanner" | "meteor"
                | "rain" | "lava_lamp" | "twinkle" | "radar" | "ripple" | "tachometer"
                | "fireworks" | "glitch" | "static_gradient" => "wave",
                "neon"
                | "strobe"
                | "flashbang"
                | "fire"
                | "lightning"
                | "reactive_beat_pulse"
                | "reactive_spectrum_bars"
                | "reactive_bass_hit"
                | "reactive_volume_meter"
                | "reactive_muzzle_flash"
                | "reactive_shockwave"
                | "reactive_rev_sync"
                | "reactive_dread"
                | "reactive_shimmer" => "static",
                other => panic!("effect {other} is not classified"),
            };
            assert_eq!(kind(&e.id, &EffectParams::default()), want, "{}", e.id);
            if let Plan::Static(c) = p {
                assert_eq!(c, primary_color(&e.id, &EffectParams::default()));
            }
        }
        assert_eq!(kind("no_such_effect", &EffectParams::default()), "static");
    }

    #[test]
    fn listed_ids_are_known_or_reserved() {
        let known: Vec<String> = catalog().into_iter().map(|e| e.id).collect();
        for id in WAVE_IDS
            .iter()
            .chain(FADE_IDS)
            .chain(CYCLE_IDS)
            .chain(DUO_IDS)
        {
            assert!(known.iter().any(|k| k == id), "{id}");
        }
    }

    #[test]
    fn wave_spreads_scene_colors_over_the_position_range() {
        let Plan::Onboard(OnboardEffect::Wave { dir, speed, stops }) = plan(
            "aurora",
            &with(vec![red(), Color::new(0, 255, 0), Color::new(0, 0, 255)]),
        ) else {
            panic!("wave")
        };
        assert_eq!((dir, speed), (0, speed_byte(50)));
        let pos: Vec<u8> = stops.as_slice().iter().map(|s| s.pos).collect();
        assert_eq!(pos, vec![0x00, 0x80, 0xff]);
        assert_eq!(stops.as_slice()[0].color, red());
    }

    #[test]
    fn rainbow_scene_is_a_rainbow_and_one_color_wave_keeps_its_color() {
        let Plan::Onboard(OnboardEffect::Wave { stops, .. }) = plan("rainbow_wave", &with(vec![]))
        else {
            panic!("wave")
        };
        let s = stops.as_slice();
        assert_eq!(s.len(), 5);
        assert_eq!((s[0].pos, s[4].pos), (0, 0xff));
        for id in ["scanner", "rain"] {
            let Plan::Onboard(OnboardEffect::Wave { stops, .. }) = plan(id, &with(vec![red()]))
            else {
                panic!("wave")
            };
            let s = stops.as_slice();
            assert_eq!(s.len(), 5, "{id}");
            assert_eq!(s[0].color, red(), "{id}");
            assert_eq!(s[1].color, Color::new(63, 0, 0), "{id}");
        }
    }

    #[test]
    fn fade_follows_scene_colors_or_dims_one() {
        let Plan::Onboard(OnboardEffect::Fade { stops, .. }) =
            plan("breathing", &with(vec![red()]))
        else {
            panic!("fade")
        };
        let s = stops.as_slice();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].color, s[0].pos), (red(), 0));
        assert_eq!((s[1].color, s[1].pos), (Color::new(63, 0, 0), 0xff));
        let (a, b) = (red(), Color::new(0, 0, 255));
        let Plan::Onboard(OnboardEffect::Fade { stops, .. }) =
            plan("neon_pulse", &with(vec![a, b]))
        else {
            panic!("fade")
        };
        let s = stops.as_slice();
        assert_eq!((s.len(), s[1].color), (2, b));
    }

    #[test]
    fn neon_stays_static_with_its_single_color_slot() {
        assert_eq!(kind("neon", &with(vec![red()])), "static");
    }

    #[test]
    fn duo_takes_the_first_two_colors() {
        let a = Color::new(1, 2, 3);
        let b = Color::new(4, 5, 6);
        let Plan::Onboard(OnboardEffect::Duo { stops }) = plan("team_split", &with(vec![a, b]))
        else {
            panic!("duo")
        };
        assert_eq!((stops[0].color, stops[0].pos), (a, 0));
        assert_eq!((stops[1].color, stops[1].pos), (b, 0xff));
    }

    #[test]
    fn static_gradient_needs_two_different_colors() {
        let a = Color::new(10, 20, 30);
        assert_eq!(
            kind("static_gradient", &with(vec![a, Color::new(9, 9, 9)])),
            "wave"
        );
        assert_eq!(kind("static_gradient", &with(vec![a, a])), "static");
        assert_eq!(plan("static_gradient", &with(vec![a, a])), Plan::Static(a));
    }

    #[test]
    fn faster_app_speed_means_a_larger_speed_byte() {
        let slow = EffectParams {
            speed: 0,
            ..EffectParams::default()
        };
        let fast = EffectParams {
            speed: 100,
            ..EffectParams::default()
        };
        let byte = |p: &EffectParams| match plan("color_cycle", p) {
            Plan::Onboard(OnboardEffect::ColorCycle { speed, .. }) => speed,
            _ => panic!("cycle"),
        };
        assert!(byte(&fast) > byte(&slow));
    }

    /// The UI list must match this module.
    #[test]
    fn ui_list_matches() {
        let ts = include_str!("../../../../src/lib/effects.ts");
        let start = ts
            .find("KEYBOARD_ANIMATED = [")
            .expect("list in effects.ts");
        let body = &ts[start..];
        let body = &body[..body.find(']').unwrap()];
        let mut ui: Vec<&str> = body.split('\'').skip(1).step_by(2).collect();
        let mut rust: Vec<&str> = WAVE_IDS
            .iter()
            .chain(FADE_IDS)
            .chain(CYCLE_IDS)
            .chain(DUO_IDS)
            .copied()
            .collect();
        ui.sort_unstable();
        rust.sort_unstable();
        assert_eq!(ui, rust);
    }
}
