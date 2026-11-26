//! Resizable zones: command, validation, persistence, reapply. Author: Adel Odeh (AO).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chroma_nexus_lib::backend::mock::{demo_devices, Call, MockBackend, MockHandle};
use chroma_nexus_lib::engine::{self, EngineHandle, NullEmitter};
use chroma_nexus_lib::model::*;
use chroma_nexus_lib::storage::zones;
use tokio::time::sleep;

fn mb() -> DeviceId {
    DeviceId::new("mock", "motherboard")
}

async fn rig(dir: &Path) -> (EngineHandle, MockHandle) {
    let b = MockBackend::demo();
    let mock = b.handle();
    let e = engine::spawn_with_dir(
        vec![Box::new(b)],
        vec!["openrgb".into()],
        Arc::new(NullEmitter),
        dir.to_path_buf(),
    );
    e.wait_ready().await.unwrap();
    (e, mock)
}

async fn zone_len(e: &EngineHandle, zone: u32) -> usize {
    let d = e.list_devices().await.unwrap();
    let d = d.iter().find(|d| d.id == mb()).unwrap();
    d.zones[zone as usize].leds.len()
}

async fn wait_len(e: &EngineHandle, zone: u32, want: usize) {
    for _ in 0..100 {
        if zone_len(e, zone).await == want {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("zone {zone} never reached {want} LEDs");
}

#[tokio::test]
async fn resize_returns_updated_device_and_calls_backend() {
    let dir = tempfile::tempdir().unwrap();
    let (e, mock) = rig(dir.path()).await;
    let d = e.resize_zone(mb(), 3, 24).await.unwrap();
    assert_eq!(d.zones[3].leds.len(), 24);
    assert_eq!(d.zones[3].resizable, Some((1, 60)));
    assert_eq!(d.led_count, 10 + 12 + 10 + 24);
    assert!(mock.calls().contains(&Call::ResizeZone {
        dev: mb(),
        zone: 3,
        size: 24
    }));
    assert_eq!(zone_len(&e, 3).await, 24);
}

#[tokio::test]
async fn resize_validates_range_and_zone() {
    let dir = tempfile::tempdir().unwrap();
    let (e, mock) = rig(dir.path()).await;
    for size in [0, 61, 1000] {
        let err = e.resize_zone(mb(), 3, size).await.unwrap_err();
        assert_eq!(err.code, "invalid_argument", "size {size}");
    }
    // Fixed-size zone.
    assert_eq!(
        e.resize_zone(mb(), 0, 5).await.unwrap_err().code,
        "invalid_argument"
    );
    assert_eq!(
        e.resize_zone(mb(), 9, 5).await.unwrap_err().code,
        "not_found"
    );
    assert_eq!(
        e.resize_zone(DeviceId::new("mock", "nope"), 0, 5)
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    assert!(!mock
        .calls()
        .iter()
        .any(|c| matches!(c, Call::ResizeZone { .. })));
    // Bounds are inclusive.
    assert_eq!(
        e.resize_zone(mb(), 3, 1).await.unwrap().zones[3].leds.len(),
        1
    );
    assert_eq!(
        e.resize_zone(mb(), 3, 60).await.unwrap().zones[3]
            .leds
            .len(),
        60
    );
}

#[tokio::test]
async fn sizes_persist_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (e, _m) = rig(dir.path()).await;
    e.resize_zone(mb(), 3, 33).await.unwrap();
    let saved = zones::load(dir.path());
    assert_eq!(saved.get(&mb(), 3), Some(33));
    assert!(dir.path().join("zone_sizes.json").exists());
    assert!(!dir.path().join("zone_sizes.json.tmp").exists());
}

#[tokio::test]
async fn saved_size_is_reapplied_when_device_appears() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (e, _m) = rig(dir.path()).await;
        e.resize_zone(mb(), 3, 40).await.unwrap();
        e.shutdown().await;
    }
    // New session: the fresh device reports the default 10 LEDs.
    let (e, mock) = rig(dir.path()).await;
    wait_len(&e, 3, 40).await;
    assert!(mock.calls().contains(&Call::ResizeZone {
        dev: mb(),
        zone: 3,
        size: 40
    }));
}

#[tokio::test]
async fn saved_size_is_reapplied_on_reconnect_before_colors() {
    let dir = tempfile::tempdir().unwrap();
    let (e, mock) = rig(dir.path()).await;
    e.resize_zone(mb(), 3, 20).await.unwrap();
    e.set_color(Target::Device(mb()), Color::new(255, 0, 0))
        .await
        .unwrap();
    wait_len(&e, 3, 20).await;

    // Hardware forgets its layout while the backend is away.
    mock.disconnect().await;
    mock.set_devices(demo_devices());
    mock.clear_calls();
    mock.reconnect().await;

    wait_len(&e, 3, 20).await;
    sleep(Duration::from_millis(100)).await;
    let calls = mock.calls();
    let resize = calls
        .iter()
        .position(|c| matches!(c, Call::ResizeZone { .. }))
        .expect("resize replayed");
    let color = calls
        .iter()
        .position(|c| matches!(c, Call::SetColors { dev, .. } if *dev == mb()))
        .expect("colors replayed");
    assert!(resize < color, "{calls:?}");
}

#[tokio::test]
async fn shrinking_blanks_the_old_length_before_resizing() {
    let dir = tempfile::tempdir().unwrap();
    let (e, mock) = rig(dir.path()).await;
    // Header 2 starts at 10 LEDs; grow first (no blanking), then shrink.
    e.resize_zone(mb(), 3, 40).await.unwrap();
    assert!(
        !mock
            .calls()
            .iter()
            .any(|c| matches!(c, Call::SetColors { .. })),
        "growing writes no black"
    );
    mock.clear_calls();
    e.resize_zone(mb(), 3, 16).await.unwrap();
    let calls = mock.calls();
    let blank = calls
        .iter()
        .position(|c| {
            matches!(c, Call::SetColors { zone: Some(3), colors: ColorSpec::PerLed(v), .. }
                if v.len() == 40 && v.iter().all(|c| *c == Color::BLACK))
        })
        .expect("black written at the old size");
    let resize = calls
        .iter()
        .position(|c| matches!(c, Call::ResizeZone { size: 16, .. }))
        .expect("resized");
    assert!(blank < resize, "blank first: {calls:?}");
}

#[tokio::test]
async fn same_size_or_growth_does_not_blank() {
    let dir = tempfile::tempdir().unwrap();
    let (e, mock) = rig(dir.path()).await;
    e.resize_zone(mb(), 3, 10).await.unwrap();
    e.resize_zone(mb(), 3, 30).await.unwrap();
    assert!(!mock
        .calls()
        .iter()
        .any(|c| matches!(c, Call::SetColors { .. })));
}
