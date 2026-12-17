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

#[cfg(target_arch = "wasm32")]
fn raw_epoch_nanos() -> u64 {
    (macroquad::miniquad::date::now() * 1e9) as u64
}
