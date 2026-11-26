//! Pure rendering helpers: brightness scaling and state-to-payload conversion.

use crate::model::{Color, ColorSpec, Device, DeviceState, ModeParams};

/// Scale one channel by `pct` percent (rounded).
fn scale_channel(v: u8, pct: u8) -> u8 {
    let pct = u32::from(pct.min(100));
    ((u32::from(v) * pct + 50) / 100) as u8
}

/// Scale a color by a brightness percentage (0..=100).
pub fn scale_color(c: Color, pct: u8) -> Color {
    if pct >= 100 {
        return c;
    }
    Color::new(
        scale_channel(c.r, pct),
        scale_channel(c.g, pct),
        scale_channel(c.b, pct),
    )
}

pub fn scale_spec(spec: &ColorSpec, pct: u8) -> ColorSpec {
    match spec {
        ColorSpec::Solid(c) => ColorSpec::Solid(scale_color(*c, pct)),
        ColorSpec::PerLed(v) => ColorSpec::PerLed(v.iter().map(|c| scale_color(*c, pct)).collect()),
    }
}

/// Scale the colors of mode parameters (speed/direction are untouched).
pub fn scale_params(p: &ModeParams, pct: u8) -> ModeParams {
    ModeParams {
        colors: p.colors.iter().map(|c| scale_color(*c, pct)).collect(),
        ..p.clone()
    }
}

/// Number of LEDs in a zone (0 if unknown).
pub fn zone_len(dev: &Device, zone: u32) -> usize {
    dev.zones
        .iter()
        .find(|z| z.id == zone)
        .map_or(0, |z| z.leds.len())
}

/// Spec for one zone from the stored state, if the zone has a color.
pub fn zone_spec(st: &DeviceState, zone: u32) -> Option<ColorSpec> {
    st.zones
        .iter()
        .find(|z| z.zone == zone)
        .map(|z| z.color.clone())
}

/// Whole-device spec (unscaled), or `None` when the state does not cover every zone.
/// All-equal solid zones collapse into a single `Solid`; otherwise the result is `PerLed`
/// in zone order.
pub fn device_spec(dev: &Device, st: &DeviceState) -> Option<ColorSpec> {
    if st.zones.is_empty() || dev.zones.is_empty() {
        return None;
    }
    let mut all: Vec<ColorSpec> = Vec::with_capacity(dev.zones.len());
    for z in &dev.zones {
        all.push(zone_spec(st, z.id)?);
    }
    if let ColorSpec::Solid(c) = &all[0] {
        if all.iter().all(|s| s == &ColorSpec::Solid(*c)) {
            return Some(ColorSpec::Solid(*c));
        }
    }
    let mut out = Vec::with_capacity(dev.led_count as usize);
    for (z, spec) in dev.zones.iter().zip(&all) {
        let n = z.leds.len();
        match spec {
            ColorSpec::Solid(c) => out.extend(std::iter::repeat_n(*c, n)),
            ColorSpec::PerLed(v) => {
                out.extend(v.iter().copied().take(n));
                out.extend(std::iter::repeat_n(Color::BLACK, n.saturating_sub(v.len())));
            }
        }
    }
    Some(ColorSpec::PerLed(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::demo_devices;
    use crate::model::ZoneState;

    #[test]
    fn scaling_bounds_and_rounding() {
        let c = Color::new(255, 128, 1);
        assert_eq!(scale_color(c, 100), c);
        assert_eq!(scale_color(c, 0), Color::BLACK);
        assert_eq!(scale_color(c, 50), Color::new(128, 64, 1));
        assert_eq!(scale_color(c, 200), c);
        assert_eq!(scale_color(Color::new(10, 10, 10), 10), Color::new(1, 1, 1));
    }

    #[test]
    fn scaling_is_monotonic() {
        let mut prev = 0;
        for p in 0..=100u8 {
            let v = scale_color(Color::new(200, 0, 0), p).r;
            assert!(v >= prev);
            prev = v;
        }
    }

    #[test]
    fn scale_spec_and_params() {
        let s = scale_spec(
            &ColorSpec::PerLed(vec![Color::new(100, 100, 100), Color::new(50, 0, 0)]),
            50,
        );
        assert_eq!(
            s,
            ColorSpec::PerLed(vec![Color::new(50, 50, 50), Color::new(25, 0, 0)])
        );
        let p = ModeParams {
            speed: Some(3),
            brightness: None,
            direction: Some(1),
            colors: vec![Color::new(200, 100, 0)],
        };
        let q = scale_params(&p, 50);
        assert_eq!(q.colors, vec![Color::new(100, 50, 0)]);
        assert_eq!(q.speed, Some(3));
    }

    fn st(zones: Vec<ZoneState>) -> DeviceState {
        DeviceState {
            mode: None,
            mode_params: None,
            brightness: 100,
            zones,
        }
    }

    #[test]
    fn device_spec_collapses_and_expands() {
        let dev = &demo_devices()[1]; // 2 zones x 8 leds
        let red = Color::new(255, 0, 0);
        let blue = Color::new(0, 0, 255);
        let z = |zone, c| ZoneState {
            zone,
            color: ColorSpec::Solid(c),
        };
        assert_eq!(
            device_spec(dev, &st(vec![z(0, red), z(1, red)])),
            Some(ColorSpec::Solid(red))
        );
        let Some(ColorSpec::PerLed(v)) = device_spec(dev, &st(vec![z(0, red), z(1, blue)])) else {
            panic!("expected PerLed");
        };
        assert_eq!(v.len(), 16);
        assert_eq!(v[7], red);
        assert_eq!(v[8], blue);
        assert_eq!(device_spec(dev, &st(vec![z(0, red)])), None);
        assert_eq!(device_spec(dev, &st(vec![])), None);
    }
}
