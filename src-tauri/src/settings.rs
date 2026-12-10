//! Durable settings file bytes. JSON semantics — parsing, validation, and
//! defaults — live in `src/settings.ts`; this module only moves text.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::Manager;

/// File name of the settings document inside the app config directory.
pub(crate) const SETTINGS_FILE: &str = "settings.json";

/// Largest settings document accepted on read or save.
pub(crate) const MAX_SETTINGS_BYTES: u64 = 64 * 1024;

/// How many differently named temps we are willing to try when the preferred
/// `<pid>` name is occupied. A recycled PID leaves at most one stale file per
/// crash, so a handful of attempts covers any realistic config directory while
/// still failing fast instead of spinning on an unusable one.
const MAX_TEMP_ATTEMPTS: u32 = 64;

/// Temp file for one write attempt: the first is the historical
/// `settings.json.<pid>.tmp`; later attempts add an index so a stale file from
/// a recycled PID is left untouched and the save still succeeds.
fn temp_path(path: &Path, attempt: u32) -> PathBuf {
    let pid = std::process::id();
    path.with_file_name(if attempt == 0 {
        format!("{SETTINGS_FILE}.{pid}.tmp")
    } else {
        format!("{SETTINGS_FILE}.{pid}.{attempt}.tmp")
    })
}

/// Creates the temp file exclusively and writes `contents` into it.
///
/// `create_new(true)` is `O_CREAT | O_EXCL`, which refuses to follow or reuse
/// anything already at the path (including a planted symlink), so a predictable
/// temp name cannot redirect this write. On Unix the file is created `0600`,
/// owner-only regardless of umask. Windows has no `mode`; exclusive creation
/// there still blocks reusing a pre-planted reparse point, and the file
/// inherits the config directory's ACL — normally the user's own profile.
fn write_temp(temp: &Path, contents: &str) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(temp)?;
    if let Err(err) = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(temp);
        return Err(err);
    }
    Ok(())
}

pub(crate) fn settings_path<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join(SETTINGS_FILE))
        .map_err(|err| err.to_string())
}

/// Reads the settings text, or `None` when the file does not exist yet. The
/// body is read through the opened handle, never by path: the handle's own
/// metadata decides whether the object is a regular file, and `take` caps the
/// read at one byte past `MAX_SETTINGS_BYTES`, so no on-disk object can make
/// this allocate more than the cap. A non-regular file (device, FIFO,
/// directory) or a symlink at the settings path is refused with `InvalidData`
/// instead of followed. Any other I/O error is returned so the caller can
/// decide what to do.
pub(crate) fn read_settings(path: &Path) -> std::io::Result<Option<String>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "settings path is not a regular file",
        ));
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "settings path is a symlink",
            ));
        }
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    }
    let mut body = String::new();
    file.take(MAX_SETTINGS_BYTES + 1)
        .read_to_string(&mut body)?;
    if body.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("settings file is longer than the {MAX_SETTINGS_BYTES} byte cap"),
        ));
    }
    Ok(Some(body))
}

/// Publishes `contents` atomically: a per-process temp file in the same
/// directory is renamed over the target, so a reader sees the old file or the
/// whole new one, never a half-written document. A document longer than
/// `MAX_SETTINGS_BYTES` is refused before the directory is created.
///
/// The temp is created exclusively; if this process's preferred name is already
/// taken (a stale temp from a recycled PID, or a concurrent save) we try the
/// next indexed name rather than truncating or deleting a file we cannot prove
/// is ours. Every temp this call creates is removed on both the success and
/// failure paths — after `rename` it no longer exists, and a failed write or
/// rename cleans up explicitly.
pub(crate) fn write_settings(path: &Path, contents: &str) -> std::io::Result<()> {
    let len = contents.len() as u64;
    if len > MAX_SETTINGS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("settings document is {len} bytes, over the {MAX_SETTINGS_BYTES} byte cap"),
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut last_conflict = None;
    for attempt in 0..MAX_TEMP_ATTEMPTS {
        let temp = temp_path(path, attempt);
        match write_temp(&temp, contents) {
            Ok(()) => {
                let renamed = std::fs::rename(&temp, path);
                let _ = std::fs::remove_file(&temp);
                return renamed;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                last_conflict = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_conflict.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "no free settings temp file name",
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_returns_none_for_a_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);

        assert_eq!(read_settings(&path).expect("read"), None);
    }

    #[test]
    fn read_returns_the_stored_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        let stored = "{\n  \"format\": \"jpeg\"\n}\n";
        std::fs::write(&path, stored).expect("seed");

        assert_eq!(read_settings(&path).expect("read").as_deref(), Some(stored));
    }

    #[test]
    fn read_rejects_a_settings_file_over_the_size_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, "x".repeat(MAX_SETTINGS_BYTES as usize + 1)).expect("seed oversized");

        let err = read_settings(&path).expect_err("oversized read");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        std::fs::write(&path, "x".repeat(MAX_SETTINGS_BYTES as usize)).expect("seed at cap");
        assert!(read_settings(&path).expect("at-cap read").is_some());
    }

    #[test]
    fn read_accepts_a_regular_file_at_exactly_the_size_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        std::fs::write(&path, "x".repeat(MAX_SETTINGS_BYTES as usize)).expect("seed at cap");

        let contents = read_settings(&path)
            .expect("at-cap read")
            .expect("some body");
        assert_eq!(contents.len() as u64, MAX_SETTINGS_BYTES);
    }

    #[cfg(unix)]
    fn attach_fifo_writer(
        path: &Path,
    ) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
        use std::sync::mpsc;

        let writer_path = path.to_path_buf();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let writer = std::thread::spawn(move || {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(&writer_path)
                .expect("open fifo for writing");
            let _ = release_rx.recv_timeout(std::time::Duration::from_secs(30));
            drop(file);
        });
        (release_tx, writer)
    }

    #[cfg(unix)]
    fn read_within(path: &Path, timeout: std::time::Duration) -> std::io::Result<Option<String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let read_path = path.to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(read_settings(&read_path));
        });
        rx.recv_timeout(timeout)
            .expect("read_settings did not return; the read is unbounded")
    }

    #[cfg(unix)]
    #[test]
    fn read_rejects_a_symlink_to_a_character_device() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        std::os::unix::fs::symlink("/dev/zero", &path).expect("plant symlink");

        let err = read_within(&path, std::time::Duration::from_secs(5))
            .expect_err("a symlink to a character device must be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[cfg(unix)]
    #[test]
    fn read_rejects_a_symlink_even_to_a_regular_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let real = dir.path().join("elsewhere.json");
        std::fs::write(&real, "{\"format\":\"jpeg\"}").expect("seed target");
        let path = dir.path().join(SETTINGS_FILE);
        std::os::unix::fs::symlink(&real, &path).expect("plant symlink");

        let err = read_settings(&path).expect_err("a settings symlink must not be followed");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[cfg(unix)]
    #[test]
    fn read_rejects_a_fifo_with_a_stalled_writer() {
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("path has no nul");
        let created = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(created, 0, "mkfifo: {}", std::io::Error::last_os_error());

        let (release, writer) = attach_fifo_writer(&path);
        let result = read_within(&path, std::time::Duration::from_secs(5));
        let _ = release.send(());
        writer.join().expect("stalled writer exits");

        let err = result.expect_err("a fifo must be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn save_creates_the_config_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("config").join(SETTINGS_FILE);

        write_settings(&path, "stored").expect("write");

        assert_eq!(std::fs::read_to_string(&path).expect("read back"), "stored");
    }

    #[test]
    fn save_rejects_settings_over_the_size_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);

        let oversized = "x".repeat(MAX_SETTINGS_BYTES as usize + 1);
        assert!(write_settings(&path, &oversized).is_err());
        assert!(!path.exists(), "oversized save created a file");

        let at_cap = "x".repeat(MAX_SETTINGS_BYTES as usize);
        write_settings(&path, &at_cap).expect("at-cap write");
        assert!(path.exists(), "at-cap save created no file");
    }

    #[test]
    fn save_replaces_the_file_and_leaves_no_temp() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);

        write_settings(&path, "first").expect("first write");
        write_settings(&path, "second").expect("second write");

        assert_eq!(std::fs::read_to_string(&path).expect("read back"), "second");
        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
    }

    #[test]
    fn save_survives_a_stale_temp_from_a_recycled_pid() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        let stale = temp_path(&path, 0);
        std::fs::write(&stale, "stale").expect("seed stale temp");

        write_settings(&path, "stored").expect("write");

        assert_eq!(std::fs::read_to_string(&path).expect("read back"), "stored");
        assert_eq!(
            std::fs::read_to_string(&stale).expect("stale temp"),
            "stale",
            "a temp file this process did not create must not be clobbered"
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_does_not_follow_a_pre_planted_temp_symlink() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);
        let sentinel = dir.path().join("sentinel");
        std::fs::write(&sentinel, "sentinel").expect("seed sentinel");
        symlink(&sentinel, temp_path(&path, 0)).expect("plant symlink");

        write_settings(&path, "stored").expect("write");

        assert_eq!(std::fs::read_to_string(&path).expect("read back"), "stored");
        assert_eq!(
            std::fs::read_to_string(&sentinel).expect("sentinel"),
            "sentinel",
            "a pre-planted temp symlink must not redirect the write"
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_creates_the_file_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SETTINGS_FILE);

        write_settings(&path, "stored").expect("write");

        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "settings file mode {mode:o}");
    }

    #[test]
    fn save_reports_an_io_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "not a directory").expect("seed blocker");
        let path = blocker.join(SETTINGS_FILE);

        assert!(write_settings(&path, "stored").is_err());
    }

    /// The bundle identifier is the directory segment, never the product name.
    #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
    fn assert_settings_location(path: &Path, base: &Path) {
        assert_eq!(
            path,
            base.join("io.darticus.heicconverter").join(SETTINGS_FILE)
        );
        assert_eq!(
            path.parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str()),
            Some("io.darticus.heicconverter")
        );
        assert!(
            !path.to_string_lossy().contains("HEIC Image Converter"),
            "path used the product name: {}",
            path.display()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn settings_file_lives_beneath_the_xdg_config_directory() {
        let app = tauri::test::mock_builder()
            .build(tauri::generate_context!())
            .expect("mock app");
        let path = settings_path(app.handle()).expect("settings path");

        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".config")
            });
        assert_settings_location(&path, &base);
    }

    #[cfg(windows)]
    #[test]
    fn settings_file_lives_beneath_the_appdata_directory() {
        let app = tauri::test::mock_builder()
            .build(tauri::generate_context!())
            .expect("mock app");
        let path = settings_path(app.handle()).expect("settings path");

        let base = PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"));
        assert_settings_location(&path, &base);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn settings_file_lives_beneath_application_support() {
        let app = tauri::test::mock_builder()
            .build(tauri::generate_context!())
            .expect("mock app");
        let path = settings_path(app.handle()).expect("settings path");

        let base = PathBuf::from(std::env::var_os("HOME").expect("HOME"))
            .join("Library")
            .join("Application Support");
        assert_settings_location(&path, &base);
    }
}
