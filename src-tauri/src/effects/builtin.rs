//! Built-in scenes shipped in the binary. Read-only; each is one effect on all devices.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::EffectParams;
use crate::model::{Color, EffectRef, Profile, SceneCategory};

/// Prefix that marks a built-in scene name where a profile name is expected
/// (for example `Settings.last_profile`).
pub const PREFIX: &str = "builtin:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct BuiltinScene {
    pub name: String,
    pub description: String,
    pub category: SceneCategory,
    pub effect: EffectRef,
}

fn c(r: u8, g: u8, b: u8) -> Color {
    Color::new(r, g, b)
}

fn scene(
    category: SceneCategory,
    name: &str,
    description: &str,
    effect: &str,
    colors: &[Color],
    speed: u8,
    brightness: u8,
) -> BuiltinScene {
    let params = EffectParams {
        colors: colors.to_vec(),
        speed,
        brightness,
        ..EffectParams::default()
    };
    BuiltinScene {
        name: name.into(),
        description: description.into(),
        category,
        effect: EffectRef {
            id: effect.into(),
            params: serde_json::to_value(params).expect("effect params serialize"),
        },
    }
}

/// All built-in scenes, in display order (grouped by category).
pub fn scenes() -> Vec<BuiltinScene> {
    let mut scenes = vec![
        scene(
            SceneCategory::Fps,
            "Flashbang",
            "One white-out burst, then a slow fade. Loops every few seconds.",
            "flashbang",
            &[c(255, 255, 255), c(190, 210, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Low HP",
            "A red heartbeat, thumping twice.",
            "heartbeat",
            &[c(255, 20, 30)],
            55,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Team Red vs Blue",
            "Red on one half, blue on the other.",
            "team_split",
            &[c(255, 30, 30), c(30, 80, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Killstreak",
            "Gold shockwaves rolling out from the center.",
            "ripple",
            &[c(255, 200, 40), c(255, 60, 0)],
            65,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Night Ops",
            "A dim green radar sweep with fading blips.",
            "radar",
            &[c(0, 255, 90), c(200, 255, 210)],
            40,
            55,
        ),
        scene(
            SceneCategory::Fps,
            "Tactical",
            "Low, muted green. Keeps the room dark.",
            "static_gradient",
            &[c(25, 130, 65), c(10, 70, 45)],
            50,
            50,
        ),
        scene(
            SceneCategory::Fps,
            "Sniper Scope",
            "A single red dot sweeping slowly back and forth.",
            "scanner",
            &[c(255, 20, 20)],
            30,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Tachometer",
            "Green to amber to red, revving up to a redline flash.",
            "tachometer",
            &[c(0, 255, 80), c(255, 180, 0), c(255, 0, 0)],
            50,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Nitro",
            "Blue-white streaks with a fiery tail.",
            "meteor",
            &[c(150, 215, 255), c(0, 90, 255)],
            80,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Pit Lane",
            "Amber lights chasing along every strip.",
            "comet",
            &[c(255, 170, 0), c(255, 80, 0)],
            70,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Checkered Flag",
            "Black and white, split down the middle.",
            "team_split",
            &[c(255, 255, 255), c(25, 25, 25)],
            50,
            90,
        ),
        scene(
            SceneCategory::Racing,
            "Neon Underglow",
            "Slow teal and violet underglow.",
            "neon_pulse",
            &[c(0, 255, 200), c(160, 0, 255)],
            35,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Brake Lights",
            "Hard red pulses.",
            "breathing",
            &[c(255, 0, 0)],
            75,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Neon Tokyo",
            "Magenta and cyan neon, pulsing.",
            "neon_pulse",
            &[c(255, 0, 170), c(0, 229, 255)],
            45,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Synth Sunset",
            "Hot pink, amber and violet drifting slowly.",
            "aurora",
            &[c(255, 55, 140), c(255, 140, 30), c(150, 50, 255)],
            35,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Toxic",
            "Acid green neon pulse.",
            "neon_pulse",
            &[c(0, 255, 70), c(175, 255, 0)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Cyber Lime",
            "A lime comet chasing a green tail.",
            "comet",
            &[c(200, 255, 0), c(0, 255, 120)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Glitch",
            "Corrupted blocks of violet, pink and cyan.",
            "glitch",
            &[c(123, 92, 255), c(255, 0, 170), c(0, 229, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Hyperspace",
            "Blue-white star lines streaming past.",
            "rain",
            &[c(170, 200, 255)],
            90,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Matrix Rain",
            "Green code dripping down.",
            "rain",
            &[c(0, 255, 70)],
            55,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Synthwave",
            "Pink, violet and cyan plasma.",
            "plasma",
            &[c(255, 0, 170), c(123, 92, 255), c(0, 229, 255)],
            45,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Hologram",
            "Cool cyan waves with a violet shimmer.",
            "waves",
            &[c(120, 255, 255), c(80, 120, 255)],
            35,
            95,
        ),
        scene(
            SceneCategory::Ambient,
            "Lava Lamp",
            "Warm blobs rising and sinking slowly.",
            "lava_lamp",
            &[c(255, 70, 0), c(255, 0, 100)],
            35,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Ocean Waves",
            "Slow sine bands of blue and teal.",
            "waves",
            &[c(0, 110, 255), c(0, 215, 235)],
            40,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Candle",
            "A warm, flickering candle flame.",
            "candle",
            &[c(255, 147, 41)],
            50,
            70,
        ),
        scene(
            SceneCategory::Ambient,
            "Sunset Fade",
            "Orange, magenta and violet drifting like a sunset sky.",
            "aurora",
            &[c(255, 90, 30), c(255, 40, 120), c(150, 40, 200)],
            40,
            90,
        ),
        scene(
            SceneCategory::Ambient,
            "Arctic",
            "Ice-white waves over deep arctic blue.",
            "waves",
            &[c(215, 240, 255), c(30, 110, 255)],
            45,
            90,
        ),
        scene(
            SceneCategory::Ambient,
            "Midnight",
            "Deep blue breathing.",
            "breathing",
            &[c(20, 40, 210)],
            35,
            80,
        ),
        scene(
            SceneCategory::Ambient,
            "Stealth",
            "Very dim, warm white. Easy on the eyes.",
            "static_gradient",
            &[c(255, 244, 229), c(255, 244, 229)],
            50,
            8,
        ),
        scene(
            SceneCategory::Nature,
            "Lightning Storm",
            "Distant lightning over a dark blue sky.",
            "lightning",
            &[c(200, 220, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Aurora",
            "Slow greens, teals and purples.",
            "aurora",
            &[],
            40,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Inferno",
            "Roaring flames.",
            "fire",
            &[],
            70,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Rain",
            "Soft blue drops running down.",
            "rain",
            &[c(90, 150, 255)],
            40,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Starfield",
            "Stars twinkling in a dark sky.",
            "twinkle",
            &[c(255, 255, 255), c(4, 6, 24)],
            45,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Forest",
            "Dappled greens shifting slowly.",
            "plasma",
            &[c(10, 120, 40), c(80, 200, 60), c(20, 90, 70)],
            40,
            90,
        ),
        scene(
            SceneCategory::Nature,
            "Ember",
            "Low, glowing embers.",
            "fire",
            &[c(255, 70, 10), c(255, 150, 30)],
            45,
            85,
        ),
        scene(
            SceneCategory::Nature,
            "Ocean",
            "Slow waves of blue and teal.",
            "aurora",
            &[c(0, 110, 255), c(0, 215, 235), c(0, 60, 190)],
            35,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Strobe",
            "Safe-rate white strobe, 3 flashes a second. Capped at 8 per second.",
            "strobe",
            &[c(255, 255, 255)],
            50,
            80,
        ),
        scene(
            SceneCategory::Party,
            "Fireworks",
            "Colored bursts blooming and fading.",
            "fireworks",
            &[c(255, 60, 60), c(255, 200, 40), c(60, 160, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Police Siren",
            "Red and blue alternating halves.",
            "police_siren",
            &[c(255, 0, 0), c(0, 60, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Rainbow Wave",
            "A rainbow flowing across every device.",
            "rainbow_wave",
            &[],
            50,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Disco",
            "Fast, bright pink, yellow and cyan plasma.",
            "plasma",
            &[c(255, 0, 170), c(255, 220, 0), c(0, 229, 255)],
            85,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Color Bounce",
            "A hot pink dot bouncing end to end.",
            "scanner",
            &[c(255, 0, 170)],
            70,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Spectrum",
            "Every light cycling through all colors together.",
            "color_cycle",
            &[],
            40,
            100,
        ),
        scene(
            SceneCategory::Focus,
            "Deep Work",
            "Steady neutral white. No motion to pull your eyes.",
            "static_gradient",
            &[c(255, 228, 206), c(255, 228, 206)],
            50,
            60,
        ),
        scene(
            SceneCategory::Focus,
            "Calm Focus",
            "A very slow, soft teal breath.",
            "breathing",
            &[c(40, 200, 180)],
            10,
            40,
        ),
        scene(
            SceneCategory::Focus,
            "Bias Light",
            "Soft 6500K white for behind-monitor movie lighting.",
            "static_gradient",
            &[c(255, 246, 240), c(255, 246, 240)],
            50,
            25,
        ),
        scene(
            SceneCategory::Focus,
            "Reading",
            "Warm white, bright enough for pages.",
            "static_gradient",
            &[c(255, 190, 120), c(255, 190, 120)],
            50,
            70,
        ),
        scene(
            SceneCategory::Focus,
            "Stream Safe",
            "A fixed violet-to-cyan gradient. No flashing.",
            "static_gradient",
            &[c(120, 80, 255), c(0, 200, 255)],
            50,
            80,
        ),
        scene(
            SceneCategory::Focus,
            "Meeting",
            "Dim, even white that looks fine on camera.",
            "static_gradient",
            &[c(255, 240, 230), c(255, 240, 230)],
            50,
            35,
        ),
        scene(
            SceneCategory::Night,
            "Night Shift",
            "Low amber with no blue light.",
            "static_gradient",
            &[c(255, 120, 10), c(255, 120, 10)],
            50,
            30,
        ),
        scene(
            SceneCategory::Night,
            "Wind Down",
            "A very slow deep amber breath.",
            "breathing",
            &[c(255, 90, 0)],
            10,
            25,
        ),
        scene(
            SceneCategory::Night,
            "Moonlight",
            "A faint, cool blue glow.",
            "static_gradient",
            &[c(60, 90, 200), c(60, 90, 200)],
            50,
            10,
        ),
        scene(
            SceneCategory::Night,
            "Campfire",
            "A warm, flickering orange.",
            "candle",
            &[c(255, 110, 20)],
            50,
            50,
        ),
        scene(
            SceneCategory::Night,
            "Red Night",
            "Barely-there red flicker that keeps night vision.",
            "candle",
            &[c(255, 20, 0)],
            35,
            5,
        ),
        scene(
            SceneCategory::Fps,
            "Battle Royale Storm",
            "Purple rings spreading out from the center.",
            "ripple",
            &[c(150, 40, 255)],
            50,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Horror",
            "A dim, uneasy red flicker.",
            "candle",
            &[c(200, 0, 0)],
            60,
            40,
        ),
        scene(
            SceneCategory::Fps,
            "Night Vision",
            "Steady low green, like a night-vision scope.",
            "static_gradient",
            &[c(40, 255, 60), c(40, 255, 60)],
            50,
            30,
        ),
        scene(
            SceneCategory::Cyber,
            "Space Sim",
            "White stars twinkling on an amber glow.",
            "twinkle",
            &[c(255, 255, 255), c(255, 150, 30)],
            50,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Mech Pilot",
            "An orange scanner sweeping the cockpit.",
            "scanner",
            &[c(255, 110, 0)],
            55,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "MOBA Blue Side",
            "Blue side colors, pulsing between bright and deep blue.",
            "neon_pulse",
            &[c(40, 110, 255), c(0, 30, 140)],
            40,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "MOBA Red Side",
            "Red side colors, pulsing between bright and deep red.",
            "neon_pulse",
            &[c(255, 50, 50), c(120, 0, 0)],
            40,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Fantasy RPG",
            "Slow mana blue and violet curtains.",
            "aurora",
            &[c(40, 90, 255), c(150, 60, 255), c(80, 200, 255)],
            45,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Poison Swamp",
            "Sickly green blobs drifting in the dark.",
            "lava_lamp",
            &[c(60, 255, 60), c(10, 120, 30)],
            35,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Rally Dawn",
            "Orange, gold and pink drifting like a sunrise.",
            "aurora",
            &[c(255, 120, 30), c(255, 210, 120), c(255, 90, 120)],
            40,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Drift Night",
            "Pink and cyan comets, fast.",
            "comet",
            &[c(255, 40, 160), c(0, 230, 255)],
            80,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Lo-fi Chill",
            "Slow purple and pink waves.",
            "waves",
            &[c(140, 60, 255), c(255, 90, 200)],
            35,
            90,
        ),
        // Pastel and soft.
        scene(
            SceneCategory::Ambient,
            "Cotton Candy",
            "Pink, lilac and sky blue swirling into each other.",
            "plasma",
            &[c(255, 150, 200), c(190, 160, 255), c(130, 220, 255)],
            60,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Peach Blush",
            "Peach and pink pulsing back and forth.",
            "neon_pulse",
            &[c(255, 170, 110), c(255, 90, 160)],
            55,
            100,
        ),
        scene(
            SceneCategory::Focus,
            "Mint Breeze",
            "Mint comets with a soft blue tail. Calm but alive.",
            "comet",
            &[c(120, 255, 200), c(60, 140, 255)],
            55,
            90,
        ),
        scene(
            SceneCategory::Night,
            "Lavender Dream",
            "Lavender stars twinkling on a deep violet sky.",
            "twinkle",
            &[c(220, 180, 255), c(25, 5, 60)],
            50,
            80,
        ),
        // Metals and jewels.
        scene(
            SceneCategory::Ambient,
            "Gold Rush",
            "Gold meteors with glowing bronze tails.",
            "meteor",
            &[c(255, 215, 90), c(170, 90, 10)],
            70,
            100,
        ),
        scene(
            SceneCategory::Ambient,
            "Rose Gold",
            "Rose rings rolling out into copper.",
            "ripple",
            &[c(255, 80, 140), c(255, 160, 110)],
            55,
            100,
        ),
        scene(
            SceneCategory::Nature,
            "Emerald",
            "Emerald, jade and bright mint swirling.",
            "plasma",
            &[c(0, 210, 110), c(0, 90, 55), c(120, 255, 190)],
            65,
            100,
        ),
        scene(
            SceneCategory::Cyber,
            "Amethyst",
            "Violet shockwaves rolling out into magenta.",
            "ripple",
            &[c(120, 40, 255), c(230, 0, 255)],
            60,
            100,
        ),
        // Monochrome: one hue, many shades.
        scene(
            SceneCategory::Nature,
            "Glacier",
            "Ice-white sparkles over deep glacier blue.",
            "twinkle",
            &[c(230, 245, 255), c(0, 40, 140)],
            65,
            100,
        ),
        scene(
            SceneCategory::Night,
            "Blood Moon",
            "Red and dark crimson pulsing slowly.",
            "neon_pulse",
            &[c(255, 0, 0), c(90, 0, 10)],
            45,
            75,
        ),
        scene(
            SceneCategory::Ambient,
            "Deep Teal",
            "Bright and dark teal waves rolling.",
            "waves",
            &[c(0, 255, 230), c(0, 90, 90)],
            65,
            100,
        ),
        scene(
            SceneCategory::Focus,
            "Amber Glow",
            "A warm amber and gold flame. No blue light.",
            "fire",
            &[c(255, 110, 0), c(255, 200, 60)],
            55,
            90,
        ),
        // Game flavors.
        scene(
            SceneCategory::Fps,
            "Portal",
            "Orange and blue portals pulsing in turn.",
            "neon_pulse",
            &[c(255, 100, 0), c(0, 150, 255)],
            60,
            100,
        ),
        scene(
            SceneCategory::Fps,
            "Wasteland",
            "Radioactive green with rust and yellow glitches.",
            "glitch",
            &[c(110, 200, 0), c(150, 70, 20), c(255, 220, 0)],
            50,
            100,
        ),
        scene(
            SceneCategory::Racing,
            "Hazard Stripe",
            "Yellow and amber warning lights flashing in turn.",
            "police_siren",
            &[c(255, 230, 0), c(255, 120, 0)],
            60,
            100,
        ),
        scene(
            SceneCategory::Party,
            "Arcade",
            "Hot pink, yellow and cyan bursts.",
            "fireworks",
            &[c(255, 40, 120), c(255, 230, 0), c(0, 230, 255)],
            75,
            100,
        ),
    ];
    scenes.extend(crate::effects::audio::scenes());
    scenes
}

pub fn find(name: &str) -> Option<BuiltinScene> {
    let want = name.trim().to_lowercase();
    scenes().into_iter().find(|s| s.name.to_lowercase() == want)
}

/// The scene as a profile: no device states, just the effect (applies to all devices). The
/// name carries the `builtin:` prefix so it never collides with a saved scene.
pub fn to_profile(s: &BuiltinScene) -> Profile {
    let now = crate::storage::now_rfc3339();
    Profile {
        schema: crate::storage::profiles::SCHEMA,
        name: format!("{PREFIX}{}", s.name),
        created: now.clone(),
        modified: now,
        global_brightness: 100,
        devices: vec![],
        effect: Some(s.effect.clone()),
    }
}

/// Resolve a `builtin:Name` reference.
pub fn from_ref(name: &str) -> Option<BuiltinScene> {
    find(name.strip_prefix(PREFIX)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_enough_valid_unique_scenes() {
        let all = scenes();
        assert_eq!(
            all.iter()
                .filter(|s| s.category != SceneCategory::Reactive)
                .count(),
            83
        );
        let mut names: Vec<_> = all.iter().map(|s| s.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "names are unique");
        for s in &all {
            assert!(!s.description.is_empty());
            assert!(crate::storage::profiles::validate_name(&s.name).is_ok());
            assert!(super::super::is_known(&s.effect.id), "{}", s.name);
            let p: EffectParams = serde_json::from_value(s.effect.params.clone()).unwrap();
            assert_eq!(
                p.clone(),
                p.clone().sanitized(),
                "{} params in range",
                s.name
            );
            assert!(p.targets.is_none(), "{} applies to all devices", s.name);
            assert!(super::super::create(&s.effect.id, &p).is_some());
            let info = super::super::catalog()
                .into_iter()
                .find(|e| e.id == s.effect.id)
                .unwrap();
            assert!(p.colors.len() <= info.color_labels.len(), "{}", s.name);
        }
    }

    #[test]
    fn categories_are_used_and_serialize_lowercase() {
        let all = scenes();
        for cat in [
            SceneCategory::Fps,
            SceneCategory::Racing,
            SceneCategory::Cyber,
            SceneCategory::Ambient,
            SceneCategory::Nature,
            SceneCategory::Party,
            SceneCategory::Focus,
            SceneCategory::Night,
            SceneCategory::Reactive,
        ] {
            assert!(
                all.iter().filter(|s| s.category == cat).count() >= 1,
                "{cat:?}"
            );
        }
        let j = serde_json::to_value(find("Flashbang").unwrap()).unwrap();
        assert_eq!(j["category"], "fps");
        assert_eq!(
            serde_json::to_value(SceneCategory::Reactive).unwrap(),
            "reactive"
        );
    }

    #[test]
    fn required_names_exist() {
        for n in [
            "Flashbang",
            "Low HP",
            "Team Red vs Blue",
            "Killstreak",
            "Night Ops",
            "Tactical",
            "Sniper Scope",
            "Tachometer",
            "Nitro",
            "Pit Lane",
            "Checkered Flag",
            "Neon Underglow",
            "Brake Lights",
            "Neon Tokyo",
            "Synth Sunset",
            "Toxic",
            "Cyber Lime",
            "Glitch",
            "Hyperspace",
            "Matrix Rain",
            "Synthwave",
            "Hologram",
            "Lava Lamp",
            "Ocean Waves",
            "Candle",
            "Sunset Fade",
            "Arctic",
            "Midnight",
            "Stealth",
            "Lightning Storm",
            "Aurora",
            "Inferno",
            "Rain",
            "Starfield",
            "Forest",
            "Ember",
            "Ocean",
            "Strobe",
            "Fireworks",
            "Police Siren",
            "Rainbow Wave",
            "Disco",
            "Color Bounce",
            "Spectrum",
        ] {
            assert!(find(n).is_some(), "{n}");
        }
        assert!(find("  neon tokyo ").is_some());
        assert!(find("nope").is_none());
    }

    #[test]
    fn profile_and_reference() {
        let s = find("Inferno").unwrap();
        let p = to_profile(&s);
        assert!(p.devices.is_empty());
        assert_eq!(p.effect, Some(s.effect));
        assert!(from_ref("builtin:Inferno").is_some());
        assert!(from_ref("Inferno").is_none());
    }
}
