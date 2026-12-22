// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Updates: `mzed update`, and the automatic check every six hours.
//!
//! The automatic check runs in a background thread while mzed is open, so it
//! never holds up the interface. On Linux it lets the install script replace
//! the program if a newer release exists; on Windows it only reports that a
//! newer release exists, because installing needs the installer window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::brand;
use crate::config::Config;
use crate::i18n::{t, tf, M};
use crate::sys;

/// Seconds between two automatic checks.
const EVERY: u64 = 6 * 3600;

static NOTE: Mutex<Option<String>> = Mutex::new(None);
static NEWS: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// A background check has something to tell the user.
pub fn has_news() -> bool {
    NEWS.load(Ordering::SeqCst)
}

/// The message of a finished background check, handed out once.
pub fn take_note() -> Option<String> {
    if !NEWS.swap(false, Ordering::SeqCst) {
        return None;
    }
    NOTE.lock().ok()?.take()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn stamp_path() -> std::path::PathBuf {
    sys::state_dir().join("update-check")
}

fn last_check() -> u64 {
    std::fs::read_to_string(stamp_path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Start a background check if automatic updates are on and the last check
/// was more than six hours ago. Cheap enough to call often.
pub fn maybe_check(cfg: &Config) {
    if cfg.autoupdate != Some(true) || RUNNING.load(Ordering::SeqCst) {
        return;
    }
    let (last, now) = (last_check(), now());
    if now < last.saturating_add(EVERY) && last <= now {
        return;
    }
    let path = stamp_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // written first, so that several mzed windows do not all start a check
    let _ = std::fs::write(&path, format!("{now}\n"));
    RUNNING.store(true, Ordering::SeqCst);
    std::thread::spawn(|| {
        if let Some(note) = check() {
            if let Ok(mut slot) = NOTE.lock() {
                *slot = Some(note);
                NEWS.store(true, Ordering::SeqCst);
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Is version `a` (like `0.3.1` or `v0.3.1`) newer than `b`?
#[cfg_attr(unix, allow(dead_code))] // used for the check on Windows
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Fetches the install script and runs it with the given options.
    const SCRIPT: &str = r#"
set -e
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$tmp"
elif command -v wget >/dev/null 2>&1; then wget -q "$1" -O "$tmp"
else echo "mzed: curl or wget is needed" >&2; exit 1; fi
shift
sh "$tmp" "$@"
"#;

    fn url() -> String {
        // another address can be given for mirrors and for testing
        std::env::var("MZED_INSTALL_URL").unwrap_or_else(|_| brand::INSTALL_URL.to_string())
    }

    /// Folder above `bin` in which this program is installed.
    fn prefix() -> PathBuf {
        let exe = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .unwrap_or_default();
        exe.parent()
            .and_then(|bin| bin.parent())
            .map(PathBuf::from)
            .unwrap_or_default()
    }

    /// `mzed update`: install the latest release now.
    pub fn manual() -> i32 {
        let prefix = prefix();
        if prefix == std::path::Path::new("/usr") {
            eprintln!("{}", t(M::UpdatePackage));
            return 1;
        }
        let status = Command::new("sh")
            .args([
                "-c",
                SCRIPT,
                "mzed-update",
                &url(),
                "--update",
                "--online",
                "--prefix",
            ])
            .arg(&prefix)
            .status();
        match status {
            Ok(s) if s.success() => 0,
            _ => {
                eprintln!("{}", t(M::UpdateFailed));
                1
            }
        }
    }

    /// One automatic check; returns what to tell the user, if anything.
    pub fn check() -> Option<String> {
        let prefix = prefix();
        if prefix == std::path::Path::new("/usr") || prefix.as_os_str().is_empty() {
            return None;
        }
        let out = Command::new("sh")
            .args(["-c", SCRIPT, "mzed-update", &url(), "--auto", "--prefix"])
            .arg(&prefix)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let result = text.lines().find_map(|l| l.strip_prefix("MZED_RESULT="))?;
        let version = |v: &str| v.trim_start_matches("mzed ").to_string();
        if let Some(v) = result.strip_prefix("updated:") {
            return Some(tf(M::AutoUpdated, &[&version(v)]));
        }
        if let Some(v) = result.strip_prefix("needs-root:") {
            return Some(tf(M::AutoNeedsRoot, &[&version(v)]));
        }
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    /// Do not open a console window for helper programs.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// `mzed update`: download the installer of the latest release and start
    /// it; it replaces this program once mzed has ended.
    pub fn manual() -> i32 {
        let url = std::env::var("MZED_INSTALL_URL").unwrap_or_else(|_| brand::MSI_URL.to_string());
        println!("{}", t(M::UpdateWindows));
        let script = format!(
            "$ErrorActionPreference='Stop'; $f = Join-Path $env:TEMP 'mzed-windows-x86_64.msi'; \
             Invoke-WebRequest -UseBasicParsing '{url}' -OutFile $f; \
             Start-Process msiexec.exe -ArgumentList '/i', ('\"' + $f + '\"')"
        );
        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .status();
        match status {
            Ok(s) if s.success() => 0,
            _ => {
                eprintln!("{}", t(M::UpdateFailed));
                1
            }
        }
    }

    /// Ask GitHub where "latest release" points to and compare the version
    /// in that address with ours. curl.exe is part of Windows 10 and 11.
    pub fn check() -> Option<String> {
        let out = Command::new("curl.exe")
            .args([
                "-sIL",
                "-o",
                "NUL",
                "-w",
                "%{url_effective}",
                "--max-time",
                "20",
                brand::LATEST_URL,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let address = String::from_utf8_lossy(&out.stdout);
        let latest = address
            .trim()
            .rsplit('/')
            .next()?
            .trim_start_matches('v')
            .to_string();
        if latest.is_empty() || !newer(&latest, brand::VERSION) {
            return None;
        }
        Some(tf(M::AutoAvailable, &[&latest]))
    }
}

use imp::check;
pub use imp::manual;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(newer("0.3.1", "0.3.0"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.2.9", "0.3.0"));
        assert!(!newer("garbage", "0.3.0"));
    }
}
