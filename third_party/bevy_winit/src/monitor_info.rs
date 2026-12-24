//! ORIGAMI PATTERNS PATCH (not in upstream `bevy_winit` 0.18.1). See `PATCH.md`.
//!
//! `winit` 0.30.13 unwraps `GetMonitorInfoW` in `MonitorHandle::size` and `MonitorHandle::name`.
//! While Windows removes a display, `EnumDisplayMonitors` can still list its handle, the call
//! fails with error 1461 (invalid monitor handle) and the whole application panics.

/// What Windows says about a monitor, read in a single call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Device name, such as `\\.\DISPLAY1`.
    pub name: String,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

/// Reads a monitor by its `HMONITOR`; `None` if it is already gone.
#[expect(unsafe_code, reason = "single Win32 call, no safe wrapper available")]
pub fn read(hmonitor: isize) -> Option<MonitorInfo> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITORINFOEXW};

    // SAFETY: `MONITORINFOEXW` is plain data, so all zeroes is a valid value.
    let mut info: MONITORINFOEXW = unsafe { core::mem::zeroed() };
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let target = (&raw mut info).cast::<MONITORINFO>();
    // SAFETY: `target` points to a live `MONITORINFOEXW` whose `cbSize` says so. An invalid
    // handle is allowed: the call fails and returns zero.
    if unsafe { GetMonitorInfoW(hmonitor, target) } == 0 {
        return None;
    }
    let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
    let area = info.monitorInfo.rcMonitor;
    Some(MonitorInfo {
        name: String::from_utf16_lossy(&info.szDevice[..end]),
        width: (area.right - area.left).unsigned_abs(),
        height: (area.bottom - area.top).unsigned_abs(),
    })
}
