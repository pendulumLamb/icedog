//! A Windows auto-reset event is both the atomic instance claim and the
//! request to reveal the existing window. A request during startup stays
//! pending until Tauri has finished creating the primary window.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;

const ERROR_ALREADY_EXISTS: u32 = 183;
const WAIT_OBJECT_0: u32 = 0;
const INFINITE: u32 = u32::MAX;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attrs: *const std::ffi::c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> RawHandle;
    fn GetLastError() -> u32;
    fn SetEvent(event: RawHandle) -> i32;
    fn WaitForSingleObject(event: RawHandle, timeout: u32) -> u32;
}

pub(super) struct WindowSignal(OwnedHandle);

pub(super) fn claim(root: &Path) -> io::Result<Option<WindowSignal>> {
    // Logging already creates this directory. Resolve it first so aliases,
    // junctions and relative overrides use the same identity on first launch.
    std::fs::create_dir_all(root)?;
    let mut hasher = DefaultHasher::new();
    root.canonicalize()?.hash(&mut hasher);
    let name: Vec<u16> = format!("Local\\com.icydog.app.show.{:016x}\0", hasher.finish())
        .encode_utf16()
        .collect();

    // SAFETY: name is NUL-terminated, default security creates a non-inheritable
    // handle, and last error must be checked immediately after CreateEventW.
    let (raw, status) = unsafe {
        let raw = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        (raw, GetLastError())
    };
    if raw.is_null() {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // SAFETY: each successful CreateEventW returns a new owned handle, even
    // when opening an existing event. Windows releases it on process exit.
    let event = unsafe { OwnedHandle::from_raw_handle(raw) };
    if status == ERROR_ALREADY_EXISTS {
        // SAFETY: our owned handle is live. A failed activation still must
        // not start a second writer or clear the primary instance's logs.
        if unsafe { SetEvent(event.as_raw_handle()) } == 0 {
            eprintln!("cannot activate icydog: {}", io::Error::last_os_error());
        }
        return Ok(None);
    }
    Ok(Some(WindowSignal(event)))
}

impl WindowSignal {
    fn wait(&self, timeout: u32) -> bool {
        // SAFETY: self keeps the handle alive for the entire wait.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), timeout) == WAIT_OBJECT_0 }
    }

    pub(super) fn listen(self, app: tauri::AppHandle) {
        // The listener, like the state-file watcher, lives for this GUI
        // process only. No inherited handle can hold the claim after exit.
        std::thread::spawn(move || {
            while self.wait(INFINITE) {
                super::show_main_window(&app);
            }
            tracing::warn!("window activation stopped: {}", io::Error::last_os_error());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_launch_signals_only_its_own_config_center_and_releases_on_exit() {
        let base = std::env::temp_dir().join(format!("icydog-window-test-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let first = base.join("配置 A");
        let second = base.join("配置 B");
        let owner = claim(&first).unwrap().unwrap();
        let independent = claim(&second).unwrap().unwrap();
        assert!(!owner.wait(0));
        // The app may not be listening yet when the second copy is launched.
        assert!(claim(&second.join("../配置 A")).unwrap().is_none());
        assert!(owner.wait(0));
        assert!(!owner.wait(0));
        assert!(!independent.wait(0));
        assert!(claim(&first).unwrap().is_none());
        assert!(owner.wait(0));
        drop(owner);
        assert!(claim(&first).unwrap().is_some());
        std::fs::remove_dir(first).unwrap();
        std::fs::remove_dir(second).unwrap();
        std::fs::remove_dir(base).unwrap();
    }
}
