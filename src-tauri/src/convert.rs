//! The conversion pipeline: decode -> optional resize -> encode -> write.

use crate::decode::{self, flatten_to_rgb};
use crate::formats::{ConvertSettings, InputKind, OutputFormat};
use crate::metadata::KeptMetadata;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ExtendedColorType, ImageEncoder};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertItem {
    pub path: String,
    /// Folder that was dropped, if this file was discovered inside one.
    pub root: Option<String>,
    /// Path relative to `root`.
    pub relative: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOutcome {
    pub path: String,
    pub output_path: Option<String>,
    pub output_bytes: Option<u64>,
    pub input_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub error: Option<String>,
    pub cancelled: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionOutcome {
    pub results: Vec<FileOutcome>,
    pub cancelled: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub path: String,
    pub outcome: FileOutcome,
}

/// How often a blocked waiter re-checks the cancel flag. The flag is set from
/// another thread and cannot wake a `Condvar`, so the wait is a bounded poll.
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

// The gate is the ordered-commit primitive: encoding stays parallel, writing is
// serialised by index so a cancelled batch leaves a contiguous prefix on disk.
struct GateState {
    /// Index allowed to write next.
    next: usize,
    /// Set once the batch is cancelled; permanent for the batch.
    sealed: bool,
}

/// What a blocked index is allowed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// This index is next in line and may write its file.
    Write,
    /// The batch is sealed: discard the prepared bytes.
    Sealed,
}

/// Releases writers strictly in index order.
struct CommitGate {
    state: Mutex<GateState>,
    ready: Condvar,
    cancel: Arc<AtomicBool>,
}

impl CommitGate {
    fn new(cancel: Arc<AtomicBool>) -> Self {
        Self {
            state: Mutex::new(GateState {
                next: 0,
                sealed: false,
            }),
            ready: Condvar::new(),
            cancel,
        }
    }

    /// Locks the shared state. One panicking worker must not poison the gate
    /// for the rest of the batch.
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Blocks until `index` may act, or the batch is sealed.
    fn wait_for(&self, index: usize) -> Turn {
        let mut state = self.lock();
        loop {
            if state.sealed {
                return Turn::Sealed;
            }
            if self.cancel.load(Ordering::Relaxed) {
                state.sealed = true;
                self.ready.notify_all();
                return Turn::Sealed;
            }
            if state.next == index {
                return Turn::Write;
            }
            let (guard, _) = self
                .ready
                .wait_timeout(state, CANCEL_POLL_INTERVAL)
                .unwrap_or_else(PoisonError::into_inner);
            state = guard;
        }
    }

    /// Records that `index` is decided and releases the next index. Idempotent:
    /// a second advance for the same index does nothing, so an index can never
    /// skip its turn.
    fn advance(&self, index: usize) {
        let mut state = self.lock();
        if !state.sealed && state.next == index {
            state.next = index + 1;
            self.ready.notify_all();
        }
    }

    /// Seals the batch permanently. Setting the cancel flag again afterwards
    /// changes nothing. The worker sequence seals through the flag inside
    /// `wait_for`, so this explicit entry point has no caller yet; it is part of
    /// the gate contract and the tests drive it through the flag.
    #[allow(dead_code)]
    fn seal(&self) {
        let mut state = self.lock();
        state.sealed = true;
        self.ready.notify_all();
    }
}

/// Advances its index when dropped, so a panic after the gate has released this
/// index cannot leave `next` parked and stall the rest of the batch.
struct AdvanceOnDrop<'a> {
    gate: &'a CommitGate,
    index: usize,
}

impl<'a> AdvanceOnDrop<'a> {
    fn new(gate: &'a CommitGate, index: usize) -> Self {
        Self { gate, index }
    }
}

impl Drop for AdvanceOnDrop<'_> {
    fn drop(&mut self) {
        self.gate.advance(self.index);
    }
}

/// The conversion pool's width for one batch: one worker per two logical CPUs
/// for every format, capped at six, except HEIC, whose decode is heavier per
/// file and gets one worker per six CPUs, capped at three.
///
/// This is the only implementation of the pool-width arithmetic. The scale
/// driver's gate-share denominator divides by this width, so it calls this
/// function instead of restating the clamps.
pub(crate) fn worker_count(format: OutputFormat, cores: usize) -> usize {
    if format == OutputFormat::Heic {
        (cores / 6).clamp(1, 3)
    } else {
        (cores / 2).clamp(1, 6)
    }
}

/// The only thing a contained panic ever tells the user. The cause is emitted
/// out-of-band by `emit_panic`, so this text must stay free of diagnostics.
const PANIC_ERROR: &str = "internal error while converting this file";

// Capture of the lines `emit_panic` writes during tests. Each test runs on its
// own thread, so this thread-local sink keeps one test's contained panic out of
// another's view. Release builds carry none of it.
#[cfg(test)]
thread_local! {
    static PANIC_LOG: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Drain the panic lines captured on the calling thread. Test-only.
#[cfg(test)]
fn take_panic_log() -> Vec<String> {
    PANIC_LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

/// The downcast cause of a panic payload, or a placeholder when it is not a
/// string. `panic!` with a format produces `String`; a literal produces
/// `&'static str`; `panic_any` can produce anything.
fn panic_cause(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.as_str()
    } else {
        "<non-string panic payload>"
    }
}

/// Write one line describing a contained panic. Tests capture it in the
/// thread-local sink; everything else writes it to stderr, the same sink
/// `heic::guard` uses.
#[cfg(test)]
fn emit_line(line: String) {
    PANIC_LOG.with(|log| log.borrow_mut().push(line));
}

#[cfg(not(test))]
fn emit_line(line: String) {
    eprintln!("{line}");
}

/// Report a contained panic once: the stage, the downcast cause, the item path
/// and the boundary call site. The payload is still discarded afterwards — the
/// per-file error and its `Display` text are unchanged.
fn emit_panic(
    stage: &str,
    payload: &(dyn std::any::Any + Send),
    path: &str,
    at: &std::panic::Location<'_>,
) {
    emit_line(format!(
        "convert: the {stage} panicked: {} (path {path}, at {at})",
        panic_cause(payload)
    ));
}

/// Run one file's work under `catch_unwind`, so a panic fails that file alone.
/// A panic is reported out-of-band with its stage, cause and path, then turned
/// into `on_panic()`; every contained panic therefore leaves exactly one
/// observable line.
#[track_caller]
fn contain_panic<T>(
    stage: &str,
    path: &str,
    f: impl FnOnce() -> T,
    on_panic: impl FnOnce() -> T,
) -> T {
    match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            emit_panic(
                stage,
                payload.as_ref(),
                path,
                std::panic::Location::caller(),
            );
            on_panic()
        }
    }
}

/// Run the whole batch. Encoding stays parallel; writing is released in queue
/// order by one `CommitGate`, so a cancelled batch leaves a contiguous prefix of
/// decided items and nothing partial on disk.
pub fn convert_all(
    items: &[ConvertItem],
    settings: &ConvertSettings,
    cancel: Arc<AtomicBool>,
    progress: impl Fn(ProgressEvent) + Send + Sync,
) -> ConversionOutcome {
    // Feature 06 §4: the phase counters belong to one batch, so the batch opens
    // by zeroing them. Test-only: the release build has no counters at all.
    #[cfg(test)]
    metrics::reset();

    let total = items.len();
    let completed = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    let workers = worker_count(settings.format, cores);

    let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build();

    // Every queued source, built once for the whole batch: the planner and the
    // write-site guard both compare against it, so a planned or committed output
    // can never land on any queued file — not only on its own source.
    let sources = SourceSet::new(items);

    // Resolve every output path before any worker starts, so two images with
    // the same name can't race for the same file.
    let targets = plan_targets(items, settings, &sources);

    let run = || {
        let gate = CommitGate::new(Arc::clone(&cancel));
        // Borrowed once so the `move` closures below capture a `&SourceSet`
        // instead of moving the set out of this scope.
        let sources = &sources;
        // Indices are claimed monotonically, one per worker at a time: a worker
        // can never wait on index `k` while some index below `k` is still
        // unclaimed, so the lowest unfinished index is always being worked on
        // by a thread that is not blocked. That is what rules out a deadlock.
        let cursor = AtomicUsize::new(0);
        // Outcomes are stored by index, so the returned rows stay in queue
        // order however the workers interleave.
        let slots: Mutex<Vec<Option<FileOutcome>>> = Mutex::new((0..total).map(|_| None).collect());

        // One task per worker slot; each claims indices from the shared cursor
        // until the queue is exhausted. Never more than `workers` items in
        // flight, so at most one encoded buffer exists per worker.
        (0..workers.min(total)).into_par_iter().for_each(|_| {
            loop {
                let index = cursor.fetch_add(1, Ordering::Relaxed);
                if index >= total {
                    break;
                }
                let item = &items[index];

                // 1. Cancelled already: no decode, no gate. It still spends its
                //    progress event and its result slot.
                if cancel.load(Ordering::Relaxed) {
                    let outcome = cancelled_outcome(item);
                    emit_progress(&progress, &completed, total, item, &outcome);
                    slots.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(outcome);
                    continue;
                }

                // 2. Validate, then decode -> resize -> encode, all inside
                //    `catch_unwind`. A rejection, a prepare failure or a panic is a
                //    per-file error: it still takes its turn at the gate below, so
                //    failures stay inside the processed prefix instead of
                //    truncating it. A `None` target is decided here as well.
                #[cfg(test)]
                metrics::add_item();
                #[cfg(test)]
                let prepare_started = std::time::Instant::now();
                let prepared = contain_panic(
                    "prepare",
                    &item.path,
                    || {
                        if let Some(relative) = item.relative.as_deref() {
                            validate_relative(relative)?;
                        }
                        let Some(target) = targets[index].as_deref() else {
                            return Err("could not find a free output name".to_string());
                        };
                        Ok((target.to_path_buf(), prepare(item, settings)))
                    },
                    || Err(PANIC_ERROR.to_string()),
                );
                #[cfg(test)]
                metrics::add_prepare(prepare_started.elapsed());

                // 3. Wait for this index's turn.
                #[cfg(test)]
                let gate_started = std::time::Instant::now();
                let turn = gate.wait_for(index);
                #[cfg(test)]
                metrics::add_gate(gate_started.elapsed());
                let outcome = match turn {
                    // 4. Sealed: the prepared bytes are discarded with `prepared`.
                    Turn::Sealed => {
                        let outcome = cancelled_outcome(item);
                        // Sealed items do not hold the gate, so their events may
                        // arrive in any order after the seal.
                        emit_progress(&progress, &completed, total, item, &outcome);
                        outcome
                    }
                    // 5. Write (or record the error decided in step 2). The guard
                    //    advances the gate if the write or the event below panics.
                    Turn::Write => {
                        let advance = AdvanceOnDrop::new(&gate, index);
                        #[cfg(test)]
                        let commit_started = std::time::Instant::now();
                        let outcome = contain_panic(
                            "commit",
                            &item.path,
                            move || match prepared {
                                Ok((target, prepared)) => {
                                    commit(item, settings, &target, &sources, prepared)
                                }
                                Err(err) => failed_outcome(item, err),
                            },
                            || failed_outcome(item, PANIC_ERROR),
                        );
                        #[cfg(test)]
                        metrics::add_commit(commit_started.elapsed());

                        // 6. Emit before advancing: that ordering is what makes
                        //    prefix events arrive in queue order.
                        emit_progress(&progress, &completed, total, item, &outcome);
                        // 7. Release the next index. Idempotent with the guard.
                        gate.advance(index);
                        drop(advance);
                        outcome
                    }
                };

                slots.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(outcome);
            }
        });

        let slots = slots.into_inner().unwrap_or_else(PoisonError::into_inner);
        slots
            .into_iter()
            .map(|slot| slot.expect("every claimed index must store exactly one outcome"))
            .collect::<Vec<_>>()
    };

    let results = match pool {
        Ok(pool) => pool.install(run),
        Err(_) => run(),
    };

    ConversionOutcome {
        cancelled: results.iter().any(|r| r.cancelled),
        results,
    }
}

/// A per-file cancellation: no output, no dimensions, no error. Cancelled
/// before any work started, or after the gate sealed the batch.
fn cancelled_outcome(item: &ConvertItem) -> FileOutcome {
    FileOutcome {
        path: item.path.clone(),
        output_path: None,
        output_bytes: None,
        input_bytes: file_size(&item.path),
        width: None,
        height: None,
        error: None,
        cancelled: true,
    }
}

/// Emits the one progress event an item is owed, numbering it in completion
/// order. Called before the gate is advanced, so events for items that held
/// their turn arrive in queue order.
fn emit_progress<F: Fn(ProgressEvent) + Send + Sync>(
    progress: &F,
    completed: &AtomicUsize,
    total: usize,
    item: &ConvertItem,
    outcome: &FileOutcome,
) {
    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
    progress(ProgressEvent {
        completed: done,
        total,
        path: item.path.clone(),
        outcome: outcome.clone(),
    });
}

/// Decode, scale and encode a single file without writing anything. Used by
/// both the real conversion and the size estimator.
pub fn encode_bytes(
    path: &Path,
    settings: &ConvertSettings,
) -> Result<(Vec<u8>, u32, u32), String> {
    let kind = InputKind::from_path(path).ok_or_else(|| "unsupported format".to_string())?;
    // Best-effort: on any parse failure `extract` answers empty, so a source
    // that cannot carry metadata never fails a conversion.
    let metadata = crate::metadata::extract(path, kind);
    let image = decode::load(path, kind)?;
    let image = resize(image, settings.max_dimension);
    let (width, height) = (image.width(), image.height());
    let bytes = encode(image, settings, metadata)?;
    Ok((bytes, width, height))
}

/// A decided per-file failure: no output, no dimensions, one message. Used for
/// the `None` target and the panic path so both keep their queue slot.
fn failed_outcome(item: &ConvertItem, error: impl Into<String>) -> FileOutcome {
    FileOutcome {
        path: item.path.clone(),
        output_path: None,
        output_bytes: None,
        input_bytes: file_size(&item.path),
        width: None,
        height: None,
        error: Some(error.into()),
        cancelled: false,
    }
}

/// An encoded image that has not touched the filesystem yet. Decode, resize and
/// encode live in `prepare`; writing is `commit`'s job.
struct Prepared {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

/// Decode, scale and encode a single file. Creates no directories and writes no
/// files, so an item that never gets its turn leaves nothing on disk.
fn prepare(item: &ConvertItem, settings: &ConvertSettings) -> Result<Prepared, String> {
    let (bytes, width, height) = encode_bytes(Path::new(&item.path), settings)?;
    Ok(Prepared {
        bytes,
        width,
        height,
    })
}

/// Write a prepared image to `target` and describe the result. A prepared error
/// writes nothing.
fn commit(
    item: &ConvertItem,
    settings: &ConvertSettings,
    target: &Path,
    sources: &SourceSet,
    prepared: Result<Prepared, String>,
) -> FileOutcome {
    let mut outcome = FileOutcome {
        path: item.path.clone(),
        output_path: None,
        output_bytes: None,
        input_bytes: file_size(&item.path),
        width: None,
        height: None,
        error: None,
        cancelled: false,
    };

    // `plan_targets` can no longer hand back any queued source, but a write site
    // that trusts the planner is one bug away from destroying the user's
    // original. The set covers the whole batch, so another item's file is refused
    // here too, not just this item's own source.
    if sources.contains(target) {
        outcome.error = Some("refusing to overwrite the source image".into());
        return outcome;
    }

    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(err) => {
            outcome.error = Some(err);
            return outcome;
        }
    };

    if let Some(parent) = target.parent() {
        if let Err(err) = std::fs::create_dir_all(parent) {
            outcome.error = Some(format!("could not create output folder: {err}"));
            return outcome;
        }
    }
    match write_atomic(target, &prepared.bytes, settings.overwrite) {
        Ok(()) => {
            outcome.output_path = Some(target.to_string_lossy().into_owned());
            outcome.output_bytes = Some(prepared.bytes.len() as u64);
            outcome.width = Some(prepared.width);
            outcome.height = Some(prepared.height);
        }
        // `write_atomic` already returns a user-facing message.
        Err(err) => outcome.error = Some(err),
    }

    outcome
}

/// Process-wide counter behind temp file names. Two workers writing into the
/// same folder at the same time can never pick the same temp name.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Removes the temp file on drop unless the rename disarmed it. This is what
/// keeps a failed write (including a panic between create and rename) from
/// leaving a `.part` file behind.
struct TempCleanup {
    path: Option<PathBuf>,
}

impl TempCleanup {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    /// Called once the rename has moved the temp file to its final name.
    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempCleanup {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn lacks_hard_links(err: &std::io::Error) -> bool {
    if matches!(
        err.kind(),
        std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
    ) {
        return true;
    }
    #[cfg(windows)]
    if err.raw_os_error() == Some(1) {
        return true; // ERROR_INVALID_FUNCTION: FAT/exFAT reject CreateHardLinkW
    }
    false
}

/// Publishes `temp` under `target` without replacing an existing destination.
///
/// On filesystems with hard links this is atomic: `hard_link` creates the
/// target name and fails with `EEXIST` if a file appeared there during the
/// write, so a concurrent creator is never clobbered. Where hard links are
/// unavailable (some Windows filesystems, permission-restricted mounts) the
/// publish falls back to an existence check followed by `rename`, which is
/// best-effort and keeps the pre-planning race window documented in
/// `docs/BEHAVIOR.md`.
fn publish_no_clobber(temp: &Path, target: &Path, name: &str) -> Result<(), String> {
    publish_via_link(
        temp,
        target,
        name,
        |from, to| std::fs::hard_link(from, to),
        |path| std::fs::remove_file(path),
    )
}

fn publish_via_link(
    temp: &Path,
    target: &Path,
    name: &str,
    link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    unlink: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    match link(temp, target) {
        Ok(()) => {
            let _ = unlink(temp);
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(format!("could not write file: {name} already exists"))
        }
        Err(err) if lacks_hard_links(&err) => publish_fallback(temp, target, name),
        Err(err) => Err(format!("could not write file: {err}")),
    }
}

fn publish_fallback(temp: &Path, target: &Path, name: &str) -> Result<(), String> {
    if taken_on_disk(target) {
        return Err(format!("could not write file: {name} already exists"));
    }
    std::fs::rename(temp, target).map_err(|err| format!("could not write file: {err}"))
}

/// Writes `bytes` to `target` via a sibling temp file and an atomic publish.
/// The caller has already created `target`'s parent directory.
fn write_atomic(target: &Path, bytes: &[u8], overwrite: bool) -> Result<(), String> {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| target.display().to_string());

    // Closes the window between planning and writing: the planner already
    // steered away from existing names when overwrite is off, but a file that
    // appeared in the meantime must not be clobbered silently. `taken_on_disk`
    // uses the planner's `path_key` fold, so the two never disagree about a
    // case-only sibling.
    if !overwrite && taken_on_disk(target) {
        return Err(format!("could not write file: {name} already exists"));
    }

    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    // The leading dot keeps a stray temp invisible to scan.rs, which skips
    // hidden entries inside folders.
    let temp = parent.join(format!(".hic-{}-{seq}.part", std::process::id()));

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|err| format!("could not write file: {err}"))?;
    let mut cleanup = TempCleanup::new(temp.clone());

    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(|err| format!("could not write file: {err}"))?;
    drop(file);

    // Overwrite means replace; otherwise publish with a no-clobber link so a
    // destination created during the write window survives.
    if overwrite {
        std::fs::rename(&temp, target).map_err(|err| format!("could not write file: {err}"))?;
    } else {
        publish_no_clobber(&temp, target, &name)?;
    }
    cleanup.disarm();

    Ok(())
}

fn resize(image: DynamicImage, max_dimension: Option<u32>) -> DynamicImage {
    let Some(max) = max_dimension else {
        return image;
    };
    let longest = image.width().max(image.height());
    if longest <= max {
        return image;
    }
    image.resize(max, max, image::imageops::FilterType::Lanczos3)
}

fn encode(
    image: DynamicImage,
    settings: &ConvertSettings,
    metadata: KeptMetadata,
) -> Result<Vec<u8>, String> {
    let mut buf: Vec<u8> = Vec::new();
    match settings.format {
        OutputFormat::Png => {
            // libheif happily hands back 10/12-bit pixels, and a 16-bit PNG is
            // twice the size for detail no screen will show. PNG output is
            // always 8-bit; grayscale stays grayscale to keep it small.
            let image = to_eight_bit(image);
            let mut encoder = PngEncoder::new(&mut buf);
            attach_metadata(&mut encoder, metadata)?;
            encoder
                .write_image(
                    image.as_bytes(),
                    image.width(),
                    image.height(),
                    image.color().into(),
                )
                .map_err(|e| format!("PNG encode failed: {e}"))?;
        }
        OutputFormat::Jpeg => {
            let rgb = flatten_to_rgb(&image);
            let mut encoder = JpegEncoder::new_with_quality(&mut buf, settings.quality.jpeg());
            attach_metadata(&mut encoder, metadata)?;
            encoder
                .write_image(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .map_err(|e| format!("JPEG encode failed: {e}"))?;
        }
        OutputFormat::Heic => {
            // HEIC has no alpha channel, so transparent pixels are composited
            // onto white before the seam sees them — same pixels as before. The
            // seam has no metadata input, so the policy's HEIC side drops it.
            let rgb = DynamicImage::ImageRgb8(flatten_to_rgb(&image));
            buf = crate::heic::encode(
                &rgb,
                settings.quality.heic(),
                settings.quality.heic_preset(),
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(buf)
}

/// Attach the kept EXIF block and ICC profile to an encoder.
///
/// Each setter is called only when the source carried that component, so a
/// metadata-free source attaches nothing. Both `image` setters are infallible
/// for the JPEG and PNG encoders, but a setter error is still an encode
/// failure here — metadata is never silently dropped.
///
/// The metadata is consumed rather than borrowed: `set_icc_profile` takes the
/// `Vec` by value, so moving it here avoids the extra profile-sized clone the
/// old `&KeptMetadata` path paid on every conversion.
fn attach_metadata<E: ImageEncoder>(encoder: &mut E, metadata: KeptMetadata) -> Result<(), String> {
    if let Some(exif) = metadata.exif {
        encoder
            .set_exif_metadata(exif)
            .map_err(|e| format!("could not attach image metadata: {e}"))?;
    }
    if let Some(icc) = metadata.icc {
        encoder
            .set_icc_profile(icc)
            .map_err(|e| format!("could not attach image metadata: {e}"))?;
    }
    Ok(())
}

fn to_eight_bit(image: DynamicImage) -> DynamicImage {
    use image::ColorType::*;
    match image.color() {
        L16 => DynamicImage::ImageLuma8(image.to_luma8()),
        La16 => DynamicImage::ImageLumaA8(image.to_luma_alpha8()),
        Rgb16 => DynamicImage::ImageRgb8(image.to_rgb8()),
        Rgba16 => DynamicImage::ImageRgba8(image.to_rgba8()),
        Rgb32F => DynamicImage::ImageRgb8(image.to_rgb8()),
        Rgba32F => DynamicImage::ImageRgba8(image.to_rgba8()),
        _ => image,
    }
}

/// Where an output lands, before collision handling.
fn base_target(item: &ConvertItem, settings: &ConvertSettings) -> PathBuf {
    let source = Path::new(&item.path);
    let extension = settings.format.extension();
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());

    let directory = match &settings.output_dir {
        Some(out) => {
            let mut dir = PathBuf::from(out);
            if let Some(root) = &item.root {
                if let Some(name) = Path::new(root).file_name() {
                    dir.push(name);
                }
            }
            if let Some(relative) = &item.relative {
                if let Some(parent) = Path::new(relative).parent() {
                    if !parent.as_os_str().is_empty() {
                        dir.push(parent);
                    }
                }
            }
            dir
        }
        None => source
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    };

    directory.join(format!("{stem}.{extension}"))
}

/// Case-folded identity for a path: two paths that a case-insensitive
/// filesystem would treat as one directory entry share one key.
///
/// The whole path is folded, not just the file name, so a case-different
/// directory component collides too. Folding is Unicode **simple case folding**
/// via `char::to_lowercase` plus the complete `C`/`S` exception table from
/// Unicode 17.0.0 `CaseFolding.txt`: lowercase already produces the simple-fold
/// target for almost every character, and `simple_fold_exception` supplies the
/// rest. `Σ`, `σ`, and `ς` therefore all fold to `σ`, and the Cherokee capital
/// and lowercase blocks fold together, matching the identity NTFS and APFS use.
///
/// The over-fold here is limited to two cases: `to_string_lossy` decodes an
/// `OsStr` that is not valid UTF-8 with replacement characters, so distinct
/// non-UTF-8 names can merge; and `char::to_lowercase` may expand one scalar to
/// several (e.g. `İ` -> `i` + U+0307). Both can only cost an extra ` (n)`
/// suffix — under-folding is what would let two planned targets collide.
fn path_key(path: &Path) -> PathBuf {
    let lossy = path.as_os_str().to_string_lossy();
    let mut folded = String::with_capacity(lossy.len());
    for ch in lossy.chars() {
        // Lowercase first so a character's multi-character lowercase expansion
        // (U+0130 -> `i` + U+0307) is folded as a whole rather than by its
        // first scalar.
        for lower in ch.to_lowercase() {
            folded.push(simple_fold_exception(lower));
        }
    }
    PathBuf::from(folded)
}

/// The complete delta between `char::to_lowercase` and Unicode 17.0.0 simple
/// case folding: every `C`/`S` entry (`CaseFolding.txt`) whose source is a
/// lowercase fixed point and whose fold target differs from the source.
/// Entries that lowercase already performs are omitted, so applying this table
/// after `to_lowercase` yields the simple fold.
///
/// `F` (full) and `T` (Turkic) mappings are deliberately not applied. Pinned by
/// `simple_fold_table_entries_are_consistent`, which walks every row and range
/// and fails if a target stops matching its source under `path_key`.
const SIMPLE_FOLD_EXCEPTIONS: &[(u32, u32)] = &[
    (0x00B5, 0x03BC),  // MICRO SIGN -> GREEK SMALL LETTER MU
    (0x017F, 0x0073),  // LATIN SMALL LETTER LONG S -> s
    (0x0345, 0x03B9),  // COMBINING GREEK YPOGEGRAMMENI -> iota
    (0x03C2, 0x03C3),  // GREEK SMALL LETTER FINAL SIGMA -> sigma
    (0x03D0, 0x03B2),  // GREEK BETA SYMBOL -> beta
    (0x03D1, 0x03B8),  // GREEK THETA SYMBOL -> theta
    (0x03D5, 0x03C6),  // GREEK PHI SYMBOL -> phi
    (0x03D6, 0x03C0),  // GREEK PI SYMBOL -> pi
    (0x03F0, 0x03BA),  // GREEK KAPPA SYMBOL -> kappa
    (0x03F1, 0x03C1),  // GREEK RHO SYMBOL -> rho
    (0x03F5, 0x03B5),  // GREEK LUNATE EPSILON SYMBOL -> epsilon
    (0x1C80, 0x0432),  // CYRILLIC SMALL LETTER ROUNDED VE -> VE
    (0x1C81, 0x0434),  // CYRILLIC SMALL LETTER LONG-LEGGED DE -> DE
    (0x1C82, 0x043E),  // CYRILLIC SMALL LETTER NARROW O -> O
    (0x1C83, 0x0441),  // CYRILLIC SMALL LETTER WIDE ES -> ES
    (0x1C84, 0x0442),  // CYRILLIC SMALL LETTER TALL TE -> TE
    (0x1C85, 0x0442),  // CYRILLIC SMALL LETTER THREE-LEGGED TE -> TE
    (0x1C86, 0x044A),  // CYRILLIC SMALL LETTER TALL HARD SIGN -> HARD SIGN
    (0x1C87, 0x0463),  // CYRILLIC SMALL LETTER TALL YAT -> YAT
    (0x1C88, 0x0A64B), // CYRILLIC SMALL LETTER UNBLENDED UK -> MONOGRAPH UK
    (0x1E9B, 0x1E61),  // LATIN SMALL LETTER LONG S WITH DOT ABOVE -> S WITH DOT
    (0x1FBE, 0x03B9),  // GREEK PROSGEGRAMMENI -> iota
    (0x1FD3, 0x0390),  // GREEK SMALL LETTER IOTA WITH DIALYTIKA AND OXIA
    (0x1FE3, 0x03B0),  // GREEK SMALL LETTER UPSILON WITH DIALYTIKA AND OXIA
    (0xFB05, 0xFB06),  // LATIN SMALL LIGATURE LONG S T -> LATIN SMALL LIGATURE ST
];

/// Range-valued `C`/`S` entries, `(first source, last source, first target)`;
/// source `first + n` folds to `target + n`. The Cherokee supplement folds onto
/// the Cherokee capitals, and the small letters `13F8..13FD` fold onto
/// `13F0..13F5` (whose own lowercase is the small block).
const SIMPLE_FOLD_EXCEPTION_RANGES: &[(u32, u32, u32)] =
    &[(0x13F8, 0x13FD, 0x13F0), (0xAB70, 0xABBF, 0x13A0)];

/// The `C`/`S` simple-fold target for `ch` when `char::to_lowercase` already
/// returned `ch` but the simple fold is different. Every entry is non-ASCII, so
/// the common path costs one comparison.
fn simple_fold_exception(ch: char) -> char {
    let code = ch as u32;
    if code < 0x80 {
        return ch;
    }
    if let Some(&(_, target)) = SIMPLE_FOLD_EXCEPTIONS
        .iter()
        .find(|&&(source, _)| source == code)
    {
        // Every target is a valid scalar; `unwrap_or` keeps the fold total
        // even if a future edit breaks that.
        return char::from_u32(target).unwrap_or(ch);
    }
    for &(first, last, target) in SIMPLE_FOLD_EXCEPTION_RANGES {
        if (first..=last).contains(&code) {
            return char::from_u32(target + (code - first)).unwrap_or(ch);
        }
    }
    ch
}

/// True when `path` is already taken on disk under `path_key`'s fold.
///
/// On a case-insensitive filesystem `exists()` already matches a case-only
/// sibling. On a case-sensitive one it does not, so the parent is listed and
/// each leaf is compared by key — the same fold the planner reserves with,
/// which keeps planning and the write site from disagreeing.
fn taken_on_disk(path: &Path) -> bool {
    if path.exists() {
        return true;
    }
    // Compose the target from its parent and leaf, and key it the same way as
    // each directory entry below. A bare relative target (`foo.png`) and its
    // entry (`./foo.png`) then share one spelling instead of differing by `.`.
    let Some(leaf) = path.file_name() else {
        return false;
    };
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let key = path_key(&parent.join(leaf));
    match std::fs::read_dir(parent) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .any(|entry| path_key(&parent.join(entry.file_name())) == key),
        // No parent means no entry can be taken. Any other listing error is
        // also reported as "not taken": this probe only exists to pick a
        // friendlier error, and the no-clobber publish is the real gate, so
        // failing open here cannot destroy a file.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => false,
    }
}

/// Resolve a collision-free path for every item, in order, reserving names as
/// we go so parallel workers can never write the same file. A `None` means no
/// free name exists; the worker turns that into a per-file error.
///
/// `reserved` holds the `path_key` of every name planned so far, and `sources`
/// holds every queued item's source path, so a target is kept away from the
/// batch's other inputs as well as the current item's own — under one fold.
fn plan_targets(
    items: &[ConvertItem],
    settings: &ConvertSettings,
    sources: &SourceSet,
) -> Vec<Option<PathBuf>> {
    let mut reserved: HashSet<PathBuf> = HashSet::new();
    items
        .iter()
        .map(|item| {
            let candidate = base_target(item, settings);
            let chosen = unique_path(
                &candidate,
                sources,
                settings.overwrite,
                &reserved,
                MAX_COLLISION_SUFFIX,
            );
            if let Some(chosen) = &chosen {
                reserved.insert(path_key(chosen));
            }
            chosen
        })
        .collect()
}

/// Upper bound on numbered collision suffixes (`name (1)`, `name (2)`, ...).
const MAX_COLLISION_SUFFIX: u32 = 10_000;

fn unique_path(
    candidate: &Path,
    sources: &SourceSet,
    overwrite: bool,
    reserved: &HashSet<PathBuf>,
    max_suffix: u32,
) -> Option<PathBuf> {
    // A name is usable when no earlier item reserved its key, no queued item has
    // it as a source, and — with overwrite off — nothing is on disk under the
    // same fold.
    let available = |path: &Path| {
        if reserved.contains(&path_key(path)) || sources.contains(path) {
            return false;
        }
        overwrite || !taken_on_disk(path)
    };

    if available(candidate) {
        return Some(candidate.to_path_buf());
    }

    let parent = candidate.parent().unwrap_or_else(|| Path::new("."));
    let stem = candidate
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let extension = candidate
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    // Inclusive upper bound: `max_suffix` itself is a usable name. There is no
    // fallback past the loop, so a queued source can never come back as a target.
    for n in 1..=max_suffix {
        let name = if extension.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{extension}")
        };
        let path = parent.join(name);
        if available(&path) {
            return Some(path);
        }
    }
    None
}

/// Rejects a `relative` that would escape the output folder when pushed onto
/// it. `PathBuf::push` with an absolute path replaces the whole path, and `..`
/// components walk out of the folder, so neither is trusted at the write site.
fn validate_relative(relative: &str) -> Result<(), String> {
    let path = Path::new(relative);
    let escapes = path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::RootDir | Component::Prefix(_) | Component::ParentDir
            )
        });
    if escapes {
        return Err(format!(
            "invalid output path: \"{relative}\" leaves the output folder"
        ));
    }
    Ok(())
}

/// Every source path in one batch, held as `path_key` values. The planner checks
/// candidates against this set and the write-site guard checks targets against
/// it, so no output can land on *any* queued file — not just on its own source.
///
/// Matching keeps the semantics the old single-pair `same_path` check had:
/// case-folded path equality, then case-folded canonicalized equality, so a
/// path spelled through `./`, a symlinked parent, or a different case is caught
/// the same way. The canonical form is computed once per source when the set is
/// built rather than once per candidate-suffix comparison, which is what keeps a
/// thousand-item batch linear.
struct SourceSet {
    /// Sources exactly as the queue spells them, case-folded.
    raw: HashSet<PathBuf>,
    /// Sources that resolved on disk, canonicalized and case-folded. A source
    /// that cannot be canonicalized (missing, unreadable) is still matched by
    /// `raw`.
    canonical: HashSet<PathBuf>,
}

impl SourceSet {
    fn new(items: &[ConvertItem]) -> Self {
        Self::from_paths(items.iter().map(|item| PathBuf::from(&item.path)))
    }

    fn from_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut raw = HashSet::new();
        let mut canonical = HashSet::new();
        for path in paths {
            if let Ok(resolved) = path.canonicalize() {
                canonical.insert(path_key(&resolved));
            }
            raw.insert(path_key(&path));
        }
        Self { raw, canonical }
    }

    /// True when `candidate` is any queued source. The raw set is checked first;
    /// a candidate that misses it only pays for a canonicalization when it exists
    /// (a path that is not on disk cannot be a source file, so it cannot resolve
    /// to one).
    fn contains(&self, candidate: &Path) -> bool {
        if self.raw.contains(&path_key(candidate)) {
            return true;
        }
        if !candidate.exists() {
            return false;
        }
        match candidate.canonicalize() {
            Ok(resolved) => self.canonical.contains(&path_key(&resolved)),
            Err(_) => false,
        }
    }
}

fn file_size(path: &str) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Test-only phase counters for the scale measurement driver (feature 06 §4).
/// Each item contributes one elapsed span to prepare (validate + decode +
/// resize + encode), gate wait (`wait_for`), and commit (parent dirs + atomic
/// write + rename). The statics and the `Instant` calls live behind
/// `#[cfg(test)]`, so the shipped binary contains neither.
#[cfg(test)]
pub(crate) mod metrics {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::time::Duration;

    /// Validate + decode + resize + encode, summed over every prepared item.
    pub static PREPARE_NANOS: AtomicU64 = AtomicU64::new(0);
    /// Time blocked in `CommitGate::wait_for`, summed over every item.
    pub static GATE_NANOS: AtomicU64 = AtomicU64::new(0);
    /// Parent dirs + atomic write + rename, summed over every committed item.
    pub static COMMIT_NANOS: AtomicU64 = AtomicU64::new(0);
    /// Items that reached the prepare phase.
    pub static ITEMS: AtomicUsize = AtomicUsize::new(0);

    /// One read of the four counters.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct Metrics {
        pub prepare_nanos: u64,
        pub gate_nanos: u64,
        pub commit_nanos: u64,
        pub items: usize,
    }

    /// Zeroes every counter. `convert_all` calls this at the start of a batch,
    /// so a run that is the only conversion in its process reads exact values.
    pub fn reset() {
        PREPARE_NANOS.store(0, Ordering::Relaxed);
        GATE_NANOS.store(0, Ordering::Relaxed);
        COMMIT_NANOS.store(0, Ordering::Relaxed);
        ITEMS.store(0, Ordering::Relaxed);
    }

    /// Reads the counters. The counters are process-global, so under parallel
    /// tests they include every batch in the process; the measurement driver
    /// runs alone and reads exact values.
    pub fn snapshot() -> Metrics {
        Metrics {
            prepare_nanos: PREPARE_NANOS.load(Ordering::Relaxed),
            gate_nanos: GATE_NANOS.load(Ordering::Relaxed),
            commit_nanos: COMMIT_NANOS.load(Ordering::Relaxed),
            items: ITEMS.load(Ordering::Relaxed),
        }
    }

    pub(super) fn add_prepare(elapsed: Duration) {
        PREPARE_NANOS.fetch_add(nanos(elapsed), Ordering::Relaxed);
    }

    pub(super) fn add_gate(elapsed: Duration) {
        GATE_NANOS.fetch_add(nanos(elapsed), Ordering::Relaxed);
    }

    pub(super) fn add_commit(elapsed: Duration) {
        COMMIT_NANOS.fetch_add(nanos(elapsed), Ordering::Relaxed);
    }

    pub(super) fn add_item() {
        ITEMS.fetch_add(1, Ordering::Relaxed);
    }

    /// Saturates instead of wrapping: a span over 584 years is not a real measurement.
    fn nanos(elapsed: Duration) -> u64 {
        u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn settings(
        format: OutputFormat,
        output_dir: Option<&str>,
        overwrite: bool,
    ) -> ConvertSettings {
        ConvertSettings {
            format,
            quality: crate::formats::Quality::Balanced,
            max_dimension: None,
            output_dir: output_dir.map(str::to_string),
            overwrite,
        }
    }

    /// Plans a batch the way `convert_all` does: the source set covers every
    /// item, so a target can never be any queued file.
    fn plan(items: &[ConvertItem], settings: &ConvertSettings) -> Vec<Option<PathBuf>> {
        let sources = SourceSet::new(items);
        plan_targets(items, settings, &sources)
    }

    /// Folds one scalar as a one-character path, so a table entry can be
    /// checked without typing the glyph.
    fn key_of(code: u32) -> PathBuf {
        let ch = char::from_u32(code).expect("valid scalar");
        path_key(Path::new(&ch.to_string()))
    }

    #[test]
    fn contain_panic_reports_cause_stage_and_path() {
        take_panic_log();

        let path = "/photos/trip/IMG_0001.HEIC";
        let () = contain_panic::<()>("prepare", path, || panic!("sentinel-cause"), || ());

        let lines = take_panic_log();
        assert_eq!(
            lines.len(),
            1,
            "exactly one line per contained panic: {lines:?}"
        );
        let line = &lines[0];
        assert!(line.contains("sentinel-cause"), "{line}");
        assert!(line.contains("prepare"), "{line}");
        assert!(line.contains(path), "{line}");
        assert!(
            line.contains("convert.rs:"),
            "the line must carry the boundary call site: {line}"
        );

        // Show the captured line once when run with --nocapture.
        println!("captured panic line: {line}");
    }

    #[test]
    fn contain_panic_reports_a_non_string_payload() {
        take_panic_log();

        let path = "/photos/trip/IMG_0002.HEIC";
        let () = contain_panic::<()>("commit", path, || std::panic::panic_any(42u8), || ());

        let lines = take_panic_log();
        assert_eq!(
            lines.len(),
            1,
            "exactly one line per contained panic: {lines:?}"
        );
        let line = &lines[0];
        assert!(line.contains("<non-string panic payload>"), "{line}");
        assert!(line.contains("commit"), "{line}");
        assert!(line.contains(path), "{line}");
    }

    #[test]
    fn contain_panic_keeps_the_user_facing_message() {
        take_panic_log();

        let item = ConvertItem {
            path: "/photos/trip/IMG_0003.HEIC".into(),
            root: None,
            relative: None,
        };

        // The fallback each boundary uses, driven through the real containment
        // path. The panic cause must never leak into the per-file error.
        let error = match contain_panic::<Result<Prepared, String>>(
            "prepare",
            &item.path,
            || panic!("prepare-sentinel"),
            || Err(PANIC_ERROR.to_string()),
        ) {
            Ok(_) => panic!("the prepare panic must be contained"),
            Err(err) => err,
        };
        assert_eq!(
            error, "internal error while converting this file",
            "the UI string is frozen"
        );

        let outcome = contain_panic(
            "commit",
            &item.path,
            || panic!("commit-sentinel"),
            || failed_outcome(&item, PANIC_ERROR),
        );
        assert_eq!(
            outcome.error.as_deref(),
            Some("internal error while converting this file"),
            "the UI string is frozen"
        );

        let lines = take_panic_log();
        assert_eq!(lines.len(), 2, "one line per boundary: {lines:?}");
        assert!(lines.iter().all(|line| !line.contains("internal error")));
    }

    #[test]
    fn mirrors_dropped_folder_structure() {
        let item = ConvertItem {
            path: "/photos/trip/day1/IMG_0001.HEIC".into(),
            root: Some("/photos/trip".into()),
            relative: Some("day1/IMG_0001.HEIC".into()),
        };
        let s = settings(OutputFormat::Jpeg, Some("/out"), false);
        let path = plan(&[item], &s);
        assert_eq!(
            path[0].clone().expect("planned target"),
            PathBuf::from("/out/trip/day1/IMG_0001.jpg")
        );
    }

    #[test]
    fn single_file_goes_straight_into_output_dir() {
        let item = ConvertItem {
            path: "/photos/IMG_0001.HEIC".into(),
            root: None,
            relative: None,
        };
        let s = settings(OutputFormat::Png, Some("/out"), false);
        let path = plan(&[item], &s);
        assert_eq!(
            path[0].clone().expect("planned target"),
            PathBuf::from("/out/IMG_0001.png")
        );
    }

    #[test]
    fn same_name_and_format_never_overwrites_the_source() {
        let item = ConvertItem {
            path: "/photos/IMG_0001.heic".into(),
            root: None,
            relative: None,
        };
        let s = settings(OutputFormat::Heic, None, true);
        let path = plan(&[item], &s);
        assert_eq!(
            path[0].clone().expect("planned target"),
            PathBuf::from("/photos/IMG_0001 (1).heic")
        );
    }

    #[test]
    fn duplicate_names_get_distinct_targets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = vec![
            ConvertItem {
                path: "/photos/one/trip/IMG_1.HEIC".into(),
                root: Some("/photos/one/trip".into()),
                relative: Some("IMG_1.HEIC".into()),
            },
            ConvertItem {
                path: "/photos/two/trip/IMG_1.HEIC".into(),
                root: Some("/photos/two/trip".into()),
                relative: Some("IMG_1.HEIC".into()),
            },
        ];
        let s = settings(OutputFormat::Jpeg, dir.path().to_str(), false);
        let targets = plan(&items, &s);
        assert_eq!(
            targets[0].clone().expect("planned target"),
            dir.path().join("trip/IMG_1.jpg")
        );
        assert_eq!(
            targets[1].clone().expect("planned target"),
            dir.path().join("trip/IMG_1 (1).jpg")
        );
    }

    #[test]
    fn path_key_folds_case_over_the_whole_path() {
        assert_eq!(
            path_key(Path::new("/Photos/Trip/A.PNG")),
            path_key(Path::new("/photos/trip/a.png")),
            "case-only differences anywhere in the path must share one key"
        );
        assert_ne!(
            path_key(Path::new("/photos/a.png")),
            path_key(Path::new("/photos/b.png")),
            "distinct names must keep distinct keys"
        );
    }

    /// C2: NTFS and other case-insensitive volumes treat all three sigmas as
    /// one name. Plain lowercase is not simple folding — it maps `Σ` to `σ`
    /// but leaves the final sigma `ς` alone — so this pins the C/S exception
    /// `03C2; C; 03C3` from Unicode `CaseFolding.txt`.
    #[test]
    fn path_key_folds_all_three_sigmas() {
        let capital = path_key(Path::new("/photos/Σ.png"));
        let small = path_key(Path::new("/photos/σ.png"));
        let final_small = path_key(Path::new("/photos/ς.png"));
        println!(
            "sigma fold: Σ.png -> {:?}, σ.png -> {:?}, ς.png -> {:?}",
            capital, small, final_small
        );
        assert_eq!(
            capital, small,
            "capital sigma and small sigma must share one key"
        );
        assert_eq!(
            small, final_small,
            "final sigma must fold to sigma, as CaseFolding.txt requires"
        );
        assert_eq!(
            capital,
            PathBuf::from("/photos/σ.png"),
            "the shared key must be the simple-fold target"
        );
    }

    /// The other C/S exceptions lowercase misses: micro sign, long s, and the
    /// Greek symbol variants must fold onto their canonical letters.
    #[test]
    fn path_key_folds_simple_case_exceptions() {
        assert_eq!(
            path_key(Path::new("/photos/µ.png")),
            path_key(Path::new("/photos/μ.png")),
            "MICRO SIGN must fold to GREEK SMALL LETTER MU (00B5; C; 03BC)"
        );
        assert_eq!(
            path_key(Path::new("/photos/ſ.png")),
            path_key(Path::new("/photos/s.png")),
            "LONG S must fold to s (017F; C; 0073)"
        );
        assert_eq!(
            path_key(Path::new("/photos/ϐ.png")),
            path_key(Path::new("/photos/β.png")),
            "GREEK BETA SYMBOL must fold to beta (03D0; C; 03B2)"
        );
    }

    /// Every row and range of the exception table must actually fold: a bad
    /// source or target fails here before any planner test can hide it. The
    /// count pins the Unicode 17.0.0 delta, so a silently dropped entry (or a
    /// spurious one) fails too.
    #[test]
    fn simple_fold_table_entries_are_consistent() {
        let mut checked = 0usize;
        let ranges = SIMPLE_FOLD_EXCEPTION_RANGES
            .iter()
            .flat_map(|&(first, last, target)| {
                (first..=last).map(move |source| (source, target + (source - first)))
            });
        for (source, target) in ranges.chain(SIMPLE_FOLD_EXCEPTIONS.iter().copied()) {
            let source_char = char::from_u32(source).expect("table source is a scalar");
            let target_char = char::from_u32(target).expect("table target is a scalar");
            assert_eq!(
                simple_fold_exception(source_char),
                target_char,
                "exception {source:#06X} -> {target:#06X} must map to its target"
            );
            assert_eq!(
                path_key(Path::new(&source_char.to_string())),
                path_key(Path::new(&target_char.to_string())),
                "exception {source:#06X} -> {target:#06X} must share one key"
            );
            checked += 1;
        }
        assert_eq!(
            checked, 111,
            "the table must hold the complete Unicode 17.0.0 C/S delta"
        );
        println!("simple-fold consistency: {checked} entries checked, 0 mismatches");
    }

    /// C2 on APFS: Cyrillic and Greek simple folds that lowercase alone misses.
    #[test]
    fn path_key_folds_cyrillic_and_greek_simple_folds() {
        // 1C80 CYRILLIC SMALL LETTER ROUNDED VE -> 0432 CYRILLIC SMALL LETTER VE
        assert_eq!(key_of(0x1C80), key_of(0x0432), "ᲀ must fold to в");
        // 1C88 CYRILLIC SMALL LETTER UNBLENDED UK -> A64B MONOGRAPH UK
        assert_eq!(key_of(0x1C88), key_of(0x0A64B), "ᲈ must fold to ꙋ");
        // 1FD3 IOTA WITH DIALYTIKA AND OXIA -> 0390; 1FE3 UPSILON -> 03B0
        assert_eq!(key_of(0x1FD3), key_of(0x0390), "ΐ must fold to ΐ");
        assert_eq!(key_of(0x1FE3), key_of(0x03B0), "ΰ must fold to ΰ");
        // FB05 LATIN SMALL LIGATURE LONG S T -> FB06 LATIN SMALL LIGATURE ST
        assert_eq!(key_of(0xFB05), key_of(0xFB06), "ﬅ must fold to ﬆ");
    }

    /// C2 on APFS (Unicode 9.0): the Cherokee capital block and its lowercase
    /// supplement are one name, and so are the small letters `13F8..13FD`.
    #[test]
    fn path_key_folds_both_cherokee_blocks() {
        for offset in 0..=0x4Fu32 {
            assert_eq!(
                key_of(0xAB70 + offset),
                key_of(0x13A0 + offset),
                "Cherokee small {:#06X} must fold to capital {:#06X}",
                0xAB70 + offset,
                0x13A0 + offset
            );
            // The capital folds back to the same key, so the relation is
            // symmetric in both directions.
            assert_eq!(
                key_of(0x13A0 + offset),
                key_of(0xAB70 + offset),
                "Cherokee capital {:#06X} must fold to small {:#06X}",
                0x13A0 + offset,
                0xAB70 + offset
            );
        }
        for offset in 0..=5u32 {
            assert_eq!(
                key_of(0x13F0 + offset),
                key_of(0x13F8 + offset),
                "Cherokee capital {:#06X} must fold to small {:#06X}",
                0x13F0 + offset,
                0x13F8 + offset
            );
        }
        println!(
            "cherokee fold: ꭰ (AB70) -> {:?}, Ꭰ (13A0) -> {:?}",
            key_of(0xAB70),
            key_of(0x13A0)
        );
        assert_eq!(key_of(0xAB70), key_of(0x13A0));
    }

    /// C2: case-only collisions used to plan the same on-disk entry, so the
    /// second write either replaced the first (overwrite on) or failed with a
    /// misleading "already exists" (overwrite off). The fold must separate them
    /// on every platform, which is why this is a unit test and not gated on a
    /// case-insensitive temp filesystem.
    #[test]
    fn case_only_collision_gets_distinct_planned_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = vec![
            ConvertItem {
                path: "/photos/one/trip/A.PNG".into(),
                root: Some("/photos/one/trip".into()),
                relative: Some("A.PNG".into()),
            },
            ConvertItem {
                path: "/photos/two/trip/a.png".into(),
                root: Some("/photos/two/trip".into()),
                relative: Some("a.png".into()),
            },
        ];
        let s = settings(OutputFormat::Png, dir.path().to_str(), false);
        let targets = plan(&items, &s);
        let first = targets[0].clone().expect("first target");
        let second = targets[1].clone().expect("second target");

        assert_eq!(first, dir.path().join("trip/A.png"));
        assert_eq!(
            second,
            dir.path().join("trip/a (1).png"),
            "the case-only sibling must step to the next suffix"
        );
        assert_ne!(
            path_key(&first),
            path_key(&second),
            "two planned targets must never share a folded key"
        );
    }

    /// C2: the same collision through the last non-ASCII gap. NTFS sees
    /// `Σ.png` and `ς.png` as one entry, so the planner must keep both targets
    /// distinct rather than let the second publish fail (or replace the first).
    #[test]
    fn sigma_only_collision_gets_distinct_planned_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = vec![
            ConvertItem {
                path: "/photos/one/trip/Σ.png".into(),
                root: Some("/photos/one/trip".into()),
                relative: Some("Σ.png".into()),
            },
            ConvertItem {
                path: "/photos/two/trip/ς.png".into(),
                root: Some("/photos/two/trip".into()),
                relative: Some("ς.png".into()),
            },
        ];
        let s = settings(OutputFormat::Png, dir.path().to_str(), false);
        let targets = plan(&items, &s);
        let first = targets[0].clone().expect("first target");
        let second = targets[1].clone().expect("second target");

        assert_eq!(first, dir.path().join("trip/Σ.png"));
        assert_eq!(
            second,
            dir.path().join("trip/ς (1).png"),
            "the sigma-only sibling must step to the next suffix"
        );
        assert_ne!(
            path_key(&first),
            path_key(&second),
            "two planned targets must never share a folded key"
        );
    }

    /// C2 regression: the fold is only collision identity. A name that does not
    /// collide keeps exactly the spelling its source gave it.
    #[test]
    fn case_folding_leaves_non_colliding_names_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = vec![
            ConvertItem {
                path: "/photos/Alpha.PNG".into(),
                root: None,
                relative: None,
            },
            ConvertItem {
                path: "/photos/Beta.PNG".into(),
                root: None,
                relative: None,
            },
        ];
        let s = settings(OutputFormat::Jpeg, dir.path().to_str(), false);
        let targets = plan(&items, &s);
        assert_eq!(targets[0].clone(), Some(dir.path().join("Alpha.jpg")));
        assert_eq!(targets[1].clone(), Some(dir.path().join("Beta.jpg")));
    }

    #[test]
    fn write_site_guard_sees_a_case_only_sibling() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("Taken.PNG"), b"taken").expect("seed the sibling");

        assert!(
            taken_on_disk(&dir.path().join("taken.png")),
            "the write-site guard must use the same fold as the planner"
        );
        assert!(
            !taken_on_disk(&dir.path().join("free.png")),
            "an unrelated name must stay free"
        );
    }

    /// The planning-time half of the same fold: an existing case-only sibling
    /// makes the candidate name taken, so the next suffix is chosen. On a
    /// case-sensitive filesystem this is the accepted over-fold.
    #[test]
    fn existing_case_only_sibling_takes_the_next_suffix() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("Taken.PNG"), b"existing").expect("seed the sibling");
        let item = ConvertItem {
            path: "/photos/Taken.PNG".into(),
            root: None,
            relative: None,
        };
        let s = settings(OutputFormat::Png, dir.path().to_str(), false);
        let targets = plan(&[item], &s);
        assert_eq!(targets[0].clone(), Some(dir.path().join("Taken (1).png")));
    }

    #[test]
    fn clamps_absurd_max_dimension() {
        let mut s = settings(OutputFormat::Jpeg, None, false);
        s.max_dimension = Some(0);
        assert_eq!(s.sanitized().max_dimension, None);
        let mut s = settings(OutputFormat::Jpeg, None, false);
        s.max_dimension = Some(4096);
        assert_eq!(s.sanitized().max_dimension, Some(4096));
    }

    fn sample_png(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        image.save(&path).expect("write sample png");
        path
    }

    fn sample_jpeg(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        });
        image.save(&path).expect("write sample jpeg");
        path
    }

    #[test]
    fn converts_png_to_heic_and_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = sample_png(dir.path(), "sample.png", 320, 240);
        let out = dir.path().join("out");

        let item = ConvertItem {
            path: source.to_string_lossy().into_owned(),
            root: None,
            relative: None,
        };

        for format in [OutputFormat::Heic, OutputFormat::Jpeg, OutputFormat::Png] {
            let mut s = settings(format, Some(out.to_str().unwrap()), false);
            s.quality = crate::formats::Quality::High;
            let target = plan(std::slice::from_ref(&item), &s);
            let target = target[0].clone().expect("planned target");
            let sources = SourceSet::new(std::slice::from_ref(&item));
            let outcome = commit(&item, &s, &target, &sources, prepare(&item, &s));
            assert_eq!(outcome.error, None, "format {format:?}");
            let written = PathBuf::from(outcome.output_path.expect("output path"));
            assert!(written.exists());

            // The result must decode back at the right size and format.
            let kind = InputKind::from_path(&written).expect("known output format");
            let (width, height) = decode::dimensions(&written, kind).expect("read back dims");
            assert_eq!((width, height), (320, 240));
            assert_eq!(written.extension().unwrap(), format.extension());
        }
    }

    #[test]
    fn png_output_is_always_eight_bit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = dir.path().join("deep.png");
        let deep = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_fn(320, 240, |x, y| {
            image::Rgb([(x * 200) as u16, (y * 200) as u16, 4000])
        });
        image::DynamicImage::ImageRgb16(deep)
            .save(&source)
            .expect("write 16-bit png");

        let item = ConvertItem {
            path: source.to_string_lossy().into_owned(),
            root: None,
            relative: None,
        };
        let s = settings(OutputFormat::Png, dir.path().to_str(), false);
        let target = plan(std::slice::from_ref(&item), &s);
        let target = target[0].clone().expect("planned target");
        let sources = SourceSet::new(std::slice::from_ref(&item));
        let outcome = commit(&item, &s, &target, &sources, prepare(&item, &s));
        assert_eq!(outcome.error, None);
        let written = PathBuf::from(outcome.output_path.expect("output path"));
        let decoded = image::open(&written).expect("decode png");
        assert!(matches!(
            decoded.color(),
            image::ColorType::Rgb8
                | image::ColorType::Rgba8
                | image::ColorType::L8
                | image::ColorType::La8
        ));
    }

    #[test]
    fn resize_caps_the_longest_edge() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = sample_png(dir.path(), "big.png", 800, 400);
        let item = ConvertItem {
            path: source.to_string_lossy().into_owned(),
            root: None,
            relative: None,
        };
        let mut s = settings(
            OutputFormat::Jpeg,
            Some(dir.path().to_str().unwrap()),
            false,
        );
        s.max_dimension = Some(200);

        let target = plan(std::slice::from_ref(&item), &s);
        let target = target[0].clone().expect("planned target");
        let sources = SourceSet::new(std::slice::from_ref(&item));
        let outcome = commit(&item, &s, &target, &sources, prepare(&item, &s));
        assert_eq!(outcome.error, None);
        assert_eq!((outcome.width, outcome.height), (Some(200), Some(100)));
    }

    #[test]
    fn commit_gate_releases_items_in_queue_order() {
        let gate = Arc::new(CommitGate::new(Arc::new(AtomicBool::new(false))));
        let written = Arc::new(Mutex::new(Vec::new()));

        let mut handles = Vec::new();
        for index in [2usize, 1, 0] {
            let gate = Arc::clone(&gate);
            let written = Arc::clone(&written);
            handles.push(std::thread::spawn(move || {
                assert_eq!(gate.wait_for(index), Turn::Write);
                written
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(index);
                gate.advance(index);
            }));
        }
        for handle in handles {
            handle.join().expect("gate worker thread");
        }

        let order = written.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(*order, vec![0, 1, 2]);
    }

    #[test]
    fn commit_gate_seals_on_cancel_and_refuses_later_items() {
        let cancel = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(CommitGate::new(Arc::clone(&cancel)));

        // Index 0 is next in line and has not advanced, so index 1 blocks.
        let waiter = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || gate.wait_for(1))
        };

        // Let the waiter block on the gate, then cancel from this thread.
        std::thread::sleep(Duration::from_millis(10));
        cancel.store(true, Ordering::Relaxed);

        assert_eq!(waiter.join().expect("gate waiter thread"), Turn::Sealed);
        assert_eq!(gate.wait_for(1), Turn::Sealed);
        assert_eq!(gate.wait_for(0), Turn::Sealed);

        // A late advance changes nothing once the batch is sealed.
        gate.advance(0);
        assert_eq!(gate.lock().next, 0);
        assert_eq!(gate.wait_for(0), Turn::Sealed);
    }

    #[test]
    fn commit_gate_advances_past_a_failed_item() {
        let gate = CommitGate::new(Arc::new(AtomicBool::new(false)));

        // Index 0 failed during prepare, so it writes nothing; it still takes
        // its turn at the gate and advances. The drop guard is what advances it.
        assert_eq!(gate.wait_for(0), Turn::Write);
        drop(AdvanceOnDrop::new(&gate, 0));

        assert_eq!(gate.wait_for(1), Turn::Write);
    }

    /// Names of the temp files a failed write might have left in `dir`. Any
    /// entry starting with `.hic-` and ending in `.part` is ours.
    fn partial_files(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("read temp dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".hic-") && name.ends_with(".part"))
            .collect()
    }

    #[test]
    fn atomic_write_never_leaves_a_temp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A directory at the target name makes the failure happen at the
        // rename, after the temp file exists — the case the drop guard covers.
        let target = dir.path().join("occupied.png");
        std::fs::create_dir(&target).expect("occupy the target name");

        let err = write_atomic(&target, b"payload", true).expect_err("rename onto a directory");
        assert!(
            err.contains("could not write file"),
            "the error must read like a write failure, got {err:?}"
        );

        assert!(
            target.is_dir(),
            "the occupying directory must survive the failed write"
        );
        assert!(
            partial_files(dir.path()).is_empty(),
            "a failed write must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    #[test]
    fn atomic_write_refuses_an_existing_target_when_overwrite_is_off() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("existing.png");
        std::fs::write(&target, b"original bytes").expect("seed the target");

        let err = write_atomic(&target, b"replacement", false).expect_err("existing target");

        assert!(
            err.contains("existing.png") && err.contains("already exists"),
            "the error must name the target and say it exists, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"original bytes",
            "overwrite off must leave the existing file byte-identical"
        );
        assert!(
            partial_files(dir.path()).is_empty(),
            "a refused write must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    /// Large enough that the writer is still busy writing when the temp file
    /// is observed, so it has not reached the publish step yet.
    const RACE_PAYLOAD: usize = 64 * 1024 * 1024;

    #[test]
    fn atomic_write_does_not_clobber_a_file_created_during_the_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("raced.png");
        let payload = vec![0xABu8; RACE_PAYLOAD];

        let writer = {
            let target = target.clone();
            std::thread::spawn(move || write_atomic(&target, &payload, false))
        };

        // Poll for the temp file to exist. `write_atomic` creates it only
        // after its `taken_on_disk` pre-check has passed, so its presence
        // means the target was still absent at the check and the publish is
        // still ahead — creating the target now lands in the race window
        // deterministically instead of depending on a sleep. Existence is the
        // signal rather than partial size because Windows does not expose an
        // open file's intermediate size through directory metadata; the
        // 64 MB payload keeps the writer busy while the target is created.
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if !partial_files(dir.path()).is_empty() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the writer finished before its temp file could be observed"
            );
            std::thread::yield_now();
        }

        std::fs::write(&target, b"sentinel bytes").expect("create the target mid-write");

        let err = writer
            .join()
            .expect("writer thread")
            .expect_err("a target created mid-write must not be replaced");

        assert!(
            err.contains("raced.png") && err.contains("already exists"),
            "the error must name the target and say it exists, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"sentinel bytes",
            "the file created during the write must survive byte-identical"
        );
        assert!(
            partial_files(dir.path()).is_empty(),
            "a failed publish must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    #[test]
    fn atomic_write_race_has_exactly_one_winner() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("race.png");
        let first = vec![b'A'; 4 * 1024 * 1024];
        let second = vec![b'B'; 4 * 1024 * 1024];

        let writer = |bytes: Vec<u8>| {
            let target = target.clone();
            std::thread::spawn(move || write_atomic(&target, &bytes, false))
        };
        let first_writer = writer(first.clone());
        let second_writer = writer(second.clone());

        let first_result = first_writer.join().expect("first writer thread");
        let second_result = second_writer.join().expect("second writer thread");

        let winners = [first_result.is_ok(), second_result.is_ok()]
            .into_iter()
            .filter(|won| *won)
            .count();
        assert_eq!(
            winners, 1,
            "exactly one writer must publish, got {first_result:?} and {second_result:?}"
        );

        let survivor = std::fs::read(&target).expect("read survivor");
        if first_result.is_ok() {
            assert_eq!(
                survivor, first,
                "the survivor must be the winning writer's bytes"
            );
        } else {
            assert_eq!(
                survivor, second,
                "the survivor must be the winning writer's bytes"
            );
        }
        assert!(
            partial_files(dir.path()).is_empty(),
            "the losing writer must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    #[test]
    fn atomic_write_replaces_the_target_when_overwrite_is_on() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("replaceable.png");
        std::fs::write(&target, b"old bytes").expect("seed the target");

        write_atomic(&target, b"new bytes", true).expect("overwrite the target");

        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"new bytes",
            "overwrite on must replace the file's contents"
        );
        assert!(
            partial_files(dir.path()).is_empty(),
            "a successful write must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    #[test]
    fn lacks_hard_links_accepts_unsupported_and_permission_denied() {
        for kind in [
            std::io::ErrorKind::Unsupported,
            std::io::ErrorKind::PermissionDenied,
        ] {
            let err = std::io::Error::new(kind, "no hard links here");
            assert!(
                lacks_hard_links(&err),
                "{kind:?} must select the check-then-rename fallback"
            );
        }
    }

    #[test]
    fn lacks_hard_links_rejects_already_exists() {
        let err = std::io::Error::new(std::io::ErrorKind::AlreadyExists, "a sibling owns the name");
        assert!(
            !lacks_hard_links(&err),
            "AlreadyExists is the no-clobber refusal, not a link-less volume"
        );
    }

    #[cfg(windows)]
    #[test]
    fn lacks_hard_links_accepts_exfat_error() {
        let err = std::io::Error::from_raw_os_error(1);
        assert!(
            !matches!(
                err.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
            ),
            "raw error 1 must stay uncategorized so only the raw-code clause catches it"
        );
        assert!(
            lacks_hard_links(&err),
            "ERROR_INVALID_FUNCTION means the volume has no hard links"
        );
    }

    #[test]
    fn publish_fallback_refuses_an_existing_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("taken.png");
        std::fs::write(&target, b"original bytes").expect("seed the target");
        let temp = dir.path().join(".hic-0-0.part");
        std::fs::write(&temp, b"replacement").expect("seed the temp");

        let err = publish_fallback(&temp, &target, "taken.png").expect_err("existing target");

        assert!(
            err.contains("taken.png") && err.contains("already exists"),
            "the error must name the target and say it exists, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"original bytes",
            "the existing file must survive byte-identical"
        );
    }

    #[test]
    fn publish_fallback_refuses_a_case_only_sibling() {
        let dir = tempfile::tempdir().expect("tempdir");
        let existing = dir.path().join("Taken.PNG");
        std::fs::write(&existing, b"original bytes").expect("seed the sibling");
        let target = dir.path().join("taken.png");
        let temp = dir.path().join(".hic-0-0.part");
        std::fs::write(&temp, b"replacement").expect("seed the temp");

        let err = publish_fallback(&temp, &target, "taken.png").expect_err("case-only sibling");

        assert!(
            err.contains("already exists"),
            "the case-only sibling must be refused, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&existing).expect("read the sibling"),
            b"original bytes",
            "the case-only sibling must survive byte-identical"
        );
    }

    #[test]
    fn publish_fallback_publishes_a_free_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let temp = dir.path().join(".hic-0-0.part");
        let target = dir.path().join("free.png");
        std::fs::write(&temp, b"payload").expect("seed the temp");

        publish_fallback(&temp, &target, "free.png").expect("publish a free target");

        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"payload",
            "the free target must receive the payload"
        );
        assert!(
            !temp.exists(),
            "the temp name must be gone after the rename"
        );
    }

    #[test]
    fn a_published_file_is_not_a_failure_when_the_temp_cannot_be_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let temp = dir.path().join(".hic-0-0.part");
        let target = dir.path().join("published.png");
        let payload = b"complete payload".repeat(1024);
        std::fs::write(&temp, &payload).expect("seed the temp");

        let result = publish_via_link(
            &temp,
            &target,
            "published.png",
            |from, to| std::fs::hard_link(from, to),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "the indexer holds the temp file",
                ))
            },
        );

        assert!(
            result.is_ok(),
            "a published file must not be failed by temp cleanup, got {result:?}"
        );
        assert_eq!(
            std::fs::read(&target).expect("read target"),
            payload,
            "the published target must hold the complete payload"
        );
        assert!(
            temp.exists(),
            "the hidden temp must remain when the unlink is refused"
        );
        std::fs::remove_file(&temp).expect("clean up the temp");
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_test_volume_supports_hard_links() {
        let dir = tempfile::tempdir().expect("tempdir");
        let temp = dir.path().join("link-source.bin");
        let target = dir.path().join("link-target.bin");
        std::fs::write(&temp, b"probe").expect("seed the link source");

        std::fs::hard_link(&temp, &target).expect(
            "the Windows test volume must be NTFS so the atomic suite exercises the link path",
        );

        assert_eq!(
            std::fs::read(&target).expect("read the link target"),
            b"probe",
            "the hard link must share the source's bytes"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_case_only_target_is_already_taken_at_the_link_site() {
        let dir = tempfile::tempdir().expect("tempdir");
        let existing = dir.path().join("Taken.PNG");
        std::fs::write(&existing, b"original bytes").expect("seed the taken name");
        let temp = dir.path().join("case-source.bin");
        std::fs::write(&temp, b"replacement").expect("seed the link source");

        let err = std::fs::hard_link(&temp, dir.path().join("taken.png"))
            .expect_err("a case-only sibling must collide at the link site");

        assert_eq!(
            err.kind(),
            std::io::ErrorKind::AlreadyExists,
            "NTFS must refuse the case-only name with AlreadyExists, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&existing).expect("read the taken name"),
            b"original bytes",
            "the seeded file must keep its bytes"
        );
    }

    #[test]
    fn output_relative_rejects_escaping_paths() {
        for escaping in ["../x.png", "a/../../x.png", "/absolute/x.png"] {
            let err = validate_relative(escaping).expect_err("escaping relative");
            assert_eq!(
                err,
                format!("invalid output path: \"{escaping}\" leaves the output folder"),
                "{escaping} must be rejected with the escape message"
            );
        }

        for accepted in ["day1/x.png", "x.png"] {
            assert!(
                validate_relative(accepted).is_ok(),
                "{accepted} stays inside the output folder and must be accepted"
            );
        }
    }

    #[test]
    fn unique_path_gives_up_instead_of_returning_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = dir.path().join("x.png");
        std::fs::write(&source, b"source bytes").expect("seed the source");

        // The candidate is the source itself (same name and format), and every
        // numbered name up to and including `max_suffix` is taken: two on disk,
        // one already reserved by the planner.
        std::fs::write(dir.path().join("x (1).png"), b"taken").expect("seed x (1).png");
        std::fs::write(dir.path().join("x (3).png"), b"taken").expect("seed x (3).png");
        let mut reserved = HashSet::new();
        reserved.insert(path_key(&dir.path().join("x (2).png")));
        let sources = SourceSet::from_paths([source.clone()]);

        assert_eq!(
            unique_path(&source, &sources, false, &reserved, 3),
            None,
            "every name up to max_suffix is taken, so planning must give up instead of falling back to the source"
        );

        // `x (4).png` is free, but only a larger budget may reach it: proof the
        // bound was exhausted rather than some name outside the loop.
        assert_eq!(
            unique_path(&source, &sources, false, &reserved, 4),
            Some(dir.path().join("x (4).png"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn source_set_matches_a_symlinked_spelling_of_a_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("real")).expect("create real folder");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("link"))
            .expect("symlink the real folder");
        let source = sample_png(&dir.path().join("real"), "a.png", 8, 8);
        let sources = SourceSet::from_paths([source.clone()]);

        assert!(
            sources.contains(&source),
            "the source's own path must match"
        );
        assert!(
            sources.contains(&dir.path().join("link/a.png")),
            "a path through a symlinked parent must resolve to the source and match"
        );
        assert!(
            sources.contains(&dir.path().join("real/./a.png")),
            "the same file spelled with `./` must match"
        );
        assert!(
            !sources.contains(&dir.path().join("real/b.png")),
            "an unrelated existing file is not a source"
        );
        assert!(
            !sources.contains(&dir.path().join("real/missing.png")),
            "a path that is not on disk cannot be a source file"
        );
    }

    #[test]
    fn commit_refuses_to_write_over_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = sample_png(dir.path(), "x.png", 32, 24);
        let before = std::fs::read(&source).expect("read the source");

        let item = ConvertItem {
            path: source.to_string_lossy().into_owned(),
            root: None,
            relative: None,
        };
        // Overwrite is on and the target is the source itself: the planner can
        // no longer produce this, but the write site must still refuse it.
        let s = settings(OutputFormat::Png, dir.path().to_str(), true);
        let sources = SourceSet::new(std::slice::from_ref(&item));
        let outcome = commit(&item, &s, &source, &sources, prepare(&item, &s));

        assert_eq!(
            outcome.error.as_deref(),
            Some("refusing to overwrite the source image")
        );
        assert_eq!(outcome.output_path, None);
        assert_eq!(
            std::fs::read(&source).expect("read the source"),
            before,
            "a refused commit must leave the source byte-identical"
        );
    }

    /// The original counterexample: with overwrite on and outputs next to the
    /// originals, `a.jpg` -> `a.png` is the other queued item's source. Planning
    /// must step over it instead of handing the worker a target that destroys
    /// `a.png` before its own item ever runs.
    #[test]
    fn a_target_that_is_another_items_source_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let jpeg = sample_jpeg(dir.path(), "a.jpg", 32, 24);
        let png = sample_png(dir.path(), "a.png", 32, 24);
        let png_before = std::fs::read(&png).expect("read the png source");

        let items = vec![
            ConvertItem {
                path: jpeg.to_string_lossy().into_owned(),
                root: None,
                relative: None,
            },
            ConvertItem {
                path: png.to_string_lossy().into_owned(),
                root: None,
                relative: None,
            },
        ];
        let s = settings(OutputFormat::Png, None, true);

        let targets = plan(&items, &s);
        assert_eq!(
            targets[0].clone(),
            Some(dir.path().join("a (1).png")),
            "the first target would be the second item's source, so it must skip to the next name"
        );
        assert_eq!(
            targets[1].clone(),
            Some(dir.path().join("a (2).png")),
            "the second item still avoids its own source and the reserved first target"
        );

        let outcome = convert_all(&items, &s, Arc::new(AtomicBool::new(false)), |_| {});

        assert_eq!(
            std::fs::read(&png).expect("read the png source"),
            png_before,
            "another item's source must survive the batch byte for byte"
        );

        assert!(!outcome.cancelled);
        assert_eq!(outcome.results.len(), 2);
        for (result, target) in outcome.results.iter().zip(&targets) {
            let target = target.clone().expect("planned target");
            assert_eq!(result.error, None, "{} must convert", result.path);
            assert_eq!(
                result.output_path,
                Some(target.to_string_lossy().into_owned()),
                "{} must write the target planning picked",
                result.path
            );
            assert!(
                target.exists(),
                "{} must exist after the batch",
                target.display()
            );
        }

        // The folder holds the two sources plus exactly the two planned outputs;
        // no `.part` file survives either.
        let mut pngs: Vec<String> = std::fs::read_dir(dir.path())
            .expect("read the folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".png"))
            .collect();
        pngs.sort();
        assert_eq!(pngs, vec!["a (1).png", "a (2).png", "a.png"]);
        assert!(
            partial_files(dir.path()).is_empty(),
            "a successful batch must leave no temp file, found {:?}",
            partial_files(dir.path())
        );
    }

    /// The write-site half of the same defect: even handed a target that is
    /// another item's source, `commit` must refuse it and touch nothing.
    #[test]
    fn commit_refuses_a_target_that_is_another_items_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let jpeg = sample_jpeg(dir.path(), "b.jpg", 32, 24);
        let png = sample_png(dir.path(), "b.png", 32, 24);
        let before = std::fs::read(&png).expect("read the png source");

        let items = vec![
            ConvertItem {
                path: jpeg.to_string_lossy().into_owned(),
                root: None,
                relative: None,
            },
            ConvertItem {
                path: png.to_string_lossy().into_owned(),
                root: None,
                relative: None,
            },
        ];
        let s = settings(OutputFormat::Png, None, true);
        let sources = SourceSet::new(&items);

        let outcome = commit(&items[0], &s, &png, &sources, prepare(&items[0], &s));

        assert_eq!(
            outcome.error.as_deref(),
            Some("refusing to overwrite the source image")
        );
        assert_eq!(outcome.output_path, None);
        assert_eq!(
            std::fs::read(&png).expect("read the png source"),
            before,
            "a refused commit must leave another item's source byte-identical"
        );
    }

    /// Feature 06 §4: a three-item batch must move all three phase counters and
    /// count its items. The counters are process-global, so the assertions stop
    /// at what holds while other tests convert in parallel: non-zero totals and
    /// at least this batch's items.
    #[test]
    fn metrics_record_each_phase() {
        let dir = tempfile::tempdir().expect("tempdir");
        let out = dir.path().join("out");
        let items: Vec<ConvertItem> = (0..3)
            .map(|index| {
                let source = sample_png(dir.path(), &format!("metric-{index}.png"), 320, 240);
                ConvertItem {
                    path: source.to_string_lossy().into_owned(),
                    root: None,
                    relative: None,
                }
            })
            .collect();
        let s = settings(
            OutputFormat::Jpeg,
            Some(out.to_str().expect("utf-8 out")),
            false,
        );

        metrics::reset();
        let outcome = convert_all(&items, &s, Arc::new(AtomicBool::new(false)), |_| {});
        assert_eq!(outcome.results.len(), 3);
        for result in &outcome.results {
            assert_eq!(result.error, None, "{} must convert", result.path);
        }
        let measured = metrics::snapshot();

        assert!(
            measured.items >= 3,
            "three items converted, the counter saw {}",
            measured.items
        );
        assert!(
            measured.prepare_nanos > 0,
            "prepare must record decode + encode time, saw {} ns",
            measured.prepare_nanos
        );
        assert!(
            measured.gate_nanos > 0,
            "the gate must record blocked time, saw {} ns",
            measured.gate_nanos
        );
        assert!(
            measured.commit_nanos > 0,
            "commit must record write time, saw {} ns",
            measured.commit_nanos
        );
    }

    // ── Metadata attachment (feature 02, Task 4) ───────────────────────────

    /// The committed CC0 Display P3 profile every metadata test compares
    /// against.
    const ICC_ASSET: &str = "icc/sP3-display-p3.icc";

    fn icc_asset() -> Vec<u8> {
        let path = crate::fixture_corpus::fixture_path(ICC_ASSET);
        std::fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
    }

    fn metadata_settings(
        format: OutputFormat,
        quality: crate::formats::Quality,
    ) -> ConvertSettings {
        ConvertSettings {
            format,
            quality,
            max_dimension: None,
            output_dir: None,
            overwrite: false,
        }
    }

    /// Parse the EXIF a container carries, or `None` when it has none.
    fn container_exif(bytes: &[u8]) -> Option<exif::Exif> {
        exif::Reader::new()
            .read_from_container(&mut Cursor::new(bytes))
            .ok()
    }

    /// The profile an encoded image carries, read through the same decoder the
    /// app uses. This reassembles JPEG APP2 chunks and decompresses PNG `iCCP`.
    fn profile_of(bytes: &[u8]) -> Option<Vec<u8>> {
        use image::ImageDecoder;
        let mut decoder = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .expect("guess the encoded format")
            .into_decoder()
            .expect("open a decoder for the encoded bytes");
        decoder.icc_profile().ok().flatten()
    }

    fn exif_tags(exif: &exif::Exif) -> Vec<exif::Tag> {
        let mut tags: Vec<exif::Tag> = exif.fields().map(|field| field.tag).collect();
        tags.sort_by_key(|tag| tag.number());
        tags
    }

    fn ascii_of(exif: &exif::Exif, tag: exif::Tag) -> Option<Vec<u8>> {
        match &exif.get_field(tag, exif::In::PRIMARY)?.value {
            exif::Value::Ascii(strings) if strings.len() == 1 => Some(strings[0].clone()),
            _ => None,
        }
    }

    fn assert_ascii(exif: &exif::Exif, tag: exif::Tag, expected: &str) {
        assert_eq!(
            ascii_of(exif, tag).as_deref(),
            Some(expected.as_bytes()),
            "{tag:?} must read back as {expected:?}"
        );
    }

    /// Exactly the chunk types and payloads of a PNG, in file order. Bounds are
    /// asserted, so a truncated output fails here instead of silently skipping
    /// the chunk a test is looking for.
    fn png_chunks(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            "the output must start with the PNG signature"
        );
        let mut chunks = Vec::new();
        let mut offset = 8usize;
        while offset + 8 <= bytes.len() {
            let length = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
            let kind = std::str::from_utf8(&bytes[offset + 4..offset + 8])
                .expect("a chunk type is ASCII")
                .to_string();
            let data_start = offset + 8;
            let data_end = data_start
                .checked_add(length)
                .expect("chunk length overflow");
            assert!(
                data_end + 4 <= bytes.len(),
                "chunk {kind} runs past the end of the file"
            );
            chunks.push((kind, bytes[data_start..data_end].to_vec()));
            offset = data_end + 4;
        }
        chunks
    }

    fn assert_no_exif(bytes: &[u8], what: &str) {
        if let Some(exif) = container_exif(bytes) {
            let tags = exif_tags(&exif);
            assert!(tags.is_empty(), "{what} must carry no EXIF, found {tags:?}");
        }
    }

    fn corner_pixels(image: &image::DynamicImage) -> [image::Rgba<u8>; 4] {
        let rgba = image.to_rgba8();
        let (width, height) = (rgba.width(), rgba.height());
        [
            *rgba.get_pixel(0, 0),
            *rgba.get_pixel(width - 1, 0),
            *rgba.get_pixel(0, height - 1),
            *rgba.get_pixel(width - 1, height - 1),
        ]
    }

    #[test]
    fn jpeg_output_carries_the_date_and_profile() {
        let path = crate::fixture_corpus::fixture_path("metadata.jpg");
        let settings = metadata_settings(OutputFormat::Jpeg, crate::formats::Quality::High);
        let (bytes, width, height) = encode_bytes(&path, &settings).expect("metadata.jpg encodes");
        assert_eq!((width, height), (40, 30));

        let exif = container_exif(&bytes).expect("the JPEG output carries an APP1 Exif block");
        assert_eq!(
            exif_tags(&exif),
            vec![exif::Tag::DateTimeOriginal, exif::Tag::OffsetTimeOriginal],
            "only the capture date and its own offset may reach the JPEG output"
        );
        assert_ascii(&exif, exif::Tag::DateTimeOriginal, "2024:03:15 14:30:45");
        assert_ascii(&exif, exif::Tag::OffsetTimeOriginal, "-05:00");

        let asset = icc_asset();
        assert_eq!(asset.len(), 480, "the committed sP3 profile is 480 bytes");
        let profile = profile_of(&bytes).expect("the JPEG output carries an APP2 ICC profile");
        assert_eq!(
            profile, asset,
            "APP2 ICC_PROFILE must be the source profile byte for byte"
        );
    }

    #[test]
    fn png_output_carries_the_date_in_exif_and_the_profile_in_iccp() {
        let path = crate::fixture_corpus::fixture_path("metadata.jpg");
        let settings = metadata_settings(OutputFormat::Png, crate::formats::Quality::High);
        let (bytes, _, _) = encode_bytes(&path, &settings).expect("metadata.jpg encodes");

        let chunks = png_chunks(&bytes);
        let exif_chunks: Vec<&Vec<u8>> = chunks
            .iter()
            .filter(|(kind, _)| kind == "eXIf")
            .map(|(_, data)| data)
            .collect();
        assert_eq!(
            exif_chunks.len(),
            1,
            "the PNG output must carry exactly one eXIf chunk"
        );
        let exif = exif::Reader::new()
            .read_raw(exif_chunks[0].clone())
            .expect("the eXIf chunk holds a TIFF block that parses");
        assert_eq!(
            exif_tags(&exif),
            vec![exif::Tag::DateTimeOriginal, exif::Tag::OffsetTimeOriginal],
            "the eXIf chunk is exactly the kept date and offset"
        );
        assert_ascii(&exif, exif::Tag::DateTimeOriginal, "2024:03:15 14:30:45");
        assert_ascii(&exif, exif::Tag::OffsetTimeOriginal, "-05:00");

        let iccp_chunks = chunks.iter().filter(|(kind, _)| kind == "iCCP").count();
        assert_eq!(iccp_chunks, 1, "the PNG output must carry one iCCP chunk");
        let asset = icc_asset();
        let profile = profile_of(&bytes).expect("the PNG output carries an iCCP profile");
        assert_eq!(
            profile, asset,
            "the decoded iCCP payload must be the source profile byte for byte"
        );
    }

    #[test]
    fn heic_output_carries_no_metadata() {
        let source = crate::fixture_corpus::fixture_path("metadata.heic");
        assert!(
            crate::heic::color_profile(&source).is_some(),
            "the HEIC source must really carry a colr/prof profile, or this test proves nothing"
        );

        let settings = metadata_settings(OutputFormat::Heic, crate::formats::Quality::High);
        let (bytes, _, _) = encode_bytes(&source, &settings).expect("metadata.heic encodes");

        let dir = tempfile::tempdir().expect("tempdir");
        let written = dir.path().join("out.heic");
        std::fs::write(&written, &bytes).expect("write the HEIC output");
        assert_eq!(
            crate::heic::color_profile(&written),
            None,
            "HEIC output must carry no colr/prof profile"
        );
        assert!(
            !bytes.windows(8).any(|window| window == b"colrprof"),
            "the HEIC output bytes must contain no colr/prof box"
        );
        assert!(
            !bytes.windows(4).any(|window| window == b"Exif"),
            "the HEIC output bytes must contain no Exif item"
        );
        if let Some(exif) = container_exif(&bytes) {
            assert_eq!(
                exif.fields().count(),
                0,
                "HEIC output must carry no EXIF fields"
            );
        }
    }

    #[test]
    fn metadata_does_not_move_a_single_pixel() {
        let path = crate::fixture_corpus::fixture_path("metadata.jpg");
        let source = decode::load(&path, InputKind::Jpeg).expect("decode the metadata source");

        let png_settings = metadata_settings(OutputFormat::Png, crate::formats::Quality::High);
        let (png, _, _) = encode_bytes(&path, &png_settings).expect("PNG encode");
        let png_out = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .expect("decode the PNG output");
        assert_eq!(
            png_out.to_rgb8().into_raw(),
            source.to_rgb8().into_raw(),
            "attaching metadata must not move a single PNG pixel"
        );

        let jpeg_settings = metadata_settings(OutputFormat::Jpeg, crate::formats::Quality::High);
        let (jpeg, _, _) = encode_bytes(&path, &jpeg_settings).expect("JPEG encode");
        let jpeg_out = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)
            .expect("decode the JPEG output");
        let tolerance = crate::fixture_corpus::EXPECTED_CORNER_TOLERANCE;
        for (index, (expected, actual)) in corner_pixels(&source)
            .iter()
            .zip(corner_pixels(&jpeg_out).iter())
            .enumerate()
        {
            for channel in 0..3 {
                let moved = (expected[channel] as i16 - actual[channel] as i16).unsigned_abs();
                assert!(
                    moved <= tolerance as u16,
                    "JPEG corner {index} channel {channel} moved {moved} > {tolerance}: {expected:?} -> {actual:?}"
                );
            }
        }
    }

    #[test]
    fn a_source_without_metadata_produces_no_metadata() {
        let path = crate::fixture_corpus::fixture_path("photo.png");
        for format in [OutputFormat::Png, OutputFormat::Jpeg] {
            let settings = metadata_settings(format, crate::formats::Quality::High);
            let (bytes, _, _) = encode_bytes(&path, &settings).expect("photo.png encodes");
            let what = format!("{format:?} output of a metadata-free source");
            assert_no_exif(&bytes, &what);
            assert_eq!(profile_of(&bytes), None, "{what} must carry no ICC profile");
        }
    }

    #[test]
    fn metadata_adds_at_most_a_kilobyte_to_a_small_output() {
        let path = crate::fixture_corpus::fixture_path("metadata.jpg");
        let settings = metadata_settings(OutputFormat::Jpeg, crate::formats::Quality::High);
        let image = decode::load(&path, InputKind::Jpeg).expect("decode the metadata source");
        let kept = crate::metadata::extract(&path, InputKind::Jpeg);
        assert!(kept.exif.is_some(), "the source carries a kept date");
        assert!(kept.icc.is_some(), "the source carries a kept profile");
        let exif_len = kept.exif.as_ref().map_or(0, Vec::len);
        let icc_len = kept.icc.as_ref().map_or(0, Vec::len);

        let with = encode(image.clone(), &settings, kept).expect("encode with metadata");
        let without = encode(image, &settings, crate::metadata::KeptMetadata::default())
            .expect("encode without metadata");
        let delta = with.len() as i64 - without.len() as i64;
        println!(
            "metadata overhead on metadata.jpg at JPEG High: {delta} bytes (with {} / without {}); kept EXIF block {exif_len} bytes, ICC {icc_len} bytes",
            with.len(),
            without.len(),
        );
        assert!(delta >= 0, "metadata cannot shrink the output: {delta}");
        assert!(
            delta <= 1024,
            "metadata must add at most 1 KiB, added {delta} bytes"
        );
    }
}
