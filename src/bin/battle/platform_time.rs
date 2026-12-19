//! Wall-clock time, bridged between native and wasm.
//!
//! `std::time::SystemTime::now()` compiles on `wasm32-unknown-unknown` but panics at runtime
//! ("time not implemented on this platform") because that target has no OS clock. Everywhere this
//! codebase only wanted a wall-clock reading to seed a PRNG or to timestamp a saved file, so this
//! module gives both platforms the same `epoch_secs`/`epoch_nanos`, backed by `SystemTime` natively
//! and by `miniquad::date::now()` (the browser's `Date.now()`) on wasm.

/// Seconds since the Unix epoch (0 if the clock is unavailable).
pub fn epoch_secs() -> u64 {
    epoch_nanos() / 1_000_000_000
}

/// Nanoseconds since the Unix epoch (0 if the clock is unavailable); always odd, for direct use as
/// an xorshift seed.
pub fn epoch_nanos() -> u64 {
    let n = raw_epoch_nanos();
    if n == 0 {
        1
    } else {
        n | 1
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn raw_epoch_nanos() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0)
}

/// Local date and time as `YYYY-MM-DD_HH-MM-SS` (safe in file names).
#[cfg(windows)]
pub fn local_stamp() -> String {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        _dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        _ms: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(t: *mut SystemTime);
    }
    let mut t = SystemTime { year: 0, month: 0, _dow: 0, day: 0, hour: 0, minute: 0, second: 0, _ms: 0 };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// UTC date and time as `YYYY-MM-DD_HH-MM-SSZ` (no local-time source without a crate).
#[cfg(not(windows))]
pub fn local_stamp() -> String {
    let s = epoch_secs() as i64;
    let (days, rem) = (s.div_euclid(86400), s.rem_euclid(86400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(target_arch = "wasm32")]
fn raw_epoch_nanos() -> u64 {
    (macroquad::miniquad::date::now() * 1e9) as u64
}
