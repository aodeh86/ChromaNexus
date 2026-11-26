//! Software effect ticker, part of the engine actor.
//!
//! The ticker exists only while an effect is active: the actor's `select!` has a timer arm
//! that is `pending` forever when `next_tick` is `None` (no effect, a static effect after its
//! first frame, or no device to draw on). Frames go out through `Backend::apply_frame`, one
//! batched call per backend, and only when something changed.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::Duration;

use tokio::time::{timeout, Instant};

use super::{Engine, Key, Slot};
use crate::backend::BackendError;
use crate::backends::nzxt::fx_map;
use crate::backends::nzxt::proto::OnboardEffect;
use crate::effects::compat::{self, Pace, Pacer};
use crate::effects::runner::Runner;
use crate::effects::{self, DeviceLayout, EffectParams, Frame, Layout};
use crate::error::{ApiError, ApiResult};
use crate::model::*;

/// One frame must reach the backend within this time or the tick is dropped.
const FRAME_TIMEOUT: Duration = Duration::from_millis(750);
/// Wait before retrying after a failed frame write.
const RETRY: Duration = Duration::from_secs(1);
/// Speed changes reach an onboard animation at most this often: every write is saved to the
/// keyboard's memory, and a slider drags through many values.
const ONBOARD_SPEED_GAP: Duration = Duration::from_secs(2);

/// What an excluded device was last given for the running scene.
pub(super) struct Follow {
    /// The scene's static stand-in color (what was written when no animation applies).
    color: Color,
    /// The scene's identity for animation purposes (effect id and resolved colors); `None` when
    /// the scene has no matching animation.
    sig: Option<(String, Vec<Color>)>,
    /// The device accepted an onboard animation (not just the static color).
    onboard: bool,
    speed: u8,
    sent_at: Instant,
}

pub(super) struct ActiveEffect {
    pub eref: EffectRef,
    pub params: EffectParams,
    pub runner: Runner,
    pub next_tick: Option<Instant>,
    pub last_tick: Option<Instant>,
    /// Contiguous layout ranges per backend.
    pub groups: Vec<(&'static str, Range<usize>)>,
    /// Devices running a hardware mode instead of software frames, with their prior state.
    pub hw: HashMap<DeviceId, Option<DeviceState>>,
    /// Devices the user took over manually while the effect ran.
    pub released: HashSet<DeviceId>,
    /// Devices currently drawn by the ticker.
    pub sw: HashSet<DeviceId>,
    pub fail_logged: bool,
    /// Pacing of the single-color updates sent to compatibility-mode devices.
    pub pacer: Pacer,
    /// A compatibility-mode color was held back by the rate limit.
    pub compat_wait: bool,
    /// Devices kept out of animation (they save every write) and the one static color each
    /// was last given, so a scene still reaches them without a frame stream.
    pub follow: HashMap<DeviceId, Follow>,
    /// When a held-back speed change for an onboard animation may be sent.
    pub follow_due: Option<Instant>,
}

/// One solid color through the device's single-color path (hardware Static on OpenRGB).
async fn write_solid(
    slots: &[Slot],
    backend: &str,
    id: &DeviceId,
    c: Color,
) -> Result<(), BackendError> {
    let slot = slots
        .iter()
        .find(|s| s.id == backend)
        .ok_or(BackendError::NotConnected)?;
    let guard = slot
        .backend
        .try_lock()
        .map_err(|_| BackendError::NotConnected)?;
    match timeout(
        FRAME_TIMEOUT,
        guard.set_colors(id, None, &ColorSpec::Solid(c)),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => Err(BackendError::Io("solid write timed out".into())),
    }
}

/// Ask the device's backend to start its own animation for the scene (`Ok(false)`: none fits).
async fn write_onboard(
    slots: &[Slot],
    backend: &str,
    id: &DeviceId,
    effect: &str,
    params: &EffectParams,
) -> Result<bool, BackendError> {
    let slot = slots
        .iter()
        .find(|s| s.id == backend)
        .ok_or(BackendError::NotConnected)?;
    let guard = slot
        .backend
        .try_lock()
        .map_err(|_| BackendError::NotConnected)?;
    match timeout(FRAME_TIMEOUT, guard.apply_onboard(id, effect, params)).await {
        Ok(r) => r,
        Err(_) => Err(BackendError::Io("onboard write timed out".into())),
    }
}

async fn write_frame(
    slots: &[Slot],
    backend: &str,
    frame: &[(DeviceId, Vec<Color>)],
) -> Result<(), BackendError> {
    let slot = slots
        .iter()
        .find(|s| s.id == backend)
        .ok_or(BackendError::NotConnected)?;
    // A locked backend is still starting: skip this tick rather than wait.
    let guard = slot
        .backend
        .try_lock()
        .map_err(|_| BackendError::NotConnected)?;
    match timeout(FRAME_TIMEOUT, guard.apply_frame(frame)).await {
        Ok(r) => r,
        Err(_) => Err(BackendError::Io("frame write timed out".into())),
    }
}

impl Engine {
    pub(super) fn emit_effect(&self) {
        self.emitter.emit(super::EngineEvent::EffectChanged(
            self.effect.as_ref().map(|e| e.eref.clone()),
        ));
    }

    /// Devices or conditions changed: rebuild the layout on the next tick.
    pub(super) fn mark_effect_stale(&mut self) {
        self.effect_stale = true;
        if let Some(e) = &mut self.effect {
            if e.next_tick.is_none() {
                e.next_tick = Some(Instant::now());
            }
        }
    }

    /// A device's compatibility mode changed: resend everything it shows.
    pub(super) fn compat_changed(&mut self) {
        if let Some(e) = &mut self.effect {
            e.pacer.clear();
            e.runner.retune(&e.params);
        }
        self.mark_effect_stale();
    }

    pub(super) fn effect_owns(&self, id: &DeviceId) -> bool {
        self.effect.as_ref().is_some_and(|e| e.sw.contains(id))
    }

    /// The user set this device by hand: the effect lets go of it.
    pub(super) fn release(&mut self, ids: &[DeviceId]) {
        let Some(e) = &mut self.effect else { return };
        for id in ids {
            e.released.insert(id.clone());
            e.sw.remove(id);
            e.hw.remove(id);
        }
        self.mark_effect_stale();
    }

    fn eligible(&self, d: &Device, params: &EffectParams) -> bool {
        d.available
            && !crate::backends::nzxt::excluded_from_effects(d)
            && params.targets_device(&d.id)
            && !self.down.contains(d.backend.as_str())
            && !self.yielded(d)
    }

    fn effect_pct(&self, d: &Device) -> u8 {
        if self.hw_effective(d) {
            100
        } else {
            self.states
                .get(&d.id)
                .map_or(self.global_brightness, |s| s.brightness)
        }
    }

    /// Adjust the running effect. Speed, brightness and colors change in place (no restart,
    /// no flicker); targets, fps and hardware devices restart it.
    pub(super) async fn update_effect(&mut self, params: EffectParams) -> ApiResult<()> {
        let params = params.sanitized();
        let Some(e) = self.effect.as_mut() else {
            return Err(ApiError::new("not_found", "no effect is running"));
        };
        let same_shape = e.hw.is_empty()
            && e.params.targets == params.targets
            && e.params.fps == params.fps
            && e.params.hardware == params.hardware;
        if same_shape {
            // Colors change in place: same clock, no restart, no flicker.
            if e.params.colors != params.colors {
                let id = e.eref.id.clone();
                e.runner.reparam(&id, &params);
            } else {
                e.runner.retune(&params);
            }
            e.params = params;
            e.eref.params = serde_json::to_value(&e.params).map_err(ApiError::from)?;
            if e.next_tick.is_none() {
                e.next_tick = Some(Instant::now());
            }
            // Speed and brightness leave the color unchanged, so nothing is written.
            self.sync_followers().await;
            return Ok(());
        }
        let eref = EffectRef {
            id: e.eref.id.clone(),
            params: serde_json::to_value(&params).map_err(ApiError::from)?,
        };
        self.start_effect(&eref).await.map(|_| ())
    }

    /// Start (or replace) the effect. Returns how many devices it drives.
    pub(super) async fn start_effect(&mut self, eref: &EffectRef) -> ApiResult<u32> {
        let params: EffectParams = if eref.params.is_null() {
            EffectParams::default()
        } else {
            serde_json::from_value(eref.params.clone()).map_err(|e| {
                ApiError::new("invalid_argument", format!("bad effect parameters: {e}"))
            })?
        };
        let params = params.sanitized();
        let runner = Runner::new(&eref.id, &params)
            .ok_or_else(|| ApiError::new("not_found", format!("unknown effect '{}'", eref.id)))?;

        let targets: Vec<Device> = self
            .devices
            .iter()
            .filter(|d| self.eligible(d, &params))
            .cloned()
            .collect();
        let ids: Vec<DeviceId> = targets.iter().map(|d| d.id.clone()).collect();

        let mut old = self.effect.take();
        let mut carried = old
            .as_mut()
            .map(|o| std::mem::take(&mut o.hw))
            .unwrap_or_default();
        // Excluded devices keep their color across a replacement; no restore in between.
        let follow = old
            .as_mut()
            .map(|o| std::mem::take(&mut o.follow))
            .unwrap_or_default();
        self.finish_stop(old, &ids).await;

        // Lights that were dimmed to nothing (All off) come back on with the effect.
        if self.global_brightness == 0 {
            self.global_brightness = 100;
        }
        for d in &targets {
            if self.states.get(&d.id).is_some_and(|s| s.brightness == 0) {
                self.state_mut(&d.id).brightness = 100;
                self.mark_dirty(&d.id);
                if self.hw_effective(d) {
                    self.mark(Key::Hw(d.id.clone()));
                }
            }
        }

        let mut hw = HashMap::new();
        if params.hardware {
            for d in &targets {
                let Some((mode, mp)) = effects::hardware_mode(&eref.id, d, &params) else {
                    continue;
                };
                let prev = carried
                    .remove(&d.id)
                    .unwrap_or_else(|| self.states.get(&d.id).cloned());
                if self.set_mode(&d.id, mode, mp).is_ok() {
                    hw.insert(d.id.clone(), prev);
                }
            }
        }
        // Hardware devices of the previous effect that this one does not run in hardware.
        for (id, prev) in carried {
            self.invalidate_device(&id);
            match prev {
                Some(st) => {
                    self.states.insert(id.clone(), st);
                }
                None => {
                    self.states.remove(&id);
                }
            }
            if !ids.contains(&id) {
                self.restore_device(&id);
            }
        }
        for id in &ids {
            if !hw.contains_key(id) {
                self.invalidate_device(id);
            }
        }

        let eref = EffectRef {
            id: eref.id.clone(),
            params: serde_json::to_value(&params).map_err(ApiError::from)?,
        };
        self.effect = Some(ActiveEffect {
            eref,
            params,
            runner,
            next_tick: Some(Instant::now()),
            last_tick: None,
            groups: vec![],
            hw,
            released: HashSet::new(),
            sw: HashSet::new(),
            fail_logged: false,
            pacer: Pacer::default(),
            compat_wait: false,
            follow,
            follow_due: None,
        });
        self.rebuild_effect();
        self.sync_followers().await;
        Ok(ids.len() as u32)
    }

    /// Recompute which devices the ticker draws on (and their layout).
    pub(super) fn rebuild_effect(&mut self) {
        self.effect_stale = false;
        let Some(mut e) = self.effect.take() else {
            return;
        };
        let mut rows: Vec<(&'static str, DeviceLayout, u8)> = Vec::new();
        for d in &self.devices {
            if !self.eligible(d, &e.params)
                || e.hw.contains_key(&d.id)
                || e.released.contains(&d.id)
            {
                continue;
            }
            let Some(slot) = self.slots.iter().find(|s| s.id == d.backend) else {
                continue;
            };
            if let Some(l) = DeviceLayout::from_device(d) {
                rows.push((slot.id, l, self.effect_pct(d)));
            }
        }
        rows.sort_by_key(|r| r.0);
        let mut groups: Vec<(&'static str, Range<usize>)> = Vec::new();
        for (i, (b, _, _)) in rows.iter().enumerate() {
            match groups.last_mut() {
                Some((gb, r)) if gb == b => r.end = i + 1,
                _ => groups.push((b, i..i + 1)),
            }
        }
        e.sw = rows.iter().map(|r| r.1.id.clone()).collect();
        let pcts = rows.iter().map(|r| r.2).collect();
        let devices = rows.into_iter().map(|r| r.1).collect();
        e.runner.set_layout(Layout { devices }, pcts);
        e.groups = groups;

        // Everything it was driving was taken over by hand: nothing left to run.
        let drives_something = !e.sw.is_empty() || !e.hw.is_empty();
        let has_free_target = self.devices.iter().any(|d| {
            e.params.targets_device(&d.id)
                && !e.released.contains(&d.id)
                && !e.hw.contains_key(&d.id)
        });
        if !drives_something && !e.released.is_empty() && !has_free_target {
            self.emit_effect_gone();
            return;
        }
        if e.next_tick.is_none() && !e.runner.is_empty() {
            e.next_tick = Some(Instant::now());
        }
        self.effect = Some(e);
    }

    fn emit_effect_gone(&self) {
        self.emitter.emit(super::EngineEvent::EffectChanged(None));
    }

    /// One tick: advance the clock, render, send what changed.
    pub(super) async fn effect_tick(&mut self) {
        let due = self
            .effect
            .as_ref()
            .is_some_and(|e| e.follow_due.is_some_and(|t| t <= Instant::now()));
        if due {
            self.sync_followers().await;
        }
        self.effect_tick_inner().await;
        // A held-back onboard speed change needs its own wake-up, even with nothing to draw.
        if let Some(e) = self.effect.as_mut() {
            if let Some(at) = e.follow_due {
                e.next_tick = Some(e.next_tick.map_or(at, |n| n.min(at)));
            }
        }
    }

    async fn effect_tick_inner(&mut self) {
        if self.effect.is_none() {
            return;
        }
        if self.effect_stale {
            self.rebuild_effect();
            self.sync_followers().await;
        }
        let Some(e) = self.effect.as_mut() else {
            return;
        };
        let now = Instant::now();
        if e.runner.is_empty() {
            e.next_tick = None;
            e.last_tick = None;
            return;
        }
        let dt = e
            .last_tick
            .map_or(Duration::ZERO, |l| now.saturating_duration_since(l));
        e.last_tick = Some(now);
        e.runner.step(dt);

        let interval = e.params.interval();
        e.next_tick = if e.runner.animated() {
            let next = e.next_tick.unwrap_or(now) + interval;
            Some(if next <= now { now + interval } else { next })
        } else {
            None
        };

        let mut failed = false;
        let retry_compat = std::mem::take(&mut e.compat_wait);
        let mut wait: Option<Duration> = None;
        for gi in 0..e.groups.len() {
            let (backend, range) = e.groups[gi].clone();
            if !e.runner.any_dirty(range.clone()) && !retry_compat {
                continue;
            }
            let slice = &e.runner.frame()[range.clone()];
            let result = if slice.iter().any(|(id, _)| self.dev_prefs.compat_static(id)) {
                // Compatibility devices get one solid color, paced; the rest a normal frame.
                let plain: Frame = slice
                    .iter()
                    .filter(|(id, _)| !self.dev_prefs.compat_static(id))
                    .cloned()
                    .collect();
                let solids: Vec<(DeviceId, Color)> = slice
                    .iter()
                    .filter(|(id, _)| self.dev_prefs.compat_static(id))
                    .map(|(id, px)| (id.clone(), compat::average(px)))
                    .collect();
                let mut r = Ok(());
                if !plain.is_empty() && e.runner.any_dirty(range.clone()) {
                    r = write_frame(&self.slots, backend, &plain).await;
                }
                for (id, c) in solids {
                    match e.pacer.check(&id, c, now) {
                        Pace::Same => {}
                        Pace::Wait(d) => {
                            wait = Some(wait.map_or(d, |w| w.min(d)));
                        }
                        Pace::Send => match write_solid(&self.slots, backend, &id, c).await {
                            Ok(()) => e.pacer.sent(&id, c, now),
                            Err(err) => r = Err(err),
                        },
                    }
                }
                r
            } else {
                write_frame(&self.slots, backend, slice).await
            };
            match result {
                Ok(()) => e.runner.commit(range),
                Err(err) => {
                    failed = true;
                    if !e.fail_logged {
                        tracing::warn!("effect frame to {backend} failed: {err}");
                    }
                }
            }
        }
        e.fail_logged = failed;
        if let Some(w) = wait {
            e.compat_wait = true;
            let at = now + w;
            e.next_tick = Some(e.next_tick.map_or(at, |n| n.min(at)));
        }
        if failed {
            e.next_tick = Some(now + RETRY.max(interval));
        }
    }

    /// Give every excluded device the scene once per change: its own matching animation when
    /// it has one (a speed change is held back to one write per [`ONBOARD_SPEED_GAP`]), else
    /// one static color. Devices the effect no longer covers get their stored color back.
    pub(super) async fn sync_followers(&mut self) {
        let Some(e) = self.effect.as_ref() else {
            return;
        };
        let id = e.eref.id.clone();
        let params = e.params.clone();
        let color = effects::primary_color(&id, &params);
        let plan = fx_map::plan(&id, &params);
        let sig = plan
            .is_onboard()
            .then(|| (id.clone(), effects::resolve_colors(&id, &params)));
        let speed_matters = matches!(
            plan,
            fx_map::Plan::Onboard(
                OnboardEffect::Wave { .. }
                    | OnboardEffect::Fade { .. }
                    | OnboardEffect::ColorCycle { .. }
            )
        );
        let now = Instant::now();
        let mut due: Option<Instant> = None;
        let mut want: Vec<Device> = Vec::new();
        for d in &self.devices {
            if d.available
                && crate::backends::nzxt::excluded_from_effects(d)
                && e.params.targets_device(&d.id)
                && !e.released.contains(&d.id)
                && !self.down.contains(d.backend.as_str())
                && !self.yielded(d)
            {
                want.push(d.clone());
            }
        }
        let gone: Vec<DeviceId> = e
            .follow
            .keys()
            .filter(|id| !want.iter().any(|d| &d.id == *id))
            .cloned()
            .collect();
        let todo: Vec<Device> = want
            .into_iter()
            .filter(|d| match e.follow.get(&d.id) {
                None => true,
                Some(f) => match &sig {
                    None => f.sig.is_some() || f.color != color,
                    Some(_) if f.sig != sig => true,
                    Some(_) if f.onboard && speed_matters && f.speed != params.speed => {
                        let at = f.sent_at + ONBOARD_SPEED_GAP;
                        if now >= at {
                            true
                        } else {
                            due = Some(due.map_or(at, |x| x.min(at)));
                            false
                        }
                    }
                    Some(_) => false,
                },
            })
            .collect();
        if let Some(e) = self.effect.as_mut() {
            e.follow_due = due;
            if let Some(at) = due {
                e.next_tick = Some(e.next_tick.map_or(at, |n| n.min(at)));
            }
        }
        for id in gone {
            if let Some(e) = self.effect.as_mut() {
                e.follow.remove(&id);
            }
            self.invalidate_device(&id);
            self.restore_device(&id);
        }
        for d in todo {
            let onboard = if sig.is_some() {
                match write_onboard(&self.slots, &d.backend, &d.id, &id, &params).await {
                    Ok(yes) => Some(yes),
                    Err(err) => {
                        tracing::debug!("onboard effect to {} failed: {err}", d.id);
                        None
                    }
                }
            } else {
                Some(false)
            };
            let Some(onboard) = onboard else { continue };
            if !onboard {
                if let Err(err) = write_solid(&self.slots, &d.backend, &d.id, color).await {
                    tracing::debug!("scene color to {} failed: {err}", d.id);
                    continue;
                }
            }
            if let Some(e) = self.effect.as_mut() {
                e.follow.insert(
                    d.id.clone(),
                    Follow {
                        color,
                        sig: sig.clone(),
                        onboard,
                        speed: params.speed,
                        sent_at: Instant::now(),
                    },
                );
            }
        }
    }

    /// Stop what `old` was doing: hardware devices get their prior state back, the others
    /// their stored static colors (or black when nothing is stored). Devices in `skip` are
    /// about to be written by someone else.
    pub(super) async fn finish_stop(&mut self, old: Option<ActiveEffect>, skip: &[DeviceId]) {
        let Some(e) = old else { return };
        // Excluded devices get their stored color back, once.
        let mut blank: Vec<Device> = Vec::new();
        for (id, f) in &e.follow {
            if skip.contains(id) {
                continue;
            }
            self.invalidate_device(id);
            self.restore_device(id);
            // An onboard animation keeps playing by itself: with no stored color to put back,
            // end it with black.
            if f.onboard && !self.states.get(id).is_some_and(super::has_content) {
                blank.extend(self.devices.iter().find(|d| &d.id == id).cloned());
            }
        }
        for d in blank {
            if let Err(err) = write_solid(&self.slots, &d.backend, &d.id, Color::BLACK).await {
                tracing::debug!("blackout of {} failed: {err}", d.id);
            }
        }
        let mut black: Vec<(&'static str, Frame)> = Vec::new();
        let mut solid_black: Vec<(&'static str, DeviceId)> = Vec::new();
        for (id, prev) in e.hw {
            if skip.contains(&id) {
                continue;
            }
            self.invalidate_device(&id);
            match prev {
                Some(st) => {
                    self.states.insert(id.clone(), st);
                }
                None => {
                    self.states.remove(&id);
                }
            }
            self.restore_device(&id);
        }
        for dl in &e.runner.layout().devices {
            if skip.contains(&dl.id) {
                continue;
            }
            self.invalidate_device(&dl.id);
            if self.states.get(&dl.id).is_some_and(super::has_content) {
                self.restore_device(&dl.id);
                continue;
            }
            let Some(slot) = self.slots.iter().find(|s| s.id == dl.backend) else {
                continue;
            };
            if self.dev_prefs.compat_static(&dl.id) {
                solid_black.push((slot.id, dl.id.clone()));
                continue;
            }
            let entry = (dl.id.clone(), vec![Color::BLACK; dl.leds]);
            match black.iter_mut().find(|(b, _)| *b == slot.id) {
                Some((_, v)) => v.push(entry),
                None => black.push((slot.id, vec![entry])),
            }
        }
        for (b, id) in solid_black {
            if let Err(err) = write_solid(&self.slots, b, &id, Color::BLACK).await {
                tracing::debug!("blackout of {id} failed: {err}");
            }
        }
        for (b, frame) in black {
            if let Err(err) = write_frame(&self.slots, b, &frame).await {
                tracing::debug!("blackout to {b} failed: {err}");
            }
        }
    }

    fn restore_device(&mut self, id: &DeviceId) {
        let Some(dev) = self.devices.iter().find(|d| &d.id == id).cloned() else {
            return;
        };
        if self.states.get(id).is_some_and(super::has_content) {
            let hw = self.hw_effective(&dev);
            self.mark(Key::Dev(id.clone()));
            if hw {
                self.mark(Key::Hw(id.clone()));
            }
        }
    }
}
