use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use cpui::Waker;
use sha2::{Digest, Sha256};

static ACTIVATION_REQUESTED: AtomicBool = AtomicBool::new(false);

fn activation_waker_slot() -> &'static Mutex<Option<Waker>> {
    static SLOT: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn set_single_instance_waker(waker: Option<Waker>) {
    if let Ok(mut guard) = activation_waker_slot().lock() {
        *guard = waker;
    }
}

pub fn take_activation_requested() -> bool {
    ACTIVATION_REQUESTED.swap(false, Ordering::AcqRel)
}

fn trigger_activation() {
    ACTIVATION_REQUESTED.store(true, Ordering::Release);
    if let Ok(guard) = activation_waker_slot().lock()
        && let Some(waker) = guard.as_ref()
    {
        waker.wake();
    }
}

pub enum SingleInstanceOutcome {
    Primary(SingleInstanceGuard),
    ActivatedExisting,
}

pub struct SingleInstanceGuard {
    #[cfg(unix)]
    socket_path: Option<std::path::PathBuf>,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(path) = self.socket_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn profile_hash(profile_dir: &Path) -> String {
    let canonical =
        std::fs::canonicalize(profile_dir).unwrap_or_else(|_| profile_dir.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Acquires a profile-scoped single-instance lock. If another TwirChat instance already owns this
/// profile, forwards an activation signal to focus its main window and returns `ActivatedExisting`.
pub fn acquire_single_instance(profile_dir: &Path) -> SingleInstanceOutcome {
    if std::env::var_os("TWIRCHAT_ALLOW_MULTI_INSTANCE").is_some() {
        return SingleInstanceOutcome::Primary(SingleInstanceGuard {
            #[cfg(unix)]
            socket_path: None,
        });
    }

    #[cfg(unix)]
    {
        acquire_unix_single_instance(profile_dir)
    }

    #[cfg(not(unix))]
    {
        let _ = profile_hash(profile_dir);
        SingleInstanceOutcome::Primary(SingleInstanceGuard {})
    }
}

#[cfg(unix)]
fn acquire_unix_single_instance(profile_dir: &Path) -> SingleInstanceOutcome {
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    let hash = profile_hash(profile_dir);
    let base_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(dirs::runtime_dir)
        .unwrap_or_else(|| {
            let uid = std::fs::metadata(profile_dir)
                .or_else(|_| {
                    dirs::home_dir()
                        .ok_or_else(|| std::io::Error::other("no home"))
                        .and_then(std::fs::metadata)
                })
                .map(|m| m.uid())
                .unwrap_or(0);
            let dir = std::path::PathBuf::from(format!("/tmp/twirchat-{uid}"));
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            dir
        });
    let socket_path = base_dir.join(format!("twirchat-{hash}.sock"));

    if socket_path.exists() {
        if let Ok(mut stream) = UnixStream::connect(&socket_path) {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
            if stream.write_all(b"ACTIVATE\n").is_ok() {
                let mut reply = [0u8; 16];
                if let Ok(n) = stream.read(&mut reply)
                    && n > 0
                    && reply[..n].starts_with(b"OK")
                {
                    return SingleInstanceOutcome::ActivatedExisting;
                }
            }
        }
        // Stale socket left by a crashed process: remove before binding.
        let _ = std::fs::remove_file(&socket_path);
    }

    let Ok(listener) = UnixListener::bind(&socket_path) else {
        return SingleInstanceOutcome::Primary(SingleInstanceGuard { socket_path: None });
    };
    let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));

    let _ = std::thread::Builder::new()
        .name("twirchat-single-instance".to_string())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                let mut buf = [0u8; 32];
                if let Ok(n) = stream.read(&mut buf)
                    && buf[..n].starts_with(b"ACTIVATE")
                {
                    trigger_activation();
                    let _ = stream.write_all(b"OK\n");
                }
            }
        });

    SingleInstanceOutcome::Primary(SingleInstanceGuard {
        socket_path: Some(socket_path),
    })
}
