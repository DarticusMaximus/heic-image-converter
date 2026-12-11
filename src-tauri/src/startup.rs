//! Startup guard for the Windows WebView2 runtime.

// Off Windows the guard is inert and only the tests below use these items.
#![cfg_attr(not(windows), allow(dead_code))]

/// What probing the WebView2 runtime found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WebView2Runtime {
    Present(String),
    Missing,
}

/// Tauri itself uses `wry::webview_version().is_ok()` as the installation
/// test; an empty or whitespace answer is treated as missing here so a runtime
/// that answers without a version is not mistaken for one that works.
pub(crate) fn classify_webview_version(result: Result<String, String>) -> WebView2Runtime {
    match result {
        Ok(version) if !version.trim().is_empty() => WebView2Runtime::Present(version),
        Ok(_) | Err(_) => WebView2Runtime::Missing,
    }
}

/// Shown when the runtime is absent: what is missing, what to do, and where to
/// get it. No network call and no minimum version check.
pub(crate) const MISSING_WEBVIEW2_MESSAGE: &str = "HEIC Image Converter needs the Microsoft Edge WebView2 Runtime to open its window, and it is not installed on this computer.\n\nInstall it from Microsoft, then start the app again:\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Stops the process before a window is built when the runtime is absent.
///
/// The dialog is the only surface available: a release Windows build has no
/// console, so a message written to stderr would never be seen.
#[cfg(windows)]
pub(crate) fn require_webview2() {
    let probe = tauri::webview_version().map_err(|err| err.to_string());
    if let WebView2Runtime::Missing = classify_webview_version(probe) {
        show_missing_runtime_message();
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn show_missing_runtime_message() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };

    let text: Vec<u16> = MISSING_WEBVIEW2_MESSAGE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let caption: Vec<u16> = "HEIC Image Converter"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn require_webview2() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_version_is_present() {
        assert_eq!(
            classify_webview_version(Ok("141.0.3537.85".to_string())),
            WebView2Runtime::Present("141.0.3537.85".to_string())
        );
    }

    #[test]
    fn an_empty_version_is_missing() {
        assert_eq!(
            classify_webview_version(Ok(String::new())),
            WebView2Runtime::Missing
        );
        assert_eq!(
            classify_webview_version(Ok("   ".to_string())),
            WebView2Runtime::Missing
        );
    }

    #[test]
    fn a_failed_probe_is_missing() {
        assert_eq!(
            classify_webview_version(Err("WebView2 is not installed".to_string())),
            WebView2Runtime::Missing
        );
    }

    #[test]
    fn the_message_names_the_runtime_the_next_step_and_the_download() {
        for needle in [
            "Microsoft Edge WebView2 Runtime",
            "Install",
            "https://go.microsoft.com/fwlink/p/?LinkId=2124703",
        ] {
            assert!(
                MISSING_WEBVIEW2_MESSAGE.contains(needle),
                "MISSING_WEBVIEW2_MESSAGE must name `{needle}`"
            );
        }
    }

    const LIB_RS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs");

    #[test]
    fn the_runtime_check_runs_before_the_window_is_built() {
        let source = std::fs::read_to_string(LIB_RS_PATH)
            .unwrap_or_else(|err| panic!("could not read {LIB_RS_PATH}: {err}"));
        let check = source
            .find("startup::require_webview2()")
            .expect("run() calls startup::require_webview2()");
        let builder = source
            .find("tauri::Builder::default()")
            .expect("run() builds the Tauri application");

        assert!(
            check < builder,
            "startup::require_webview2() must run before tauri::Builder::default()"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_probe_reports_a_version_on_this_machine() {
        let version = tauri::webview_version().expect("WebView2 is installed on this machine");
        assert!(
            !version.trim().is_empty(),
            "webview_version returned an empty version: {version:?}"
        );
    }
}
