//! Effect ticker scenarios against the mock backend. Author: Adel Odeh (AO).

use std::sync::Arc;
use std::time::{Duration, Instant};

use chroma_nexus_lib::backend::mock::{demo_devices, Call, MockBackend, MockHandle};
use chroma_nexus_lib::conflicts::{ConflictSettings, ExclusionRule};
use chroma_nexus_lib::effects::{builtin, EffectParams};
use chroma_nexus_lib::engine::{self, EngineEvent, EngineHandle};
use chroma_nexus_lib::model::*;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

struct Rig {
    engine: EngineHandle,
    mock: MockHandle,
    events: mpsc::UnboundedReceiver<EngineEvent>,
}

async fn rig_with(devices: Vec<Device>) -> Rig {
    let b = MockBackend::new(devices);
    let mock = b.handle();
    let (tx, events) = mpsc::unbounded_channel();
    let engine = engine::spawn(
        vec![Box::new(b)],
        vec!["openrgb".into(), "dynlight".into()],
        Arc::new(tx),
    );
    engine.wait_ready().await.unwrap();
    Rig {
        engine,
        mock,
        events,
    }
}

async fn rig() -> Rig {
    rig_with(demo_devices()).await
}

fn id(key: &str) -> DeviceId {
    DeviceId::new("mock", key)
}

fn eref(effect: &str, params: &EffectParams) -> EffectRef {
    EffectRef {
        id: effect.into(),
        params: serde_json::to_value(params).unwrap(),
    }
}

fn frames(mock: &MockHandle) -> Vec<Vec<(DeviceId, Vec<Color>)>> {
    mock.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::ApplyFrame(f) => Some(f),
            _ => None,
        })
        .collect()
}

async fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn idle_engine_sends_no_frames() {
    let r = rig().await;
    sleep(Duration::from_millis(250)).await;
    assert!(frames(&r.mock).is_empty());
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
}

#[tokio::test]
async fn ticker_starts_covers_all_devices_and_stops() {
    let mut r = rig().await;
    let n = r
        .engine
        .start_effect(eref("rainbow_wave", &EffectParams::default()))
        .await
        .unwrap();
    assert_eq!(n, 6);
    eventually("frames", || frames(&r.mock).len() >= 4).await;
    let f = &frames(&r.mock)[0];
    assert_eq!(f.len(), 6, "all devices in one batched call");
    let dev = demo_devices();
    for (id, colors) in f {
        let d = dev.iter().find(|d| &d.id == id).unwrap();
        assert_eq!(colors.len(), d.led_count as usize);
    }
    assert!(r.engine.get_effect().await.unwrap().is_some());
    // The UI is told.
    let mut saw = false;
    while let Ok(e) = r.events.try_recv() {
        saw |= matches!(e, EngineEvent::EffectChanged(Some(_)));
    }
    assert!(saw, "effect://changed (started)");

    r.engine.stop_effect().await.unwrap();
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
    sleep(Duration::from_millis(60)).await;
    let after = r.mock.calls().len();
    sleep(Duration::from_millis(300)).await;
    assert_eq!(r.mock.calls().len(), after, "no writes once stopped");
    let mut saw_none = false;
    while let Ok(e) = r.events.try_recv() {
        saw_none |= matches!(e, EngineEvent::EffectChanged(None));
    }
    assert!(saw_none);
}

#[tokio::test]
async fn fps_is_capped() {
    for (fps, max, min) in [(15u8, 17usize, 8usize), (30, 33, 18)] {
        let r = rig().await;
        let p = EffectParams {
            fps,
            ..EffectParams::default()
        };
        r.engine
            .start_effect(eref("color_cycle", &p))
            .await
            .unwrap();
        sleep(Duration::from_millis(1_000)).await;
        r.engine.stop_effect().await.unwrap();
        let n = frames(&r.mock).len();
        assert!(n <= max, "fps {fps}: {n} frames in 1 s");
        assert!(n >= min, "fps {fps}: only {n} frames in 1 s");
    }
}

#[tokio::test]
async fn static_effect_sends_once() {
    let r = rig().await;
    r.engine
        .start_effect(eref("static_gradient", &EffectParams::default()))
        .await
        .unwrap();
    eventually("first frame", || !frames(&r.mock).is_empty()).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(frames(&r.mock).len(), 1, "no ticker for a static look");
}

#[tokio::test]
async fn targets_limit_the_devices() {
    let r = rig().await;
    let p = EffectParams {
        targets: Some(vec![id("gpu"), id("memory")]),
        ..EffectParams::default()
    };
    let n = r.engine.start_effect(eref("breathing", &p)).await.unwrap();
    assert_eq!(n, 2);
    eventually("frames", || !frames(&r.mock).is_empty()).await;
    for f in frames(&r.mock) {
        let ids: Vec<_> = f.iter().map(|(i, _)| i.clone()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&id("gpu")) && ids.contains(&id("memory")));
    }
}

#[tokio::test]
async fn yielded_devices_are_skipped() {
    let r = rig().await;
    r.engine
        .set_conflicts(
            vec![],
            ConflictSettings {
                rules: vec![ExclusionRule::Device(id("keyboard"))],
                ..ConflictSettings::default()
            },
        )
        .await
        .unwrap();
    let n = r
        .engine
        .start_effect(eref("fire", &EffectParams::default()))
        .await
        .unwrap();
    assert_eq!(n, 5);
    eventually("frames", || frames(&r.mock).len() >= 3).await;
    for f in frames(&r.mock) {
        assert!(f.iter().all(|(i, _)| *i != id("keyboard")));
    }

    // Yielding mid-run takes effect without a restart.
    r.engine
        .set_conflicts(
            vec![],
            ConflictSettings {
                rules: vec![
                    ExclusionRule::Device(id("keyboard")),
                    ExclusionRule::Device(id("gpu")),
                ],
                ..ConflictSettings::default()
            },
        )
        .await
        .unwrap();
    sleep(Duration::from_millis(120)).await;
    r.mock.clear_calls();
    eventually("frames", || frames(&r.mock).len() >= 3).await;
    for f in frames(&r.mock) {
        assert_eq!(f.len(), 4);
        assert!(f.iter().all(|(i, _)| *i != id("gpu")));
    }
}

#[tokio::test]
async fn all_off_stops_ticker_immediately() {
    let r = rig().await;
    r.engine
        .start_effect(eref("aurora", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 2).await;
    r.engine.set_brightness(Target::All, 0).await.unwrap();
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
    sleep(Duration::from_millis(60)).await;
    // Devices without a stored state were blacked out in one frame.
    let last = frames(&r.mock).pop().unwrap();
    assert!(last
        .iter()
        .all(|(_, c)| c.iter().all(|c| *c == Color::BLACK)));
    let n = r.mock.calls().len();
    sleep(Duration::from_millis(300)).await;
    assert_eq!(r.mock.calls().len(), n, "ticker is gone");
}

#[tokio::test]
async fn effect_brings_lights_back_after_all_off() {
    let r = rig().await;
    r.engine.set_brightness(Target::All, 0).await.unwrap();
    r.engine
        .start_effect(eref("static_gradient", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frame", || !frames(&r.mock).is_empty()).await;
    let f = &frames(&r.mock)[0];
    assert!(f.iter().any(|(_, c)| c.iter().any(|c| *c != Color::BLACK)));
}

#[tokio::test]
async fn manual_color_releases_that_device_only() {
    let r = rig().await;
    r.engine
        .start_effect(eref("color_cycle", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 2).await;
    r.engine
        .set_color(Target::Device(id("gpu")), Color::new(1, 2, 3))
        .await
        .unwrap();
    sleep(Duration::from_millis(100)).await;
    r.mock.clear_calls();
    eventually("frames", || frames(&r.mock).len() >= 2).await;
    for f in frames(&r.mock) {
        assert_eq!(f.len(), 5);
        assert!(f.iter().all(|(i, _)| *i != id("gpu")));
    }
    assert!(r.engine.get_effect().await.unwrap().is_some());
}

#[tokio::test]
async fn manual_takeover_of_everything_ends_effect() {
    let r = rig().await;
    r.engine
        .start_effect(eref("color_cycle", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frames", || !frames(&r.mock).is_empty()).await;
    r.engine
        .set_color(Target::All, Color::new(9, 9, 9))
        .await
        .unwrap();
    sleep(Duration::from_millis(100)).await;
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
}

#[tokio::test]
async fn unknown_effect_and_bad_params_are_rejected() {
    let r = rig().await;
    assert!(r
        .engine
        .start_effect(eref("nope", &EffectParams::default()))
        .await
        .is_err());
    let bad = EffectRef {
        id: "neon".into(),
        params: serde_json::json!({"speed": "fast"}),
    };
    assert!(r.engine.start_effect(bad).await.is_err());
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
}

#[tokio::test]
async fn scene_with_effect_starts_it_and_capture_saves_it() {
    let r = rig().await;
    let scene = builtin::find("Neon Tokyo").unwrap();
    let report = r
        .engine
        .apply_profile(builtin::to_profile(&scene))
        .await
        .unwrap();
    assert_eq!(report.applied, 6);
    assert!(report.missing.is_empty());
    eventually("frames", || frames(&r.mock).len() >= 2).await;
    let got = r.engine.get_effect().await.unwrap().unwrap();
    assert_eq!(got.id, "neon_pulse");
    let p = r.engine.capture("mine".into()).await.unwrap();
    assert_eq!(p.effect.as_ref().map(|e| e.id.as_str()), Some("neon_pulse"));

    // A scene without an effect replaces it.
    let mut plain = builtin::to_profile(&scene);
    plain.effect = None;
    r.engine.apply_profile(plain).await.unwrap();
    assert_eq!(r.engine.get_effect().await.unwrap(), None);
    let n = frames(&r.mock).len();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(frames(&r.mock).len(), n);
}

#[tokio::test]
async fn every_builtin_scene_runs() {
    for s in builtin::scenes() {
        let r = rig().await;
        let n = r
            .engine
            .apply_profile(builtin::to_profile(&s))
            .await
            .unwrap();
        assert_eq!(n.applied, 6, "{}", s.name);
        eventually(&s.name, || !frames(&r.mock).is_empty()).await;
    }
}

#[tokio::test]
async fn hardware_mode_is_used_when_asked() {
    let r = rig().await;
    let p = EffectParams {
        hardware: true,
        targets: Some(vec![id("gpu")]),
        ..EffectParams::default()
    };
    let n = r.engine.start_effect(eref("breathing", &p)).await.unwrap();
    assert_eq!(n, 1);
    eventually("set_mode", || {
        r.mock
            .calls()
            .iter()
            .any(|c| matches!(c, Call::SetMode { dev, mode: 2, .. } if *dev == id("gpu")))
    })
    .await;
    sleep(Duration::from_millis(200)).await;
    assert!(frames(&r.mock).is_empty(), "zero CPU: no software frames");
    // An effect without a hardware equivalent falls back to software.
    let q = EffectParams {
        hardware: true,
        targets: Some(vec![id("gpu")]),
        ..EffectParams::default()
    };
    r.engine.start_effect(eref("aurora", &q)).await.unwrap();
    eventually("frames", || !frames(&r.mock).is_empty()).await;
}

#[tokio::test]
async fn stop_restores_stored_colors() {
    let r = rig().await;
    r.engine
        .set_color(Target::All, Color::new(10, 20, 30))
        .await
        .unwrap();
    r.engine
        .start_effect(eref("comet", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 2).await;
    r.mock.clear_calls();
    r.engine.stop_effect().await.unwrap();
    sleep(Duration::from_millis(50)).await;
    let restored = r.mock.calls().into_iter().any(|c| {
        matches!(c, Call::SetColors { colors: ColorSpec::Solid(c), .. } if c == Color::new(10, 20, 30))
    });
    assert!(restored, "stored static colors are written back");
}

/// Process CPU time (user + kernel) in seconds.
#[cfg(windows)]
fn cpu_seconds() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).unwrap();
    }
    let t = |f: FILETIME| {
        ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) as f64 / 1e7
    };
    t(k) + t(u)
}

/// `cargo test cpu_cost -- --ignored --nocapture`
#[cfg(windows)]
#[tokio::test]
#[ignore = "measurement, takes 12 s"]
async fn cpu_cost_with_mock_backend() {
    let r = rig().await;
    for (name, fx) in [
        ("rainbow_wave", "rainbow_wave"),
        ("fire", "fire"),
        ("aurora", "aurora"),
    ] {
        r.engine
            .start_effect(eref(fx, &EffectParams::default()))
            .await
            .unwrap();
        sleep(Duration::from_millis(500)).await;
        r.mock.clear_calls();
        let (c0, t0) = (cpu_seconds(), Instant::now());
        sleep(Duration::from_secs(4)).await;
        let (c1, t1) = (cpu_seconds(), Instant::now());
        let n = frames(&r.mock).len();
        println!(
            "{name}: {n} frames in {:.1}s, process CPU {:.2}% of one core (includes the mock recording every frame)",
            (t1 - t0).as_secs_f64(),
            (c1 - c0) / (t1 - t0).as_secs_f64() * 100.0
        );
    }
    r.engine.stop_effect().await.unwrap();
    sleep(Duration::from_millis(100)).await;
    let (c0, t0) = (cpu_seconds(), Instant::now());
    sleep(Duration::from_secs(2)).await;
    let (c1, t1) = (cpu_seconds(), Instant::now());
    println!(
        "idle: process CPU {:.3}% of one core",
        (c1 - c0) / (t1 - t0).as_secs_f64() * 100.0
    );
    let _ = timeout(Duration::from_millis(1), sleep(Duration::from_millis(1))).await;
}

/// Pure compute cost of one frame for the six demo devices (176 LEDs).
#[test]
#[ignore = "measurement"]
fn frame_compute_cost() {
    use chroma_nexus_lib::effects::runner::Runner;
    use chroma_nexus_lib::effects::{DeviceLayout, Layout};
    let devs = demo_devices();
    for fx in [
        "neon",
        "neon_pulse",
        "breathing",
        "color_cycle",
        "rainbow_wave",
        "comet",
        "fire",
        "aurora",
    ] {
        let mut r = Runner::new(fx, &EffectParams::default()).unwrap();
        let layout = Layout {
            devices: devs.iter().filter_map(DeviceLayout::from_device).collect(),
        };
        let pcts = vec![100; layout.devices.len()];
        r.set_layout(layout, pcts);
        let n = 20_000;
        let t = Instant::now();
        for _ in 0..n {
            r.step(Duration::from_millis(33));
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / f64::from(n);
        println!(
            "{fx}: {us:.1} us/frame -> {:.4}% of one core at 30 fps",
            us * 30.0 / 1e6 * 100.0
        );
    }
}

fn speed_of(r: &Option<EffectRef>) -> u64 {
    r.as_ref().unwrap().params["speed"].as_u64().unwrap()
}

#[tokio::test]
async fn update_params_retunes_without_restart() {
    let mut r = rig().await;
    let p = EffectParams {
        speed: 20,
        ..EffectParams::default()
    };
    r.engine
        .start_effect(eref("rainbow_wave", &p))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 3).await;
    while r.events.try_recv().is_ok() {}
    let q = EffectParams {
        speed: 90,
        brightness: 40,
        ..p.clone()
    };
    r.engine.update_effect_params(q).await.unwrap();
    let eff = r.engine.get_effect().await.unwrap();
    assert_eq!(speed_of(&eff), 90);
    assert_eq!(eff.as_ref().unwrap().params["brightness"], 40);
    // No restart: no device was handed a mode or blackout, and frames keep coming.
    assert!(!r
        .mock
        .calls()
        .iter()
        .any(|c| matches!(c, Call::SetMode { .. } | Call::SetColors { .. })));
    let n = frames(&r.mock).len();
    eventually("frames continue", || frames(&r.mock).len() > n + 2).await;
    let last = frames(&r.mock).pop().unwrap();
    let max = last
        .iter()
        .flat_map(|(_, c)| c)
        .map(|c| c.r.max(c.g).max(c.b))
        .max();
    assert!(max.unwrap() <= 102, "brightness 40 applied");
    let mut saw = false;
    while let Ok(e) = r.events.try_recv() {
        saw |= matches!(e, EngineEvent::EffectChanged(Some(_)));
    }
    assert!(saw, "UI is told of the new params");
}

#[tokio::test]
async fn update_params_without_effect_is_an_error() {
    let r = rig().await;
    let e = r
        .engine
        .update_effect_params(EffectParams::default())
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}

fn solids(mock: &MockHandle, dev: &DeviceId) -> Vec<Color> {
    mock.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::SetColors {
                dev: d,
                zone: None,
                colors: ColorSpec::Solid(c),
            } if &d == dev => Some(c),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn compat_device_gets_paced_solid_colors_not_frames() {
    let r = rig().await;
    let mb = id("motherboard");
    r.engine.set_compat_static(mb.clone(), true).await.unwrap();
    assert_eq!(r.engine.list_compat().await.unwrap(), vec![mb.clone()]);
    r.engine
        .start_effect(eref(
            "color_cycle",
            &EffectParams {
                speed: 100,
                ..EffectParams::default()
            },
        ))
        .await
        .unwrap();
    sleep(Duration::from_millis(1_000)).await;
    r.engine.stop_effect().await.unwrap();
    let s = solids(&r.mock, &mb);
    assert!(s.len() >= 4, "only {} solid writes", s.len());
    // 10 per second at most (plus the blackout when the effect stops).
    assert!(s.len() <= 12, "{} solid writes in 1 s", s.len());
    assert!(s.windows(2).all(|w| w[0] != w[1] || w[0] == Color::BLACK));
    // Routing: never part of a frame; every other device still is.
    let fs = frames(&r.mock);
    assert!(fs.iter().all(|f| f.iter().all(|(d, _)| d != &mb)));
    assert!(fs.iter().any(|f| f.len() == 5));
}

#[tokio::test]
async fn compat_off_returns_device_to_frames() {
    let r = rig().await;
    let mb = id("motherboard");
    r.engine.set_compat_static(mb.clone(), true).await.unwrap();
    r.engine
        .start_effect(eref("color_cycle", &EffectParams::default()))
        .await
        .unwrap();
    sleep(Duration::from_millis(200)).await;
    r.engine.set_compat_static(mb.clone(), false).await.unwrap();
    eventually("motherboard in frames", || {
        frames(&r.mock)
            .iter()
            .any(|f| f.iter().any(|(d, _)| d == &mb))
    })
    .await;
}

#[tokio::test]
async fn compat_setting_persists_and_unknown_device_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let spawn = || async {
        let e = engine::spawn_with_dir(
            vec![Box::new(MockBackend::demo())],
            vec!["openrgb".into()],
            Arc::new(engine::NullEmitter),
            dir.path().to_path_buf(),
        );
        e.wait_ready().await.unwrap();
        e
    };
    let e = spawn().await;
    e.set_compat_static(id("gpu"), true).await.unwrap();
    assert_eq!(
        e.set_compat_static(id("nope"), true)
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    e.shutdown().await;
    let e = spawn().await;
    assert_eq!(e.list_compat().await.unwrap(), vec![id("gpu")]);
}

#[tokio::test]
async fn known_mouse_is_seeded_from_its_hid_location() {
    let mut devs = demo_devices();
    devs.truncate(1);
    devs[0].location = r"HID: \\?\HID#VID_2516&PID_0101&MI_00#7&abc".into();
    let r = rig_with(devs).await;
    // Seeding runs on the engine's first write cycle.
    r.engine.set_brightness(Target::All, 100).await.unwrap();
    for _ in 0..100 {
        if r.engine.list_compat().await.unwrap().len() == 1 {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("mouse was not seeded");
}

#[tokio::test]
async fn switching_effects_needs_no_stop_and_never_blacks_out() {
    let r = rig().await;
    r.engine
        .start_effect(eref("rainbow_wave", &EffectParams::default()))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 3).await;
    let n = r
        .engine
        .start_effect(eref("comet", &EffectParams::default()))
        .await
        .unwrap();
    assert_eq!(n, 6);
    assert_eq!(r.engine.get_effect().await.unwrap().unwrap().id, "comet");
    let before = frames(&r.mock).len();
    eventually("frames continue", || frames(&r.mock).len() > before + 2).await;
    // The replaced effect hands over without a blackout or a mode write.
    assert!(!r
        .mock
        .calls()
        .iter()
        .any(|c| matches!(c, Call::SetColors { .. } | Call::SetMode { .. })));
}

#[tokio::test]
async fn color_changes_apply_in_place() {
    let r = rig().await;
    let red = EffectParams {
        colors: vec![Color::new(255, 0, 0)],
        ..EffectParams::default()
    };
    r.engine
        .start_effect(eref("breathing", &red))
        .await
        .unwrap();
    eventually("frames", || frames(&r.mock).len() >= 3).await;
    let blue = EffectParams {
        colors: vec![Color::new(0, 0, 255)],
        ..red
    };
    r.engine.update_effect_params(blue).await.unwrap();
    let n = frames(&r.mock).len();
    eventually("blue frames", || {
        frames(&r.mock)
            .iter()
            .skip(n)
            .any(|f| f.iter().flat_map(|(_, c)| c).any(|c| c.b > 0 && c.r == 0))
    })
    .await;
    assert!(!r
        .mock
        .calls()
        .iter()
        .any(|c| matches!(c, Call::SetColors { .. })));
}

// ---- devices excluded from effects follow the scene's main color -------------------------

struct Pair {
    engine: EngineHandle,
    mock: MockHandle,
    kb: MockHandle,
}

async fn pair() -> Pair {
    let mut kb_dev = demo_devices().remove(0);
    kb_dev.id = DeviceId::new("nzxt", "kb");
    kb_dev.backend = "nzxt".into();
    kb_dev.hw.vid = Some(0x1E71);
    kb_dev.hw.pid = Some(0x2007);
    let a = MockBackend::new(demo_devices());
    let b = MockBackend::with_id("nzxt", vec![kb_dev]);
    let (mock, kb) = (a.handle(), b.handle());
    let (tx, _events) = mpsc::unbounded_channel();
    let engine = engine::spawn(
        vec![Box::new(a), Box::new(b)],
        vec!["openrgb".into(), "dynlight".into()],
        Arc::new(tx),
    );
    engine.wait_ready().await.unwrap();
    for _ in 0..300 {
        let devs = engine.list_devices().await.unwrap();
        if devs.iter().any(|d| d.id == kb_id()) {
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    Pair { engine, mock, kb }
}

fn kb_id() -> DeviceId {
    DeviceId::new("nzxt", "kb")
}

fn kb_solids(kb: &MockHandle) -> Vec<Color> {
    kb.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::SetColors {
                dev,
                zone: None,
                colors: ColorSpec::Solid(c),
            } if dev == kb_id() => Some(c),
            _ => None,
        })
        .collect()
}

fn params_with(colors: Vec<Color>) -> EffectParams {
    EffectParams {
        colors,
        ..EffectParams::default()
    }
}

#[tokio::test]
async fn excluded_device_gets_one_static_color_per_scene() {
    let p = pair().await;
    let red = Color::new(255, 0, 0);
    let blue = Color::new(0, 0, 255);
    p.engine
        .start_effect(eref("strobe", &params_with(vec![red])))
        .await
        .unwrap();
    eventually("frames", || frames(&p.mock).len() >= 5).await;
    assert_eq!(kb_solids(&p.kb), vec![red]);

    // Speed and brightness do not touch it.
    let mut q = params_with(vec![red]);
    q.speed = 90;
    q.brightness = 40;
    p.engine.update_effect_params(q.clone()).await.unwrap();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_solids(&p.kb), vec![red]);

    // A new color is one more write.
    q.colors = vec![blue];
    p.engine.update_effect_params(q).await.unwrap();
    eventually("blue", || kb_solids(&p.kb).len() == 2).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_solids(&p.kb), vec![red, blue]);
    // Every write is one whole-device call (zone None): the backend fans it out to both zones.
    let all_sets =
        p.kb.calls()
            .iter()
            .filter(|c| matches!(c, Call::SetColors { .. }))
            .count();
    assert_eq!(all_sets, 2);

    // Replacing with the same color writes nothing.
    p.engine
        .start_effect(eref("neon", &params_with(vec![blue])))
        .await
        .unwrap();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_solids(&p.kb), vec![red, blue]);

    // Never a frame.
    assert!(!p
        .kb
        .calls()
        .iter()
        .any(|c| matches!(c, Call::ApplyFrame(_))));
}

#[tokio::test]
async fn excluded_device_is_restored_once_on_stop() {
    let p = pair().await;
    let stored = Color::new(10, 200, 30);
    p.engine
        .set_color(Target::Device(kb_id()), stored)
        .await
        .unwrap();
    p.kb.clear_calls();
    p.engine
        .start_effect(eref(
            "comet",
            &params_with(vec![Color::new(255, 0, 0), Color::new(0, 255, 0)]),
        ))
        .await
        .unwrap();
    eventually("scene color", || kb_solids(&p.kb).len() == 1).await;
    p.engine.stop_effect().await.unwrap();
    eventually("restore", || kb_solids(&p.kb).len() == 2).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_solids(&p.kb), vec![Color::new(255, 0, 0), stored]);
}

#[tokio::test]
async fn effects_without_colors_use_a_fixed_representative() {
    let p = pair().await;
    p.engine
        .start_effect(eref("fire", &EffectParams::default()))
        .await
        .unwrap();
    eventually("fire", || !kb_solids(&p.kb).is_empty()).await;
    assert_eq!(kb_solids(&p.kb), vec![Color::new(0xFF, 0x5A, 0x14)]);
}

// ---- devices with onboard animations --------------------------------------------------------

fn kb_onboard(kb: &MockHandle) -> Vec<(String, EffectParams)> {
    kb.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Onboard {
                dev,
                effect_id,
                params,
            } if dev == kb_id() => Some((effect_id, params)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn onboard_effect_is_one_write_per_change_and_none_per_frame() {
    let p = pair().await;
    p.kb.accept_onboard(true);
    p.engine
        .start_effect(eref("rainbow_wave", &EffectParams::default()))
        .await
        .unwrap();
    // Plenty of frames go to the other device; the keyboard gets one write and no frames.
    eventually("frames", || frames(&p.mock).len() >= 10).await;
    assert_eq!(kb_onboard(&p.kb).len(), 1);
    assert_eq!(kb_onboard(&p.kb)[0].0, "rainbow_wave");
    assert!(kb_solids(&p.kb).is_empty());
    assert!(!p
        .kb
        .calls()
        .iter()
        .any(|c| matches!(c, Call::ApplyFrame(_))));

    // Brightness alone changes nothing on the keyboard.
    let mut q = EffectParams {
        brightness: 30,
        ..EffectParams::default()
    };
    p.engine.update_effect_params(q.clone()).await.unwrap();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_onboard(&p.kb).len(), 1);

    // A burst of speed changes is held back and coalesced into one later write.
    for s in [60u8, 70, 80, 90] {
        q.speed = s;
        p.engine.update_effect_params(q.clone()).await.unwrap();
    }
    sleep(Duration::from_millis(500)).await;
    assert_eq!(
        kb_onboard(&p.kb).len(),
        1,
        "speed must wait for the 2 s gap"
    );
    eventually("coalesced speed write", || kb_onboard(&p.kb).len() == 2).await;
    sleep(Duration::from_millis(300)).await;
    let all = kb_onboard(&p.kb);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].1.speed, 90);
}

#[tokio::test]
async fn onboard_effect_rewrites_on_replace_and_color_change_only() {
    let p = pair().await;
    p.kb.accept_onboard(true);
    let a = vec![Color::new(255, 0, 0), Color::new(0, 255, 0)];
    p.engine
        .start_effect(eref("aurora", &params_with(a.clone())))
        .await
        .unwrap();
    eventually("first", || kb_onboard(&p.kb).len() == 1).await;
    // Same scene again: nothing.
    p.engine
        .start_effect(eref("aurora", &params_with(a.clone())))
        .await
        .unwrap();
    sleep(Duration::from_millis(200)).await;
    assert_eq!(kb_onboard(&p.kb).len(), 1);
    // New colors: one write at once.
    p.engine
        .update_effect_params(params_with(vec![
            Color::new(0, 0, 255),
            Color::new(255, 0, 255),
        ]))
        .await
        .unwrap();
    eventually("recolor", || kb_onboard(&p.kb).len() == 2).await;
    // A scene with no matching animation falls back to one static color.
    p.engine
        .start_effect(eref("strobe", &params_with(vec![Color::new(9, 9, 9)])))
        .await
        .unwrap();
    eventually("static", || kb_solids(&p.kb) == vec![Color::new(9, 9, 9)]).await;
    assert_eq!(kb_onboard(&p.kb).len(), 2);
}

#[tokio::test]
async fn onboard_effect_gives_back_the_stored_color_or_black() {
    let p = pair().await;
    p.kb.accept_onboard(true);
    let stored = Color::new(10, 200, 30);
    p.engine
        .set_color(Target::Device(kb_id()), stored)
        .await
        .unwrap();
    p.kb.clear_calls();
    p.engine
        .start_effect(eref("color_cycle", &EffectParams::default()))
        .await
        .unwrap();
    eventually("onboard", || kb_onboard(&p.kb).len() == 1).await;
    p.engine.stop_effect().await.unwrap();
    eventually("restore", || kb_solids(&p.kb) == vec![stored]).await;

    // Nothing stored: the animation is ended with black.
    let q = pair().await;
    q.kb.accept_onboard(true);
    q.engine
        .start_effect(eref("color_cycle", &EffectParams::default()))
        .await
        .unwrap();
    eventually("onboard", || kb_onboard(&q.kb).len() == 1).await;
    q.engine.stop_effect().await.unwrap();
    eventually("black", || kb_solids(&q.kb) == vec![Color::BLACK]).await;
}
