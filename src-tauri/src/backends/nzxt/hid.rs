//! Windows HID access for the NZXT keyboard: SetupDi enumeration, overlapped writes and reads
//! with a timeout, and device-interface notifications (no polling). Author: Adel Odeh (AO).

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Register_Notification, CM_Unregister_Notification, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HCMNOTIFICATION,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidD_GetSerialNumberString, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::proto::{self, Packet, REPORT_LEN};

/// Longest wait for the two replies to one write before the next write may go out.
const REPLY_WAIT: Duration = Duration::from_millis(150);

/// A matching vendor interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub pid: u16,
    pub serial: Option<String>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_raw(path: &str, access: u32, flags: u32) -> windows::core::Result<HANDLE> {
    let w = wide(path);
    // SAFETY: `w` is NUL terminated and outlives the call.
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(flags),
            None,
        )
    }
}

/// Every present HID interface path.
fn interface_paths() -> Vec<String> {
    let mut out = Vec::new();
    // SAFETY: plain SetupDi calls; buffers are sized by the API's own size query.
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return out;
        };
        let mut i = 0;
        loop {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut need = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &data, None, 0, Some(&mut need), None);
            if need < 8 {
                continue;
            }
            // u64 backing keeps the buffer aligned for the detail struct.
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = if cfg!(target_pointer_width = "64") {
                8
            } else {
                6
            };
            if SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), need, None, None).is_err()
            {
                continue;
            }
            let start = (buf.as_ptr() as *const u8).add(4) as *const u16;
            let max = (need as usize).saturating_sub(4) / 2;
            let mut len = 0;
            while len < max && *start.add(len) != 0 {
                len += 1;
            }
            out.push(String::from_utf16_lossy(std::slice::from_raw_parts(
                start, len,
            )));
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// Usage page of an interface (opened with access 0: nothing is sent to the device).
fn usage_page_and_serial(h: HANDLE) -> Option<(u16, Option<String>)> {
    // SAFETY: handle is valid for the call; out-structs are local.
    unsafe {
        let mut attr = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        if !HidD_GetAttributes(h, &mut attr) {
            return None;
        }
        if attr.VendorID != proto::VID {
            return None;
        }
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(h, &mut pp) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let ok = HidP_GetCaps(pp, &mut caps).is_ok();
        let _ = HidD_FreePreparsedData(pp);
        if !ok {
            return None;
        }
        let mut buf = [0u16; 128];
        let serial = if HidD_GetSerialNumberString(
            h,
            buf.as_mut_ptr() as *mut c_void,
            std::mem::size_of_val(&buf) as u32,
        ) {
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..n]);
            (!s.is_empty()).then_some(s)
        } else {
            None
        };
        Some((caps.UsagePage, serial))
    }
}

/// Find supported keyboards: VID 1E71, a PID from the table, usage page 0xFFCA. Read-only.
pub fn enumerate() -> Vec<Found> {
    let mut found = Vec::new();
    for path in interface_paths() {
        let Some((vid, pid)) = proto::parse_vid_pid(&path) else {
            continue;
        };
        if vid != proto::VID || proto::model_name(pid).is_none() {
            continue;
        }
        let Ok(h) = open_raw(&path, 0, 0) else {
            continue;
        };
        let info = usage_page_and_serial(h);
        // SAFETY: `h` was opened above and is closed once.
        unsafe {
            let _ = CloseHandle(h);
        }
        if let Some((page, serial)) = info {
            if page == proto::USAGE_PAGE {
                found.push(Found { path, pid, serial });
            }
        }
    }
    found
}

/// An open vendor interface. Closed on drop.
pub struct Conn {
    h: HANDLE,
    can_read: bool,
}

// SAFETY: a file handle may be used from any thread; `Conn` is owned by one worker.
unsafe impl Send for Conn {}

impl Drop for Conn {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value.
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}

impl Conn {
    pub fn open(path: &str) -> Result<Conn, String> {
        let flags = FILE_FLAG_OVERLAPPED.0;
        match open_raw(path, GENERIC_READ.0 | GENERIC_WRITE.0, flags) {
            Ok(h) => Ok(Conn { h, can_read: true }),
            Err(_) => open_raw(path, GENERIC_WRITE.0, flags)
                .map(|h| Conn { h, can_read: false })
                .map_err(|e| format!("open failed: {e}")),
        }
    }

    /// Write one whitelisted report, then read and discard the device's two replies
    /// (`43 e5 ...` echo, `43 82 00 01 ...` ack). The call returns once the second reply is in
    /// or `REPLY_WAIT` has passed, so the next write never overlaps the previous one. A missing
    /// reply is a warning, not an error.
    pub fn send(&self, p: &Packet) -> Result<(), String> {
        let mut buf = *p.bytes();
        self.io(&mut buf, true, 1000)?;
        if self.can_read {
            let deadline = Instant::now() + REPLY_WAIT;
            for _ in 0..2 {
                let left = deadline.saturating_duration_since(Instant::now());
                let mut rb = [0u8; REPORT_LEN];
                let r = if left.is_zero() {
                    Err("timed out".to_string())
                } else {
                    self.io(&mut rb, false, left.as_millis().max(1) as u32)
                };
                if let Err(e) = r {
                    static LOG: std::sync::Mutex<crate::log_throttle::Throttle> =
                        std::sync::Mutex::new(crate::log_throttle::Throttle::new());
                    let mut t = LOG.lock().unwrap_or_else(|p| p.into_inner());
                    crate::warn_throttled!(t, "nzxt: no reply from keyboard ({e})");
                    break;
                }
            }
        }
        Ok(())
    }

    fn io(&self, buf: &mut [u8; REPORT_LEN], write: bool, timeout_ms: u32) -> Result<(), String> {
        // SAFETY: `buf`, `ov` and the event outlive the I/O: a timed out request is cancelled
        // and waited for before this function returns.
        unsafe {
            let ev = CreateEventW(None, true, false, PCWSTR::null()).map_err(|e| e.to_string())?;
            let mut ov = OVERLAPPED {
                hEvent: ev,
                ..Default::default()
            };
            let started = if write {
                WriteFile(self.h, Some(&buf[..]), None, Some(&mut ov))
            } else {
                ReadFile(self.h, Some(&mut buf[..]), None, Some(&mut ov))
            };
            let result = match started {
                Ok(()) => Ok(()),
                Err(e) if e.code() == HRESULT::from_win32(997) => {
                    if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                        Ok(())
                    } else {
                        let _ = CancelIoEx(self.h, Some(&ov));
                        let mut n = 0u32;
                        let _ = GetOverlappedResult(self.h, &ov, &mut n, true);
                        Err("timed out".to_string())
                    }
                }
                Err(e) => Err(e.to_string()),
            };
            let result = result.and_then(|()| {
                let mut n = 0u32;
                GetOverlappedResult(self.h, &ov, &mut n, false).map_err(|e| e.to_string())?;
                if write && (n as usize) < REPORT_LEN {
                    return Err(format!("short write ({n})"));
                }
                Ok(())
            });
            let _ = CloseHandle(ev);
            result
        }
    }
}

type Callback = Box<dyn Fn() + Send + Sync>;

/// Registration for HID interface arrival and removal. Unregistered on drop.
pub struct Watch {
    handle: HCMNOTIFICATION,
    ctx: *mut Callback,
}

unsafe extern "system" fn on_event(
    _h: HCMNOTIFICATION,
    ctx: *const c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
        || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL
    {
        // SAFETY: `ctx` is the boxed callback owned by the `Watch`, alive until unregistered.
        let f = &*(ctx as *const Callback);
        f();
    }
    0
}

/// Call `f` (cheap, non-blocking) whenever any HID interface appears or disappears.
pub fn watch(f: impl Fn() + Send + Sync + 'static) -> Result<Watch, String> {
    let ctx: *mut Callback = Box::into_raw(Box::new(Box::new(f) as Callback));
    // SAFETY: filter and handle are local; the callback context stays valid until `Drop`.
    unsafe {
        let mut filter: CM_NOTIFY_FILTER = std::mem::zeroed();
        filter.cbSize = std::mem::size_of::<CM_NOTIFY_FILTER>() as u32;
        filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
        let guid: GUID = HidD_GetHidGuid();
        filter.u.DeviceInterface.ClassGuid = guid;
        let mut handle = HCMNOTIFICATION::default();
        let r = CM_Register_Notification(
            &filter,
            Some(ctx as *const c_void),
            Some(on_event),
            &mut handle,
        );
        if r.0 != 0 {
            drop(Box::from_raw(ctx));
            return Err(format!("CM_Register_Notification failed ({:#x})", r.0));
        }
        Ok(Watch { handle, ctx })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: unregistering waits for running callbacks, then the context is freed.
        unsafe {
            let _ = CM_Unregister_Notification(self.handle);
            drop(Box::from_raw(self.ctx));
        }
    }
}
