//! Single-instance path intake and window activation.

use std::ffi::OsString;
use std::path::Path;
use tauri::Manager;

/// Signals the frontend that a second launch handed paths to the running app.
pub(crate) const SINGLE_INSTANCE_EVENT: &str = "single-instance";

/// Args after the program name. Drops flags and anything that is not an
/// existing path. Relative args resolve against `base`, which is the launching
/// process's working directory; absolute args are kept. Preserves order and
/// returns the resolved path as a string.
///
/// Args are `Into<OsString>` so intake can use `std::env::args_os()`, which
/// never decodes argv and therefore never panics on a legal non-UTF-8 filename
/// or install path (`std::env::args()` does, even for `argv[0]`). The path is
/// checked as given and only the returned IPC string is converted lossily.
pub(crate) fn paths_from_args<I, A>(args: I, base: &Path) -> Vec<String>
where
    I: IntoIterator<Item = A>,
    A: Into<OsString>,
{
    args.into_iter()
        .map(Into::into)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .filter_map(|arg| {
            let resolved = base.join(&arg);
            resolved
                .exists()
                .then(|| resolved.to_string_lossy().into_owned())
        })
        .collect()
}

/// Second-launch paths that have not been handed to the frontend yet.
#[derive(Default)]
pub(crate) struct PendingPaths(std::sync::Mutex<Vec<String>>);

impl PendingPaths {
    /// Buffers each path that is not already waiting. A poisoned mutex is
    /// recovered rather than panicked: losing a second launch's paths must not
    /// take the app down.
    pub(crate) fn push(&self, paths: Vec<String>) {
        let mut buffered = match self.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        for path in paths {
            if !buffered.contains(&path) {
                buffered.push(path);
            }
        }
    }

    /// Drains the whole buffer, leaving it empty for the next launch.
    pub(crate) fn take(&self) -> Vec<String> {
        let mut buffered = match self.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        std::mem::take(&mut *buffered)
    }
}

/// Buffers a second launch's paths for the frontend to drain.
pub(crate) fn push_pending<R: tauri::Runtime>(app: &tauri::AppHandle<R>, paths: Vec<String>) {
    app.state::<PendingPaths>().push(paths);
}

/// Drains the buffered second-launch paths exactly once.
pub(crate) fn take_pending<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Vec<String> {
    app.state::<PendingPaths>().take()
}

/// Show, unminimize, and focus the `main` webview window. Errors are ignored:
/// a compositor may refuse focus, and that must not abort the handoff.
pub(crate) fn activate_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_from_args_keeps_existing_paths_in_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let a = dir.path().join("a.heic");
        let b = dir.path().join("b.heic");
        let missing = dir.path().join("missing.heic");
        std::fs::write(&a, b"a").expect("seed a");
        std::fs::write(&b, b"b").expect("seed b");

        let args = vec![
            "--flag".to_string(),
            a.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
            b.to_string_lossy().into_owned(),
        ];

        assert_eq!(
            paths_from_args(args, dir.path()),
            vec![
                a.to_string_lossy().into_owned(),
                b.to_string_lossy().into_owned()
            ]
        );
    }

    #[test]
    fn paths_from_args_drops_flags_and_missing_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.heic");

        let args = vec![
            "--flag".to_string(),
            missing.to_string_lossy().into_owned(),
            "-".to_string(),
        ];

        assert!(paths_from_args(args, dir.path()).is_empty());
    }

    #[test]
    fn paths_from_args_resolves_relative_paths_against_the_given_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let photo = dir.path().join("photo.heic");
        std::fs::write(&photo, b"photo").expect("seed photo");

        let args = vec![
            "photo.heic".to_string(),
            "missing.heic".to_string(),
            "--flag".to_string(),
        ];

        assert_eq!(
            paths_from_args(args, dir.path()),
            vec![photo.to_string_lossy().into_owned()]
        );
    }

    #[cfg(unix)]
    #[test]
    fn paths_from_args_survives_a_non_utf8_argument() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let name = OsString::from_vec(b"photo\xFF.heic".to_vec());
        let photo = dir.path().join(&name);
        std::fs::write(&photo, b"photo").expect("seed non-UTF-8 filename");

        let intake = std::panic::catch_unwind(|| paths_from_args(vec![name], dir.path()));
        let paths = intake.expect("a non-UTF-8 argument must not panic argv intake");

        assert_eq!(paths, vec![photo.to_string_lossy().into_owned()]);
    }

    #[test]
    fn pending_paths_are_drained_once() {
        let pending = PendingPaths::default();
        pending.push(vec!["a".to_string(), "b".to_string()]);

        assert_eq!(pending.take(), vec!["a".to_string(), "b".to_string()]);
        assert!(pending.take().is_empty());
    }

    #[test]
    fn pending_paths_ignore_duplicates_before_the_drain() {
        let pending = PendingPaths::default();
        pending.push(vec!["a".to_string(), "b".to_string()]);
        pending.push(vec!["b".to_string(), "c".to_string()]);

        assert_eq!(
            pending.take(),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    const LIB_RS: &str = include_str!("lib.rs");
    const SINGLE_INSTANCE_RS: &str = include_str!("single_instance.rs");
    const CARGO_TOML: &str = include_str!("../Cargo.toml");

    fn matching_brace(source: &str, open: usize) -> usize {
        assert_eq!(
            &source[open..open + 1],
            "{",
            "matching_brace must start at an opening brace"
        );
        let mut depth = 0usize;
        for (offset, ch) in source[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return open + offset;
                    }
                }
                _ => {}
            }
        }
        panic!("unbalanced braces from byte {open}");
    }

    #[test]
    fn startup_paths_takes_argv_as_os_strings() {
        assert!(
            !LIB_RS.contains("std::env::args()"),
            "startup_paths must not decode argv with std::env::args(): it panics on a non-UTF-8 entry"
        );
        assert!(
            LIB_RS.contains("std::env::args_os().skip(1)"),
            "startup_paths must intake argv with std::env::args_os().skip(1)"
        );
    }

    #[test]
    fn the_single_instance_plugin_is_registered_before_the_other_plugins() {
        let single = LIB_RS
            .find(".plugin(tauri_plugin_single_instance::init")
            .expect("single-instance plugin is registered");
        let opener = LIB_RS
            .find(".plugin(tauri_plugin_opener")
            .expect("opener plugin is registered");
        let dialog = LIB_RS
            .find(".plugin(tauri_plugin_dialog")
            .expect("dialog plugin is registered");

        assert!(
            single < opener,
            "single-instance plugin must be registered before the opener plugin"
        );
        assert!(
            single < dialog,
            "single-instance plugin must be registered before the dialog plugin"
        );
    }

    #[test]
    fn the_single_instance_crate_is_a_dependency() {
        assert!(
            CARGO_TOML.contains("tauri-plugin-single-instance"),
            "Cargo.toml must depend on tauri-plugin-single-instance"
        );
    }

    #[test]
    fn take_pending_paths_is_registered() {
        let start = LIB_RS
            .find("generate_handler!")
            .expect("generate_handler! is called");
        let rest = &LIB_RS[start..];
        let end = rest.find("])").expect("generate_handler! block is closed");
        assert!(
            rest[..end].contains("take_pending_paths"),
            "take_pending_paths must be registered in generate_handler!"
        );
    }

    #[test]
    fn a_second_launch_requests_a_raise_even_without_paths() {
        let callback = LIB_RS
            .find("tauri_plugin_single_instance::init")
            .expect("the single-instance callback is registered");
        let callback_tail = &LIB_RS[callback..];
        let callback_end = callback_tail
            .find("}))")
            .expect("the single-instance callback is closed");

        let guard = "if !paths.is_empty() {";
        let guard_open = callback_tail
            .find(guard)
            .expect("the callback guards pending paths behind `if !paths.is_empty()`")
            + guard.len()
            - 1;
        let guard_close = matching_brace(callback_tail, guard_open);

        assert!(
            guard_close < callback_end,
            "the `if !paths.is_empty()` block must close inside the callback"
        );
        assert!(
            callback_tail[guard_open..=guard_close].contains("push_pending"),
            "push_pending must run inside the `if !paths.is_empty()` block: \
             only a launch that carried real paths buffers them"
        );
        assert!(
            callback_tail[guard_close + 1..callback_end].contains("activate_main_window"),
            "activate_main_window must run after the `if !paths.is_empty()` block, \
             so every second-instance event requests a raise, even with no paths"
        );
    }

    #[test]
    fn a_refused_raise_cannot_abort_the_handoff() {
        let function = SINGLE_INSTANCE_RS
            .find("pub(crate) fn activate_main_window")
            .expect("activate_main_window is defined in this file");
        let body_end = function
            + SINGLE_INSTANCE_RS[function..]
                .find("#[cfg(test)]")
                .expect("the test module follows the production code");
        let body = &SINGLE_INSTANCE_RS[function..body_end];

        let show = body
            .find("let _ = window.show();")
            .expect("activate_main_window must `let _ = window.show();`");
        let unminimize = body
            .find("let _ = window.unminimize();")
            .expect("activate_main_window must `let _ = window.unminimize();`");
        let focus = body
            .find("let _ = window.set_focus();")
            .expect("activate_main_window must `let _ = window.set_focus();`");

        assert!(
            show < unminimize && unminimize < focus,
            "activate_main_window must show, then unminimize, then focus the window, \
             discarding each result with `let _ =`: a refused compositor raise must \
             not abort the second-launch handoff"
        );
    }
}
