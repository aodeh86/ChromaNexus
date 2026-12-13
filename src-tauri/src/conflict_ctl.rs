//! Conflict monitoring: event-driven scans, a 30 s timer only while it is needed, persistence.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::conflicts::{self, Conflict, ConflictSettings};
use crate::engine::EngineHandle;
use crate::error::ApiResult;
use crate::model::Device;
use crate::storage::atomic_write;

const TICK: Duration = Duration::from_secs(30);

pub type Scanner = Arc<dyn Fn(&[Device]) -> Vec<Conflict> + Send + Sync>;
pub type Notifier = Arc<dyn Fn(Vec<Conflict>) + Send + Sync>;

fn settings_path(dir: &Path) -> PathBuf {
    dir.join("conflicts.json")
}

pub fn load_settings(dir: &Path) -> ConflictSettings {
    std::fs::read_to_string(settings_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

type Key = Vec<(
    String,
    Vec<String>,
    Vec<String>,
    Vec<crate::model::DeviceId>,
)>;

fn key(list: &[Conflict]) -> Key {
    list.iter()
        .map(|c| {
            (
                c.app_id.clone(),
                c.running_processes.clone(),
                c.running_services.clone(),
                c.affected_devices.clone(),
            )
        })
        .collect()
}

pub struct ConflictCtl {
    dir: PathBuf,
    engine: EngineHandle,
    cache: Mutex<Vec<Conflict>>,
    settings: Mutex<ConflictSettings>,
    window_visible: AtomicBool,
    timer: Mutex<Option<tokio::task::JoinHandle<()>>>,
    scanner: Scanner,
    notify: Notifier,
}

impl ConflictCtl {
    pub fn new(
        dir: PathBuf,
        engine: EngineHandle,
        scanner: Scanner,
        notify: Notifier,
    ) -> Arc<Self> {
        // A dismissal lasts for this run only. An app that starts again after a restart (or
        // after a vendor update re-enables it) shows its warning again. "Ignore" is permanent.
        let mut settings = load_settings(&dir);
        settings.dismissed.clear();
        Arc::new(Self {
            dir,
            engine,
            cache: Mutex::new(vec![]),
            settings: Mutex::new(settings),
            window_visible: AtomicBool::new(false),
            timer: Mutex::new(None),
            scanner,
            notify,
        })
    }

    /// Scanner over the live system.
    pub fn live_scanner() -> Scanner {
        Arc::new(conflicts::scan)
    }

    pub fn set_window_visible(&self, visible: bool) {
        self.window_visible.store(visible, Ordering::Relaxed);
    }

    pub fn settings(&self) -> ConflictSettings {
        self.settings.lock().unwrap().clone()
    }

    /// Cached conflicts, minus dismissed and ignored ones.
    pub fn visible(&self) -> Vec<Conflict> {
        conflicts::visible(&self.cache.lock().unwrap(), &self.settings())
    }

    /// All cached conflicts (what `conflicts://changed` carries).
    pub fn all(&self) -> Vec<Conflict> {
        self.cache.lock().unwrap().clone()
    }

    /// The periodic scan only runs while the window is visible. Hidden, scans happen on
    /// show, on `DevicesChanged` and on explicit rescans, whatever the cache holds.
    fn needed(&self) -> bool {
        self.window_visible.load(Ordering::Relaxed)
    }

    /// Scan now (off the async threads), publish changes, keep the timer in step.
    pub async fn scan(self: &Arc<Self>) -> Vec<Conflict> {
        let devices = self.engine.list_devices().await.unwrap_or_default();
        let scanner = self.scanner.clone();
        let found = tokio::task::spawn_blocking(move || scanner(&devices))
            .await
            .unwrap_or_default();
        let changed = {
            let mut c = self.cache.lock().unwrap();
            let changed = key(&c) != key(&found);
            *c = found.clone();
            changed
        };
        // A dismissal ends when its app stops: the next start warns again.
        let pruned = {
            let mut s = self.settings.lock().unwrap();
            let before = s.dismissed.len();
            s.dismissed
                .retain(|id| found.iter().any(|c| &c.app_id == id));
            (s.dismissed.len() != before).then(|| s.clone())
        };
        if let Some(s) = pruned {
            if let Ok(j) = serde_json::to_string_pretty(&s) {
                let _ = atomic_write(&settings_path(&self.dir), j.as_bytes());
            }
        }
        // Always hand the engine the list: devices may have changed under the same conflicts.
        let _ = self
            .engine
            .set_conflicts(found.clone(), self.settings())
            .await;
        if changed {
            (self.notify)(found.clone());
        }
        self.ensure_timer();
        found
    }

    fn ensure_timer(self: &Arc<Self>) {
        let mut t = self.timer.lock().unwrap();
        if t.as_ref().is_some_and(|h| !h.is_finished()) || !self.needed() {
            return;
        }
        let me = self.clone();
        *t = Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(TICK).await;
                if !me.needed() {
                    break;
                }
                me.scan().await;
            }
        }));
    }

    async fn publish_settings(self: &Arc<Self>) {
        let _ = self.engine.set_conflicts(self.all(), self.settings()).await;
        (self.notify)(self.all());
    }

    pub async fn set_settings(self: &Arc<Self>, s: ConflictSettings) -> ApiResult<()> {
        atomic_write(
            &settings_path(&self.dir),
            serde_json::to_string_pretty(&s)?.as_bytes(),
        )?;
        *self.settings.lock().unwrap() = s;
        self.publish_settings().await;
        Ok(())
    }

    pub async fn dismiss(self: &Arc<Self>, app_id: &str) -> ApiResult<()> {
        let mut s = self.settings();
        if !s.dismissed.iter().any(|d| d == app_id) {
            s.dismissed.push(app_id.to_string());
        }
        self.set_settings(s).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::MockBackend;
    use crate::conflicts::{Fix, FixKind, Severity};
    use crate::engine::{self, NullEmitter};
    use crate::model::DeviceId;

    fn conflict(id: &str, devs: Vec<DeviceId>) -> Conflict {
        Conflict {
            app_id: id.into(),
            name: id.into(),
            running_processes: vec![format!("{id}.exe")],
            running_services: vec![],
            affected_devices: devs,
            severity: Severity::Block,
            fix: Fix {
                kind: FixKind::CloseApp,
                text: "close".into(),
            },
            closable: true,
            warnings: vec![],
            bios_reinstall: None,
            reinstall_likely: false,
            windows_auto_install_hint: None,
        }
    }

    #[tokio::test]
    async fn emits_only_on_change_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine::spawn(
            vec![Box::new(MockBackend::demo())],
            vec![],
            Arc::new(NullEmitter),
        );
        engine.wait_ready().await.unwrap();
        let result = Arc::new(Mutex::new(vec![conflict("a", vec![])]));
        let r2 = result.clone();
        let scanner: Scanner = Arc::new(move |_| r2.lock().unwrap().clone());
        let count = Arc::new(Mutex::new(0));
        let c2 = count.clone();
        let ctl = ConflictCtl::new(
            dir.path().to_path_buf(),
            engine,
            scanner,
            Arc::new(move |_| *c2.lock().unwrap() += 1),
        );
        ctl.scan().await;
        ctl.scan().await;
        assert_eq!(*count.lock().unwrap(), 1);
        *result.lock().unwrap() = vec![];
        ctl.scan().await;
        assert_eq!(*count.lock().unwrap(), 2);

        ctl.dismiss("a").await.unwrap();
        assert_eq!(load_settings(dir.path()).dismissed, vec!["a".to_string()]);
    }

    #[tokio::test]
    async fn dismissal_ends_when_app_stops_or_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine::spawn(
            vec![Box::new(MockBackend::demo())],
            vec![],
            Arc::new(NullEmitter),
        );
        engine.wait_ready().await.unwrap();
        let result = Arc::new(Mutex::new(vec![conflict("a", vec![])]));
        let r2 = result.clone();
        let scanner: Scanner = Arc::new(move |_| r2.lock().unwrap().clone());
        let ctl = ConflictCtl::new(
            dir.path().to_path_buf(),
            engine.clone(),
            scanner.clone(),
            Arc::new(|_| {}),
        );
        ctl.scan().await;
        ctl.dismiss("a").await.unwrap();
        assert!(ctl.visible().is_empty());
        ctl.scan().await;
        assert!(ctl.visible().is_empty(), "still running: stays dismissed");

        // Restart: the dismissal is gone.
        let ctl2 = ConflictCtl::new(dir.path().to_path_buf(), engine, scanner, Arc::new(|_| {}));
        ctl2.scan().await;
        assert_eq!(ctl2.visible().len(), 1);

        // App stops, then starts again: it warns again.
        ctl.dismiss("a").await.unwrap();
        *result.lock().unwrap() = vec![];
        ctl.scan().await;
        assert!(load_settings(dir.path()).dismissed.is_empty());
        *result.lock().unwrap() = vec![conflict("a", vec![])];
        ctl.scan().await;
        assert_eq!(ctl.visible().len(), 1);
    }

    #[tokio::test]
    async fn no_timer_while_hidden_even_with_cached_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine::spawn(
            vec![Box::new(MockBackend::demo())],
            vec![],
            Arc::new(NullEmitter),
        );
        engine.wait_ready().await.unwrap();
        let scanner: Scanner = Arc::new(|_| vec![conflict("a", vec![])]);
        let ctl = ConflictCtl::new(dir.path().to_path_buf(), engine, scanner, Arc::new(|_| {}));
        ctl.scan().await;
        assert!(!ctl.all().is_empty());
        assert!(!ctl.needed());
        assert!(ctl.timer.lock().unwrap().is_none());
        ctl.set_window_visible(true);
        assert!(ctl.needed());
        ctl.scan().await;
        assert!(ctl.timer.lock().unwrap().is_some());
    }
}
