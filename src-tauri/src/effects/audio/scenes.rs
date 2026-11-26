//! The built-in Reactive scenes.

use crate::effects::builtin::BuiltinScene;
use crate::effects::EffectParams;
use crate::model::{Color, EffectRef, SceneCategory};

fn scene(name: &str, text: &str, effect: &str, colors: &[(u8, u8, u8)]) -> BuiltinScene {
    let params = EffectParams {
        colors: colors
            .iter()
            .map(|&(r, g, b)| Color::new(r, g, b))
            .collect(),
        ..EffectParams::default()
    };
    BuiltinScene {
        name: name.into(),
        description: format!("{text} {}", super::PRIVACY_NOTE),
        category: SceneCategory::Reactive,
        effect: EffectRef {
            id: effect.into(),
            params: serde_json::to_value(params).expect("effect params serialize"),
        },
    }
}

/// The four Reactive scenes, appended to the built-in list.
pub fn scenes() -> Vec<BuiltinScene> {
    vec![
        scene(
            "Beat Pulse",
            "Every light flashes magenta on the beat.",
            "reactive_beat_pulse",
            &[(255, 0, 170), (35, 0, 100)],
        ),
        scene(
            "Spectrum Bars",
            "Bass to treble across your lights, cyan to pink.",
            "reactive_spectrum_bars",
            &[(0, 229, 255), (255, 0, 170)],
        ),
        scene(
            "Bass Drop",
            "Deep bass swells the lights in electric red.",
            "reactive_bass_hit",
            &[(255, 20, 60)],
        ),
        scene(
            "VU Meter",
            "A level meter, green to yellow to red.",
            "reactive_volume_meter",
            &[],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_reactive_scenes_with_the_privacy_note() {
        let all = scenes();
        assert_eq!(all.len(), 4);
        for s in &all {
            assert_eq!(s.category, SceneCategory::Reactive);
            assert!(s.description.ends_with(super::super::PRIVACY_NOTE));
            assert!(s.effect.id.starts_with("reactive_"));
            assert!(crate::effects::is_known(&s.effect.id));
            let p: EffectParams = serde_json::from_value(s.effect.params.clone()).unwrap();
            assert_eq!(p.clone(), p.clone().sanitized());
        }
    }
}
