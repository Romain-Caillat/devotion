//! access/unlock-in-installed-app — the Touch ID copy of a level key
//! (Face ID on an iPhone).
//!
//! One file per key under the app's data directory, named by the key's
//! public id. It holds the key sealed to this device's Secure Enclave
//! (swift/touch-id.swift): useless on another device, and opened only
//! after a fingerprint or a face. The server never hears of it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::vault::valid_name;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub const CANCELLED: &str = "CANCELLED";
pub const UNAVAILABLE: &str = "TOUCH_ID_UNAVAILABLE";

fn file(dir: &Path, key_id: &str) -> Result<PathBuf, String> {
    // The id comes from the webview: nothing that could leave `dir`.
    if !valid_name(key_id) {
        return Err("invalid key id".into());
    }
    Ok(dir.join(format!("{key_id}.json")))
}

pub fn has(dir: &Path, key_id: &str) -> Result<bool, String> {
    Ok(file(dir, key_id)?.exists())
}

pub fn seal(dir: &Path, key_id: &str, key: &[u8]) -> Result<(), String> {
    let path = file(dir, key_id)?;
    let sealed = enclave::seal(key)?;
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(path, sealed))
        .map_err(|e| format!("touch id copy: {e}"))
}

pub fn open(dir: &Path, key_id: &str, reason: &str) -> Result<Vec<u8>, String> {
    let sealed = fs::read(file(dir, key_id)?).map_err(|_| UNAVAILABLE.to_string())?;
    enclave::open(&sealed, reason)
}

pub fn forget(dir: &Path, key_id: &str) -> Result<(), String> {
    match fs::remove_file(file(dir, key_id)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("touch id copy: {e}")),
        _ => Ok(()),
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod enclave {
    use std::ffi::{c_char, CString};

    use super::{CANCELLED, UNAVAILABLE};

    extern "C" {
        fn devotion_touch_id_seal(
            value: *const u8,
            value_len: isize,
            out: *mut u8,
            out_len: *mut isize,
        ) -> i32;
        fn devotion_touch_id_open(
            state: *const u8,
            state_len: isize,
            reason: *const c_char,
            out: *mut u8,
            out_len: *mut isize,
        ) -> i32;
    }

    fn answer(call: impl FnOnce(*mut u8, *mut isize) -> i32) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; 4096];
        let mut len = out.len() as isize;
        match call(out.as_mut_ptr(), &mut len) {
            0 => {
                out.truncate(len as usize);
                Ok(out)
            }
            1 => Err(CANCELLED.into()),
            _ => Err(UNAVAILABLE.into()),
        }
    }

    pub fn seal(value: &[u8]) -> Result<Vec<u8>, String> {
        // SAFETY: both buffers outlive the call, with their real sizes.
        answer(|out, len| unsafe {
            devotion_touch_id_seal(value.as_ptr(), value.len() as isize, out, len)
        })
    }

    pub fn open(state: &[u8], reason: &str) -> Result<Vec<u8>, String> {
        let reason = CString::new(reason).map_err(|_| "invalid reason".to_string())?;
        // SAFETY: as above; `reason` is NUL-terminated.
        answer(|out, len| unsafe {
            devotion_touch_id_open(
                state.as_ptr(),
                state.len() as isize,
                reason.as_ptr(),
                out,
                len,
            )
        })
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod enclave {
    pub fn seal(_value: &[u8]) -> Result<Vec<u8>, String> {
        Err(super::UNAVAILABLE.into())
    }
    pub fn open(_state: &[u8], _reason: &str) -> Result<Vec<u8>, String> {
        Err(super::UNAVAILABLE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_id_never_leaves_the_directory() {
        let dir = Path::new("/data/touch-id");
        assert!(file(dir, "../vaults/x").is_err());
        assert!(file(dir, "").is_err());
        assert_eq!(
            file(dir, "aB-_9").unwrap(),
            Path::new("/data/touch-id/aB-_9.json")
        );
    }

    #[test]
    fn no_copy_is_unavailable_and_forgetting_it_is_fine() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has(dir.path(), "k").unwrap());
        assert_eq!(open(dir.path(), "k", "why").unwrap_err(), UNAVAILABLE);
        forget(dir.path(), "k").unwrap();
    }
}
