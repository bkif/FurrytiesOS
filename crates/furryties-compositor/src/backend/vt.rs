//! Linux Virtual Terminal (`KD_GRAPHICS` / `KD_TEXT`) takeover with RAII + panic-hook restoration.
//!
//! When a DRM/KMS compositor runs directly on a Linux virtual console (e.g. `tty1`),
//! `fbcon` continues rendering text over the framebuffer until the active VT is switched
//! into `KD_GRAPHICS` mode via `KDSETMODE`. [`VtGuard`] acquires the active TTY, saves its
//! prior mode via `KDGETMODE`, switches it to `KD_GRAPHICS`, and guarantees restoration to
//! `KD_TEXT` both on normal [`Drop`] and inside a process-wide panic hook.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Once;
use tracing::{debug, info, warn};

/// Linux kernel `<linux/kd.h>` ioctl request to set console text/graphics mode.
pub const KDSETMODE: u32 = 0x4B3A;
/// Linux kernel `<linux/kd.h>` ioctl request to query console text/graphics mode.
pub const KDGETMODE: u32 = 0x4B3B;
/// Console text mode (`fbcon` active).
pub const KD_TEXT: i32 = 0x00;
/// Console graphics mode (`fbcon` suspended so DRM scanout owns the display).
pub const KD_GRAPHICS: i32 = 0x01;

#[cfg(all(target_os = "linux", target_env = "musl"))]
type IoctlRequest = libc::c_int;
#[cfg(all(target_os = "linux", not(target_env = "musl")))]
type IoctlRequest = libc::c_ulong;

/// Global emergency VT restore state used by the panic hook if unwinding/aborting occurs.
static ACTIVE_VT_FD: AtomicI32 = AtomicI32::new(-1);
static SAVED_VT_MODE: AtomicI32 = AtomicI32::new(KD_TEXT);
static PANIC_HOOK_ONCE: Once = Once::new();

/// Abstraction over VT mode ioctls enabling deterministic unit tests without a kernel TTY.
pub trait VtModeOps: Send + Sync {
    fn get_mode(&self, fd: i32) -> Result<i32, i32>;
    fn set_mode(&self, fd: i32, mode: i32) -> Result<(), i32>;
    fn close_fd(&self, fd: i32);
}

/// Real Linux kernel `ioctl(KDGETMODE / KDSETMODE)` implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct LinuxVtOps;

impl VtModeOps for LinuxVtOps {
    fn get_mode(&self, fd: i32) -> Result<i32, i32> {
        #[cfg(target_os = "linux")]
        {
            let mut mode: libc::c_int = 0;
            // SAFETY: `KDGETMODE` writes a single `c_int` to `&mut mode` for a valid TTY fd.
            let rc = unsafe { libc::ioctl(fd, KDGETMODE as IoctlRequest, &mut mode) };
            if rc == 0 {
                Ok(mode)
            } else {
                Err(last_errno())
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = fd;
            Err(libc::ENOSYS)
        }
    }

    fn set_mode(&self, fd: i32, mode: i32) -> Result<(), i32> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: `KDSETMODE` takes an integer mode (`KD_TEXT` or `KD_GRAPHICS`) by value.
            let rc = unsafe { libc::ioctl(fd, KDSETMODE as IoctlRequest, mode as libc::c_int) };
            if rc == 0 {
                Ok(())
            } else {
                Err(last_errno())
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (fd, mode);
            Err(libc::ENOSYS)
        }
    }

    fn close_fd(&self, fd: i32) {
        if fd >= 0 {
            // SAFETY: Closing an owned file descriptor returned by `dup` or `open`.
            unsafe {
                libc::close(fd);
            }
        }
    }
}

/// Emergency restore helper invoked from the panic hook to guarantee the user is never
/// left with a frozen `KD_GRAPHICS` console if the compositor panics.
pub fn restore_active_vt_emergency() {
    #[cfg(target_os = "linux")]
    {
        let fd = ACTIVE_VT_FD.swap(-1, Ordering::AcqRel);
        if fd >= 0 {
            let restore_mode = normalize_restore_mode(SAVED_VT_MODE.load(Ordering::Acquire));
            // SAFETY: Best-effort ioctl on the recorded VT fd during panic teardown.
            unsafe {
                let _ = libc::ioctl(fd, KDSETMODE as IoctlRequest, restore_mode as libc::c_int);
            }
        }
    }
}

/// Installs an idempotent panic hook that restores the active VT to `KD_TEXT` before
/// delegating to the previous panic hook.
pub fn install_vt_panic_hook() {
    PANIC_HOOK_ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_active_vt_emergency();
            prev(info);
        }));
    });
}

/// Computes the safe text mode to restore on teardown (always returns `KD_TEXT` even if a
/// previous crashed session left the VT stuck in `KD_GRAPHICS`).
pub fn normalize_restore_mode(saved_mode: i32) -> i32 {
    if saved_mode == KD_GRAPHICS {
        KD_TEXT
    } else {
        saved_mode
    }
}

/// RAII guard that switches the active Linux VT into `KD_GRAPHICS` and automatically
/// restores `KD_TEXT` on [`Drop`] (and via panic hook).
pub struct VtGuard<O: VtModeOps = LinuxVtOps> {
    fd: i32,
    saved_mode: i32,
    path: String,
    graphics_active: bool,
    restored: bool,
    register_global: bool,
    ops: O,
}

impl<O: VtModeOps> std::fmt::Debug for VtGuard<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VtGuard")
            .field("fd", &self.fd)
            .field("saved_mode", &self.saved_mode)
            .field("path", &self.path)
            .field("graphics_active", &self.graphics_active)
            .field("restored", &self.restored)
            .finish()
    }
}

impl VtGuard<LinuxVtOps> {
    /// Probes the active controlling TTY (stdin/stdout/stderr when `isatty`, `/dev/tty`,
    /// `/dev/tty1`, `/dev/tty0`), saves its `KDGETMODE`, and switches it to `KD_GRAPHICS`.
    pub fn acquire() -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            install_vt_panic_hook();
            let ops = LinuxVtOps;
            let mut errors = Vec::new();

            // 1. Check inherited stdio descriptors first: under `furryties-session`, the
            //    compositor may be launched with `&` (redirecting stdin to /dev/null) while
            //    stdout/stderr still reference the user-owned `/dev/tty1`.
            for (std_fd, label) in [(0, "stdin(tty)"), (1, "stdout(tty)"), (2, "stderr(tty)")] {
                // SAFETY: `isatty` is safe on standard file descriptors 0..=2.
                if unsafe { libc::isatty(std_fd) } == 1 {
                    // SAFETY: `fcntl(F_DUPFD_CLOEXEC)` creates an independent owned fd.
                    let dup_fd = unsafe { libc::fcntl(std_fd, libc::F_DUPFD_CLOEXEC, 3) };
                    if dup_fd >= 0 {
                        match Self::from_fd_with_ops(dup_fd, label.to_string(), ops, true) {
                            Ok(guard) => {
                                info!(
                                    tty = %guard.path,
                                    saved_mode = guard.saved_mode,
                                    "switched active VT to KD_GRAPHICS"
                                );
                                return Ok(guard);
                            }
                            Err(err) => {
                                debug!(tty = label, error = %err, "stdio tty KD_GRAPHICS attempt skipped");
                                errors.push(format!("{label}: {err}"));
                            }
                        }
                    }
                }
            }

            // 2. Fall back to explicit controlling/virtual terminal device nodes.
            for path in ["/dev/tty", "/dev/tty1", "/dev/tty0"] {
                match open_tty_rw(path) {
                    Ok(fd) => match Self::from_fd_with_ops(fd, path.to_string(), ops, true) {
                        Ok(guard) => {
                            info!(
                                tty = %guard.path,
                                saved_mode = guard.saved_mode,
                                "switched active VT to KD_GRAPHICS"
                            );
                            return Ok(guard);
                        }
                        Err(err) => {
                            debug!(tty = path, error = %err, "VT device KD_GRAPHICS attempt skipped");
                            errors.push(format!("{path}: {err}"));
                        }
                    },
                    Err(errno) => {
                        errors.push(format!("{path}: open errno={errno}"));
                    }
                }
            }

            Err(format!(
                "unable to switch any Linux VT to KD_GRAPHICS ({})",
                errors.join("; ")
            ))
        }

        #[cfg(not(target_os = "linux"))]
        {
            Err("KD_GRAPHICS VT switching is only supported on Linux".into())
        }
    }
}

impl<O: VtModeOps> VtGuard<O> {
    /// Initializes a [`VtGuard`] around an already-opened TTY fd using the supplied [`VtModeOps`].
    ///
    /// On failure, closes `fd` before returning `Err` so descriptors are never leaked.
    pub fn from_fd_with_ops(
        fd: i32,
        path: String,
        ops: O,
        register_global: bool,
    ) -> Result<Self, String> {
        let saved_mode = match ops.get_mode(fd) {
            Ok(mode) => mode,
            Err(errno) => {
                ops.close_fd(fd);
                return Err(format!("KDGETMODE failed (errno={errno})"));
            }
        };

        if let Err(errno) = ops.set_mode(fd, KD_GRAPHICS) {
            ops.close_fd(fd);
            return Err(format!("KDSETMODE(KD_GRAPHICS) failed (errno={errno})"));
        }

        if register_global {
            SAVED_VT_MODE.store(saved_mode, Ordering::Release);
            ACTIVE_VT_FD.store(fd, Ordering::Release);
        }

        Ok(Self {
            fd,
            saved_mode,
            path,
            graphics_active: true,
            restored: false,
            register_global,
            ops,
        })
    }

    /// Returns the TTY device label or path owned by this guard.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Returns the console mode queried via `KDGETMODE` before switching to `KD_GRAPHICS`.
    pub fn saved_mode(&self) -> i32 {
        self.saved_mode
    }

    /// Returns true while the VT is in `KD_GRAPHICS` mode and has not yet been restored.
    pub fn is_graphics_active(&self) -> bool {
        self.graphics_active && !self.restored
    }

    /// Restores the VT back to `KD_TEXT` (idempotent).
    pub fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        self.graphics_active = false;

        if self.register_global {
            let _ = ACTIVE_VT_FD.compare_exchange(
                self.fd,
                -1,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }

        let target_mode = normalize_restore_mode(self.saved_mode);
        if let Err(errno) = self.ops.set_mode(self.fd, target_mode) {
            warn!(
                tty = %self.path,
                target_mode,
                errno,
                "failed to restore VT mode on shutdown"
            );
        } else {
            info!(
                tty = %self.path,
                restored_mode = target_mode,
                "restored VT back to KD_TEXT"
            );
        }
    }
}

impl<O: VtModeOps> Drop for VtGuard<O> {
    fn drop(&mut self) {
        self.restore();
        self.ops.close_fd(self.fd);
        self.fd = -1;
    }
}

#[cfg(target_os = "linux")]
fn open_tty_rw(path: &str) -> Result<i32, i32> {
    use std::ffi::CString;
    let c_path = CString::new(path).map_err(|_| libc::EINVAL)?;
    // SAFETY: `c_path` is a NUL-terminated C string; `O_NOCTTY` avoids altering controlling tty.
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC | libc::O_NOCTTY,
        )
    };
    if fd >= 0 {
        Ok(fd)
    } else {
        Err(last_errno())
    }
}

#[cfg(target_os = "linux")]
fn last_errno() -> i32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(libc::EIO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct MockVtOps {
        initial_mode: i32,
        fail_get: Option<i32>,
        fail_set_on: Option<i32>,
        calls: Arc<Mutex<Vec<(String, i32)>>>,
        closed_fds: Arc<Mutex<Vec<i32>>>,
    }

    impl VtModeOps for MockVtOps {
        fn get_mode(&self, fd: i32) -> Result<i32, i32> {
            self.calls.lock().unwrap().push(("get".into(), fd));
            if let Some(err) = self.fail_get {
                return Err(err);
            }
            Ok(self.initial_mode)
        }

        fn set_mode(&self, fd: i32, mode: i32) -> Result<(), i32> {
            self.calls.lock().unwrap().push((format!("set:{mode}"), fd));
            if self.fail_set_on == Some(mode) {
                return Err(libc::EPERM);
            }
            Ok(())
        }

        fn close_fd(&self, fd: i32) {
            self.closed_fds.lock().unwrap().push(fd);
        }
    }

    #[test]
    fn vt_guard_switches_to_graphics_and_restores_text_on_drop() {
        let ops = MockVtOps {
            initial_mode: KD_TEXT,
            ..Default::default()
        };
        let calls = Arc::clone(&ops.calls);
        let closed = Arc::clone(&ops.closed_fds);

        {
            let guard =
                VtGuard::from_fd_with_ops(42, "/dev/tty1".into(), ops, false).expect("acquire VT");
            assert!(guard.is_graphics_active());
            assert_eq!(guard.saved_mode(), KD_TEXT);
            assert_eq!(guard.path(), "/dev/tty1");
        }

        let seq = calls.lock().unwrap().clone();
        assert_eq!(
            seq,
            vec![
                ("get".into(), 42),
                (format!("set:{KD_GRAPHICS}"), 42),
                (format!("set:{KD_TEXT}"), 42),
            ]
        );
        assert_eq!(*closed.lock().unwrap(), vec![42]);
    }

    #[test]
    fn vt_guard_restore_is_idempotent_and_forces_kd_text_if_prior_was_graphics() {
        let ops = MockVtOps {
            initial_mode: KD_GRAPHICS,
            ..Default::default()
        };
        let calls = Arc::clone(&ops.calls);

        let mut guard =
            VtGuard::from_fd_with_ops(9, "/dev/tty1".into(), ops, false).expect("acquire VT");
        guard.restore();
        assert!(!guard.is_graphics_active());
        guard.restore(); // second call must be a no-op
        drop(guard);

        let seq = calls.lock().unwrap().clone();
        assert_eq!(
            seq,
            vec![
                ("get".into(), 9),
                (format!("set:{KD_GRAPHICS}"), 9),
                (format!("set:{KD_TEXT}"), 9),
            ]
        );
    }

    #[test]
    fn vt_guard_closes_fd_when_kdsetmode_fails() {
        let ops = MockVtOps {
            initial_mode: KD_TEXT,
            fail_set_on: Some(KD_GRAPHICS),
            ..Default::default()
        };
        let closed = Arc::clone(&ops.closed_fds);

        let err = VtGuard::from_fd_with_ops(17, "/dev/tty0".into(), ops, false)
            .expect_err("expected KDSETMODE failure");
        assert!(err.contains("KDSETMODE"));
        assert_eq!(*closed.lock().unwrap(), vec![17]);
    }
}
