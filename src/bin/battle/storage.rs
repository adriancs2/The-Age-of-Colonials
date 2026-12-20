//! Small text settings files (parameters, sound and music choices).
//! Desktop: plain files on disk. wasm32: the browser's localStorage, keyed "aoc:<path>",
//! through three functions the play page registers (`aoc_ls_*`, see website/play/index.html;
//! the page adds the "aoc:" prefix).

#[cfg(not(target_arch = "wasm32"))]
pub fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write(path: &str, text: &str) -> bool {
    if let Some(dir) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, text).is_ok()
}

#[cfg(target_arch = "wasm32")]
extern "C" {
    /// UTF-8 byte length of the stored value, or -1 when the key is missing.
    fn aoc_ls_len(key: *const u8, key_len: usize) -> i32;
    /// Copies up to `cap` bytes of the value into `dst`; returns its full length or -1.
    fn aoc_ls_get(key: *const u8, key_len: usize, dst: *mut u8, cap: usize) -> i32;
    /// Returns 1 when stored, 0 when the browser refused (quota, private mode).
    fn aoc_ls_set(key: *const u8, key_len: usize, val: *const u8, val_len: usize) -> i32;
    /// Fills `len` bytes from the browser's `crypto.getRandomValues`; 1 on success, 0 if not.
    fn aoc_rand_fill(dst: *mut u8, len: usize) -> i32;
}

/// 64 random bits from the browser's secure generator (OS entropy), or None if unavailable.
/// Installed as sim.rs's entropy hook at startup (sim.rs is shared with the engine crate,
/// which must not import this page function).
#[cfg(target_arch = "wasm32")]
pub fn crypto_u64() -> Option<u64> {
    let mut b = [0u8; 8];
    // SAFETY: `b` is a live 8-byte buffer for the duration of the call.
    (unsafe { aoc_rand_fill(b.as_mut_ptr(), 8) } == 1).then(|| u64::from_le_bytes(b))
}

#[cfg(target_arch = "wasm32")]
pub fn read(path: &str) -> Option<String> {
    let key = path;
    // SAFETY: the pointers and lengths describe live Rust buffers for the duration of each call.
    unsafe {
        let n = aoc_ls_len(key.as_ptr(), key.len());
        if n < 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        aoc_ls_get(key.as_ptr(), key.len(), buf.as_mut_ptr(), buf.len());
        String::from_utf8(buf).ok()
    }
}

#[cfg(target_arch = "wasm32")]
pub fn write(path: &str, text: &str) -> bool {
    let key = path;
    // SAFETY: as in `read`.
    unsafe { aoc_ls_set(key.as_ptr(), key.len(), text.as_ptr(), text.len()) == 1 }
}

/// Lets the page's `aoc_storage` plugin see that this build uses it (miniquad checks
/// `<plugin>_crate_version` against the plugin's `version`).
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn aoc_storage_crate_version() -> u32 {
    1
}