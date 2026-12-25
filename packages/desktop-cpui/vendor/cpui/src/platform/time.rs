//! Today's local date (std only gives UTC) and the current user id.

// Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // localtime_r, getuid, GetLocalTime

// `std::time::Instant::now` panics in a browser; `web-time` reads `performance.now()` there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::Instant;

/// Local (year, month, day).
#[cfg(unix)]
pub(crate) fn local_date() -> (i32, u8, u8) {
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = now.map_or(0, |d| d.as_secs() as i64);
    let time = seconds as libc::time_t;
    // SAFETY: all fields of `tm` are integers or pointers, so zero is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live locals; `localtime_r` only writes `tm` and is thread-safe.
    let done = unsafe { libc::localtime_r(&time, &mut tm) };
    if done.is_null() {
        return crate::date::utc_date(seconds);
    }
    (tm.tm_year + 1900, tm.tm_mon as u8 + 1, tm.tm_mday as u8)
}

/// Local (year, month, day).
#[cfg(windows)]
pub(crate) fn local_date() -> (i32, u8, u8) {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    // SAFETY: all fields of `SYSTEMTIME` are integers, so zero is valid.
    let mut now: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer is to a live local; `GetLocalTime` only writes it and cannot fail.
    unsafe { GetLocalTime(&mut now) };
    (i32::from(now.wYear), now.wMonth as u8, now.wDay as u8)
}

/// No time zone on this platform: UTC.
#[cfg(not(any(unix, windows, target_arch = "wasm32")))]
pub(crate) fn local_date() -> (i32, u8, u8) {
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    crate::date::utc_date(now.map_or(0, |d| d.as_secs() as i64))
}

#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
pub(crate) fn user_id() -> u32 {
    // SAFETY: `getuid` takes no arguments and always succeeds.
    unsafe { libc::getuid() }
}
