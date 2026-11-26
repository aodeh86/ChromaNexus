//! Engine scenarios against the mock backend. Author: Adel Odeh (AO).

use std::sync::Arc;
use std::time::Duration;

use chroma_nexus_lib::backend::mock::{demo_devices, Call, MockBackend, MockHandle};
use chroma_nexus_lib::backend::{BackendError, BackendEvent};
use chroma_nexus_lib::engine::{self, EngineEvent, EngineHandle, EngineMsg};
use chroma_nexus_lib::model::*;
use chroma_nexus_lib::storage::profiles::key_for;
use tokio::sync::{mpsc, oneshot};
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

const RED: Color = Color::new(255, 0, 0);
const WHITE: Color = Color::new(255, 255, 255);

fn color_calls(mock: &MockHandle) -> Vec<(DeviceId, Option<u32>, ColorSpec)> {
    mock.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::SetColors { dev, zone, colors } => Some((dev, zone, colors)),
            _ => None,
        })
        .collect()
}

async fn next_event(
    rx: &mut mpsc::UnboundedReceiver<EngineEvent>,
    pred: impl Fn(&EngineEvent) -> bool,
) -> EngineEvent {
    timeout(Duration::from_secs(3), async {
        loop {
            let e = rx.recv().await.expect("event channel closed");
            if pred(&e) {
                return e;
            }
        }
    })
    .await
    .expect("timed out waiting for event")
}

async fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("condition never became true: {what}");
}

#[tokio::test]
async fn lists_demo_devices() {
    let r = rig().await;
    let d = r.engine.list_devices().await.unwrap();
    assert_eq!(d.len(), 6);
    let st = r.engine.backend_status().await.unwrap();
    assert_eq!(st.len(), 1);
    assert!(matches!(st[0].1, BackendStatus::Connected { .. }));
}

#[tokio::test]
async fn set_color_all_reaches_every_device() {
    let r = rig().await;
    r.engine.set_color(Target::All, RED).await.unwrap();
    let calls = color_calls(&r.mock);
    assert_eq!(calls.len(), 6);
    let mut devs: Vec<_> = calls.iter().map(|c| c.0.clone()).collect();
    devs.sort();
    devs.dedup();
    assert_eq!(devs.len(), 6);
    assert!(calls
        .iter()
        .all(|c| c.1.is_none() && c.2 == ColorSpec::Solid(RED)));
    let state = r.engine.get_state().await.unwrap();
    assert_eq!(state.len(), 6);
    assert_eq!(state[&id("motherboard")].zones.len(), 4);
}

#[tokio::test]
async fn zone_targeting_writes_only_that_zone() {
    let r = rig().await;
    r.engine
        .set_color(Target::Zone(id("motherboard"), 2), RED)
        .await
        .unwrap();
    assert_eq!(
        color_calls(&r.mock),
        vec![(id("motherboard"), Some(2), ColorSpec::Solid(RED))]
    );
    let err = r
        .engine
        .set_color(Target::Zone(id("motherboard"), 99), RED)
        .await
        .unwrap_err();
    assert_eq!(err.code, "not_found");
    let err = r
        .engine
        .set_color(Target::Device(id("nope")), RED)
        .await
        .unwrap_err();
    assert_eq!(err.code, "not_found");
}

#[tokio::test]
async fn unchanged_writes_are_skipped() {
    let r = rig().await;
    let t = Target::Device(id("gpu"));
    r.engine.set_color(t.clone(), RED).await.unwrap();
    r.engine.set_color(t.clone(), RED).await.unwrap();
    assert_eq!(r.mock.calls().len(), 1);
    r.engine.set_color(t.clone(), WHITE).await.unwrap();
    assert_eq!(r.mock.calls().len(), 2);
    r.engine.set_brightness(t.clone(), 100).await.unwrap();
    assert_eq!(r.mock.calls().len(), 2, "same brightness must not rewrite");
}

#[tokio::test]
async fn burst_of_writes_coalesces_to_latest() {
    let r = rig().await;
    let tx = r.engine.sender();
    let target = Target::Device(id("gpu"));
    let mut last_rx = None;
    for i in 0..50u8 {
        let (reply, rx) = oneshot::channel();
        tx.send(EngineMsg::SetColor {
            target: target.clone(),
            color: Color::new(i, 0, 0),
            reply,
        })
        .await
        .unwrap();
        last_rx = Some(rx);
    }
    last_rx.unwrap().await.unwrap().unwrap();
    assert_eq!(
        color_calls(&r.mock),
        vec![(id("gpu"), None, ColorSpec::Solid(Color::new(49, 0, 0)))]
    );
}

#[tokio::test]
async fn brightness_scales_colors_but_state_keeps_originals() {
    let r = rig().await;
    r.engine.set_color(Target::All, WHITE).await.unwrap();
    r.mock.clear_calls();
    r.engine.set_brightness(Target::All, 50).await.unwrap();
    let calls = color_calls(&r.mock);
    assert_eq!(calls.len(), 6);
    assert!(calls
        .iter()
        .all(|c| c.2 == ColorSpec::Solid(Color::new(128, 128, 128))));
    let st = r.engine.get_state().await.unwrap();
    let gpu = &st[&id("gpu")];
    assert_eq!(gpu.brightness, 50);
    assert_eq!(gpu.zones[0].color, ColorSpec::Solid(WHITE));
    // New color is scaled by the current brightness.
    r.mock.clear_calls();
    r.engine
        .set_color(Target::Device(id("gpu")), Color::new(100, 0, 0))
        .await
        .unwrap();
    assert_eq!(
        color_calls(&r.mock)[0].2,
        ColorSpec::Solid(Color::new(50, 0, 0))
    );
    // Off keeps colors, brightness restores them.
    r.engine.set_brightness(Target::All, 0).await.unwrap();
    r.engine.set_brightness(Target::All, 100).await.unwrap();
    let last = color_calls(&r.mock).pop().unwrap();
    assert!(matches!(last.2, ColorSpec::Solid(_)));
}

#[tokio::test]
async fn hardware_brightness_is_used_when_supported() {
    let mut devs = demo_devices();
    devs[2].caps.hw_brightness = true; // gpu
    let r = rig_with(devs).await;
    r.engine.set_color(Target::All, WHITE).await.unwrap();
    r.mock.clear_calls();
    r.engine
        .set_brightness(Target::Device(id("gpu")), 40)
        .await
        .unwrap();
    assert_eq!(
        r.mock.calls(),
        vec![Call::SetHwBrightness {
            dev: id("gpu"),
            value: 40
        }]
    );
    // Colors of a hardware-dimmed device are written unscaled.
    r.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    assert_eq!(color_calls(&r.mock)[0].2, ColorSpec::Solid(RED));
}

#[tokio::test]
async fn per_led_colors_are_split_by_zone() {
    let r = rig().await;
    let n = 16; // memory: 2 zones x 8
    let colors: Vec<Color> = (0..n).map(|i| Color::new(i as u8, 0, 0)).collect();
    r.engine
        .set_led_colors(id("memory"), None, colors.clone())
        .await
        .unwrap();
    let calls = color_calls(&r.mock);
    assert_eq!(calls, vec![(id("memory"), None, ColorSpec::PerLed(colors))]);
    let st = r.engine.get_state().await.unwrap();
    assert_eq!(st[&id("memory")].zones.len(), 2);
    r.mock.clear_calls();
    r.engine
        .set_led_colors(id("memory"), Some(1), vec![RED; 8])
        .await
        .unwrap();
    assert_eq!(
        color_calls(&r.mock),
        vec![(id("memory"), Some(1), ColorSpec::PerLed(vec![RED; 8]))]
    );
    let err = r
        .engine
        .set_led_colors(id("memory"), None, vec![])
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid_argument");
}

#[tokio::test]
async fn set_mode_validates_and_color_clears_it() {
    let r = rig().await;
    let params = ModeParams {
        speed: Some(40),
        brightness: None,
        direction: None,
        colors: vec![Color::new(200, 100, 0)],
    };
    r.engine
        .set_mode(id("gpu"), 2, params.clone())
        .await
        .unwrap();
    assert_eq!(
        r.mock.calls(),
        vec![Call::SetMode {
            dev: id("gpu"),
            mode: 2,
            params: params.clone()
        }]
    );
    let st = r.engine.get_state().await.unwrap();
    assert_eq!(st[&id("gpu")].mode, Some(2));
    let err = r.engine.set_mode(id("gpu"), 77, params).await.unwrap_err();
    assert_eq!(err.code, "invalid_argument");
    r.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    let st = r.engine.get_state().await.unwrap();
    assert_eq!(st[&id("gpu")].mode, None);
}

#[tokio::test]
async fn state_changed_events_are_emitted() {
    let mut r = rig().await;
    r.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    let e = next_event(
        &mut r.events,
        |e| matches!(e, EngineEvent::StateChanged(s) if s.id == id("gpu")),
    )
    .await;
    let EngineEvent::StateChanged(s) = e else {
        unreachable!()
    };
    assert_eq!(s.state.zones[0].color, ColorSpec::Solid(RED));
}

#[tokio::test]
async fn write_failure_is_reported_and_retried_later() {
    let r = rig().await;
    r.mock.inject_failure(Some(BackendError::Io("boom".into())));
    let err = r
        .engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap_err();
    assert_eq!(err.code, "io");
    // Target::All with every device failing also fails.
    assert!(r.engine.set_color(Target::All, RED).await.is_err());
    r.mock.inject_failure(None);
    r.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    assert_eq!(
        color_calls(&r.mock).len(),
        1,
        "failed write must not be cached"
    );
}

#[tokio::test]
async fn disconnect_updates_status_and_availability() {
    let mut r = rig().await;
    r.engine.set_color(Target::All, RED).await.unwrap();
    r.mock.disconnect().await;
    let e = next_event(&mut r.events, |e| {
        matches!(
            e,
            EngineEvent::BackendStatus(s) if matches!(s.status, BackendStatus::Unavailable { .. })
        )
    })
    .await;
    let EngineEvent::BackendStatus(s) = e else {
        unreachable!()
    };
    assert_eq!(s.backend, "mock");
    next_event(
        &mut r.events,
        |e| matches!(e, EngineEvent::Availability(a) if !a.available),
    )
    .await;
    let st = r.engine.backend_status().await.unwrap();
    assert!(matches!(st[0].1, BackendStatus::Unavailable { .. }));
    assert!(r
        .engine
        .list_devices()
        .await
        .unwrap()
        .iter()
        .all(|d| !d.available));
    let err = r
        .engine
        .set_color(Target::Device(id("gpu")), WHITE)
        .await
        .unwrap_err();
    assert_eq!(err.code, "not_connected");
}

#[tokio::test]
async fn reconnect_rewrites_known_state() {
    let mut r = rig().await;
    r.engine.set_color(Target::All, RED).await.unwrap();
    r.mock.disconnect().await;
    next_event(&mut r.events, |e| {
        matches!(e, EngineEvent::BackendStatus(_))
    })
    .await;
    r.mock.clear_calls();
    r.mock.reconnect().await;
    let mock = r.mock.clone();
    eventually("all devices rewritten", move || {
        color_calls(&mock).len() >= 6
    })
    .await;
    let calls = color_calls(&r.mock);
    assert!(calls.iter().all(|c| c.2 == ColorSpec::Solid(RED)));
    assert!(r
        .engine
        .list_devices()
        .await
        .unwrap()
        .iter()
        .all(|d| d.available));
}

#[tokio::test]
async fn availability_events_pass_through() {
    let mut r = rig().await;
    r.mock
        .emit(BackendEvent::Availability(id("gpu"), false))
        .await;
    let e = next_event(&mut r.events, |e| matches!(e, EngineEvent::Availability(_))).await;
    assert_eq!(
        e,
        EngineEvent::Availability(AvailabilityEvent {
            id: id("gpu"),
            available: false
        })
    );
}

#[tokio::test]
async fn devices_changed_is_debounced() {
    let mut r = rig().await;
    next_event(&mut r.events, |e| {
        matches!(e, EngineEvent::DevicesChanged(_))
    })
    .await;
    let mut fewer = demo_devices();
    fewer.pop();
    r.mock.set_devices(fewer);
    for _ in 0..4 {
        r.engine.rescan().await.unwrap();
    }
    let mut seen = vec![];
    let _ = timeout(Duration::from_millis(900), async {
        while let Some(e) = r.events.recv().await {
            if let EngineEvent::DevicesChanged(d) = e {
                seen.push(d.len());
            }
        }
    })
    .await;
    assert_eq!(seen, vec![5], "one coalesced event with the new list");
    // Rescan without change emits nothing.
    r.engine.rescan().await.unwrap();
    let quiet = timeout(Duration::from_millis(500), async {
        loop {
            if let Some(EngineEvent::DevicesChanged(_)) = r.events.recv().await {
                return;
            }
        }
    })
    .await;
    assert!(quiet.is_err());
}

fn profile_with_ghost(devices: &[Device], ghost: MatchKey) -> Profile {
    let st = |c: Color| DeviceState {
        mode: None,
        mode_params: None,
        brightness: 100,
        zones: vec![ZoneState {
            zone: 0,
            color: ColorSpec::Solid(c),
        }],
    };
    let mut pds: Vec<ProfileDevice> = devices
        .iter()
        .map(|d| ProfileDevice {
            match_key: key_for(d),
            state: DeviceState {
                zones: d
                    .zones
                    .iter()
                    .map(|z| ZoneState {
                        zone: z.id,
                        color: ColorSpec::Solid(RED),
                    })
                    .collect(),
                ..st(RED)
            },
        })
        .collect();
    pds.push(ProfileDevice {
        match_key: ghost,
        state: st(Color::new(0, 255, 0)),
    });
    Profile {
        schema: 1,
        name: "Test".into(),
        created: "2026-01-01T00:00:00Z".into(),
        modified: "2026-01-01T00:00:00Z".into(),
        global_brightness: 100,
        devices: pds,
        effect: None,
    }
}

fn ghost_device() -> Device {
    let mut d = demo_devices().remove(2);
    d.id = id("late-gpu");
    d.name = "Late GPU".into();
    d.location = "mock://late".into();
    d.hw.vid = Some(0xAAAA);
    d.hw.pid = Some(0xBBBB);
    d
}

#[tokio::test]
async fn apply_profile_reports_missing_and_applies_rest() {
    let mut r = rig().await;
    let devs = r.engine.list_devices().await.unwrap();
    let p = profile_with_ghost(&devs, key_for(&ghost_device()));
    let report = r.engine.apply_profile(p).await.unwrap();
    assert_eq!(report.applied, 6);
    assert_eq!(report.missing.len(), 1);
    assert_eq!(report.missing[0].name, "Late GPU");
    let calls = color_calls(&r.mock);
    assert_eq!(calls.len(), 6);
    assert!(calls.iter().all(|c| c.2 == ColorSpec::Solid(RED)));
    let e = next_event(&mut r.events, |e| {
        matches!(e, EngineEvent::ProfileApplied(_))
    })
    .await;
    let EngineEvent::ProfileApplied(pa) = e else {
        unreachable!()
    };
    assert_eq!(pa.name, "Test");
    assert_eq!(pa.report.applied, 6);
}

#[tokio::test]
async fn late_device_gets_profile_when_it_appears() {
    let r = rig().await;
    let devs = r.engine.list_devices().await.unwrap();
    let p = profile_with_ghost(&devs, key_for(&ghost_device()));
    r.engine.apply_profile(p).await.unwrap();
    r.mock.clear_calls();
    let mut all = demo_devices();
    all.push(ghost_device());
    r.mock.set_devices(all);
    r.engine.rescan().await.unwrap();
    let mock = r.mock.clone();
    eventually("late device written", move || {
        color_calls(&mock)
            .iter()
            .any(|c| c.0 == id("late-gpu") && c.2 == ColorSpec::Solid(Color::new(0, 255, 0)))
    })
    .await;
    // Only the new device was written: the others are unchanged.
    assert_eq!(color_calls(&r.mock).len(), 1);
}

#[tokio::test]
async fn capture_contains_only_touched_devices() {
    let r = rig().await;
    r.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    r.engine.set_brightness(Target::All, 70).await.unwrap();
    let p = r.engine.capture("Snap".into()).await.unwrap();
    assert_eq!(p.name, "Snap");
    assert_eq!(p.global_brightness, 70);
    assert_eq!(p.devices.len(), 1);
    assert_eq!(p.devices[0].match_key.device_id, id("gpu"));
    assert_eq!(p.devices[0].state.brightness, 70);
    assert!(r.engine.capture("  ".into()).await.is_err());
}

#[tokio::test]
async fn shutdown_stops_backend() {
    let r = rig().await;
    r.engine.shutdown().await;
    assert!(r.engine.list_devices().await.is_err());
}

#[tokio::test]
async fn replace_backend_restarts_the_slot() {
    let r = rig().await;
    assert!(!r.engine.list_devices().await.unwrap().is_empty());
    r.engine
        .replace_backend(Box::new(MockBackend::new(vec![])))
        .await
        .unwrap();
    timeout(Duration::from_secs(3), async {
        while !r.engine.list_devices().await.unwrap().is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("devices of the new backend instance");
}
