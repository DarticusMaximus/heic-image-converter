mod convert;
mod decode;
mod estimate;
mod formats;
mod heic;
mod metadata;
mod scan;
mod settings;
mod single_instance;
mod startup;

#[cfg(test)]
mod backend_integration;
#[cfg(test)]
mod codec_artifacts;
#[cfg(test)]
mod fixture_corpus;
#[cfg(test)]
mod format_matrix;
#[cfg(test)]
mod network_posture;
#[cfg(test)]
mod production_csp;
#[cfg(test)]
mod scale_bench;
#[cfg(test)]
mod source_review;
#[cfg(test)]
mod trust_gate;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
struct ConversionState {
    running: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

/// Shared by every estimate request. Each invocation claims the next generation;
/// a walk whose number is no longer the newest stops before its next sample
/// encode. No new IPC field carries this: the generation is internal, and a
/// superseded request still answers through the command's ordinary result.
#[derive(Default)]
struct EstimateState {
    generation: Arc<AtomicU64>,
}

#[tauri::command]
async fn scan_paths(paths: Vec<String>) -> Result<scan::ScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || scan::scan(&paths))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
async fn load_thumbnail(path: String, size: Option<u32>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || scan::thumbnail(&path, size.unwrap_or(128)))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn estimate_size(
    app: AppHandle,
    items: Vec<estimate::EstimateItem>,
    settings: formats::ConvertSettings,
) -> Result<estimate::EstimateResult, String> {
    let settings = settings.sanitized();
    let generation = app.state::<EstimateState>().generation.clone();
    let mine = generation.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        // A newer request increments the generation, so this walk stops at its
        // next sample-encode boundary instead of finishing work the frontend has
        // already superseded. The result is still the normal shape; the
        // frontend drops it because its input key no longer matches.
        estimate::estimate_with(&items, &settings, || {
            generation.load(Ordering::SeqCst) == mine
        })
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn convert_files(
    app: AppHandle,
    items: Vec<convert::ConvertItem>,
    settings: formats::ConvertSettings,
) -> Result<convert::ConversionOutcome, String> {
    if items.is_empty() {
        return Err("nothing to convert".into());
    }
    let settings = settings.sanitized();

    if let Some(dir) = &settings.output_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("could not create output folder: {err}"))?;
    }

    let state = app.state::<ConversionState>();
    if state
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("a conversion is already running".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    let cancel = state.cancel.clone();
    let running = state.running.clone();
    let worker_app = app.clone();

    let joined = tauri::async_runtime::spawn_blocking(move || {
        let outcome = convert::convert_all(&items, &settings, cancel, |event| {
            let _ = worker_app.emit("convert-progress", event);
        });
        running.store(false, Ordering::SeqCst);
        outcome
    })
    .await
    .map_err(|err| {
        // The pool task itself failed; make sure the app is not stuck "busy".
        app.state::<ConversionState>()
            .running
            .store(false, Ordering::SeqCst);
        err.to_string()
    })?;

    Ok(joined)
}

#[tauri::command]
fn cancel_conversion(app: AppHandle) {
    let state = app.state::<ConversionState>();
    if state.running.load(Ordering::SeqCst) {
        state.cancel.store(true, Ordering::SeqCst);
    }
}

/// Open a folder, or reveal a file in the system file manager.
#[tauri::command]
fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let target = Path::new(&path);
    let result = if target.is_dir() {
        app.opener().open_path(&path, None::<&str>)
    } else {
        app.opener().reveal_item_in_dir(target)
    };
    result.map_err(|err| err.to_string())
}

/// Reads the settings document from the app config directory, or `None` when
/// the file does not exist yet (first run). The read runs on the blocking pool
/// so a slow config location never stalls the IPC/main thread.
#[tauri::command]
async fn load_settings_file(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = settings::settings_path(&app)?;
        settings::read_settings(&path).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Writes the settings document into the app config directory, creating it on
/// first save. The frontend owns the JSON surface; this only moves text. Like
/// the load, the write runs on the blocking pool.
#[tauri::command]
async fn save_settings_file(app: AppHandle, contents: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = settings::settings_path(&app)?;
        settings::write_settings(&path, &contents).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| err.to_string())?
}

/// Paths handed to the binary on the command line, so "Open with" from a file
/// manager (and `heic-image-converter photo.heic`) pre-fills the queue. Relative
/// args resolve against the process's working directory.
#[tauri::command]
fn startup_paths() -> Vec<String> {
    single_instance::paths_from_args(
        std::env::args_os().skip(1),
        &std::env::current_dir().unwrap_or_default(),
    )
}

/// Drains the paths a second launch handed to the running process. The
/// `single-instance` event is only a signal; the frontend pulls the paths
/// through this command so a launch that beats the listener is not lost.
#[tauri::command]
fn take_pending_paths(app: AppHandle) -> Vec<String> {
    single_instance::take_pending(&app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    startup::require_webview2();
    tauri::Builder::default()
        // Registered first: a second process must be stopped before the rest
        // of setup runs. Its paths resolve against the launching process's cwd.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            let paths = single_instance::paths_from_args(
                argv.into_iter().skip(1),
                std::path::Path::new(&cwd),
            );
            if !paths.is_empty() {
                single_instance::push_pending(app, paths);
            }
            single_instance::activate_main_window(app);
            let _ = app.emit(single_instance::SINGLE_INSTANCE_EVENT, ());
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(single_instance::PendingPaths::default())
        .manage(ConversionState::default())
        .manage(EstimateState::default())
        .invoke_handler(tauri::generate_handler![
            scan_paths,
            load_thumbnail,
            estimate_size,
            convert_files,
            cancel_conversion,
            reveal_path,
            startup_paths,
            take_pending_paths,
            load_settings_file,
            save_settings_file
        ])
        .run(tauri::generate_context!())
        .expect("error while running the application");
}
