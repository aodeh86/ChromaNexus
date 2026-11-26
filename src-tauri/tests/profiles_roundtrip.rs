//! Profile save/apply/rematch through `Core` with the mock backend. Author: Adel Odeh (AO).

use std::sync::Arc;

use chroma_nexus_lib::backend::mock::{demo_devices, Call, MockBackend, MockHandle};
use chroma_nexus_lib::commands::Core;
use chroma_nexus_lib::engine::{self, NullEmitter};
use chroma_nexus_lib::model::*;
use chroma_nexus_lib::storage::{profiles, settings};

const RED: Color = Color::new(255, 0, 0);
const BLUE: Color = Color::new(0, 0, 255);

fn id(key: &str) -> DeviceId {
    DeviceId::new("mock", key)
}

async fn core(dir: &std::path::Path, s: Settings) -> (Core, MockHandle) {
    let b = MockBackend::demo();
    let mock = b.handle();
    let e = engine::spawn(
        vec![Box::new(b)],
        s.prefer_backend.clone(),
        Arc::new(NullEmitter),
    );
    e.wait_ready().await.unwrap();
    (Core::new(e, s, dir.to_path_buf()), mock)
}

fn solid_calls(mock: &MockHandle) -> Vec<(DeviceId, ColorSpec)> {
    mock.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::SetColors { dev, colors, .. } => Some((dev, colors)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn save_change_apply_restores_state() {
    let d = tempfile::tempdir().unwrap();
    let (c, mock) = core(d.path(), Settings::default()).await;
    c.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    c.engine.set_brightness(Target::All, 60).await.unwrap();
    c.save_profile("Night").await.unwrap();
    assert_eq!(c.list_profiles().len(), 1);
    assert_eq!(c.settings().last_profile.as_deref(), Some("Night"));
    assert_eq!(
        settings::load(d.path()).last_profile.as_deref(),
        Some("Night")
    );

    c.engine
        .set_color(Target::Device(id("gpu")), BLUE)
        .await
        .unwrap();
    c.engine.set_brightness(Target::All, 100).await.unwrap();
    mock.clear_calls();

    let report = c.apply_profile("night").await.unwrap();
    assert_eq!(report.applied, 1);
    assert!(report.missing.is_empty());
    let st = c.engine.get_state().await.unwrap();
    assert_eq!(st[&id("gpu")].zones[0].color, ColorSpec::Solid(RED));
    assert_eq!(st[&id("gpu")].brightness, 60);
    // 60 % of 255 = 153.
    assert_eq!(
        solid_calls(&mock),
        vec![(id("gpu"), ColorSpec::Solid(Color::new(153, 0, 0)))]
    );
}

#[tokio::test]
async fn profile_survives_changed_device_ids() {
    let d = tempfile::tempdir().unwrap();
    // A profile written when the devices were reached through another backend.
    let devs = demo_devices();
    let mut keys = vec![];
    for dev in &devs {
        let mut k = profiles::key_for(dev);
        k.device_id = DeviceId::new("openrgb", &format!("old-{}", dev.name));
        k.location = "HID: elsewhere".into();
        keys.push(ProfileDevice {
            match_key: k,
            state: DeviceState {
                mode: None,
                mode_params: None,
                brightness: 100,
                zones: vec![ZoneState {
                    zone: 0,
                    color: ColorSpec::Solid(BLUE),
                }],
            },
        });
    }
    let p = Profile {
        schema: 1,
        name: "Old".into(),
        created: "2025-01-01T00:00:00Z".into(),
        modified: "2025-01-01T00:00:00Z".into(),
        global_brightness: 100,
        devices: keys,
        effect: None,
    };
    profiles::save(d.path(), &p).unwrap();
    let (c, _mock) = core(d.path(), Settings::default()).await;
    let report = c.apply_profile("Old").await.unwrap();
    assert_eq!(report.applied, 6);
    assert!(report.missing.is_empty());
}

#[tokio::test]
async fn rename_delete_export_import() {
    let d = tempfile::tempdir().unwrap();
    let (c, _m) = core(d.path(), Settings::default()).await;
    c.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    c.save_profile("One").await.unwrap();
    c.rename_profile("One", "Two").unwrap();
    assert_eq!(c.settings().last_profile.as_deref(), Some("Two"));
    assert!(c.load_profile("One").is_err());

    let out = d.path().join("exported.json");
    c.export_profile("Two", out.to_str().unwrap()).unwrap();
    let meta = c.import_profile(out.to_str().unwrap()).unwrap();
    assert_eq!(meta.name, "Two (2)");
    assert_eq!(meta.device_count, 1);
    assert_eq!(c.list_profiles().len(), 2);

    c.delete_profile("Two").unwrap();
    assert_eq!(c.settings().last_profile, None);
    assert_eq!(c.list_profiles().len(), 1);
}

#[tokio::test]
async fn saving_again_keeps_created_and_overwrites() {
    let d = tempfile::tempdir().unwrap();
    let (c, _m) = core(d.path(), Settings::default()).await;
    c.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    c.save_profile("Same").await.unwrap();
    let first = c.load_profile("Same").unwrap();
    c.engine
        .set_color(Target::Device(id("mouse")), BLUE)
        .await
        .unwrap();
    c.save_profile("same").await.unwrap();
    let second = c.load_profile("Same").unwrap();
    assert_eq!(second.name, "Same");
    assert_eq!(second.created, first.created);
    assert_eq!(second.devices.len(), 2);
    assert_eq!(c.list_profiles().len(), 1);
}

#[tokio::test]
async fn boot_applies_last_profile_when_enabled() {
    let d = tempfile::tempdir().unwrap();
    {
        let (c, _m) = core(d.path(), Settings::default()).await;
        c.engine
            .set_color(Target::Device(id("keyboard")), BLUE)
            .await
            .unwrap();
        c.save_profile("Boot").await.unwrap();
    }
    // "Restart": fresh engine, settings from disk.
    let s = settings::load(d.path());
    assert_eq!(s.last_profile.as_deref(), Some("Boot"));
    let (c, mock) = core(d.path(), s.clone()).await;
    c.boot_apply().await;
    assert_eq!(
        solid_calls(&mock),
        vec![(id("keyboard"), ColorSpec::Solid(BLUE))]
    );

    let off = Settings {
        apply_last_on_boot: false,
        ..s
    };
    let (c, mock) = core(d.path(), off).await;
    c.boot_apply().await;
    assert!(mock.calls().is_empty());
}

#[tokio::test]
async fn set_settings_validates_and_keeps_last_profile() {
    let d = tempfile::tempdir().unwrap();
    let (c, _m) = core(d.path(), Settings::default()).await;
    c.engine
        .set_color(Target::Device(id("gpu")), RED)
        .await
        .unwrap();
    c.save_profile("Keep").await.unwrap();

    let mut bad = c.settings();
    bad.openrgb.port = 0;
    assert_eq!(
        c.set_settings(bad).await.unwrap_err().code,
        "invalid_argument"
    );

    let new = Settings {
        start_minimized: true,
        last_profile: None, // the UI must not be able to clear it by accident
        ..c.settings()
    };
    let prev = c.set_settings(new).await.unwrap();
    assert!(!prev.start_minimized);
    let now = settings::load(d.path());
    assert!(now.start_minimized);
    assert_eq!(now.last_profile.as_deref(), Some("Keep"));
}

#[tokio::test]
async fn all_off_dims_everything_without_losing_color() {
    let d = tempfile::tempdir().unwrap();
    let (c, mock) = core(d.path(), Settings::default()).await;
    c.engine.set_color(Target::All, RED).await.unwrap();
    mock.clear_calls();
    c.all_off().await.unwrap();
    let calls = solid_calls(&mock);
    assert_eq!(calls.len(), 6);
    assert!(calls.iter().all(|x| x.1 == ColorSpec::Solid(Color::BLACK)));
    let st = c.engine.get_state().await.unwrap();
    assert_eq!(st[&id("gpu")].zones[0].color, ColorSpec::Solid(RED));
}
