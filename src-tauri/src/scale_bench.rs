//! Measured scale behavior: the bars, the verdict math, the machine fingerprint,
//! the peak-memory sampler, and the deterministic 1,000-slot batch for the
//! 200/1,000-image benchmark.
//!
//! Test-only: `lib.rs` declares this module under `#[cfg(test)]`, so none of it
//! reaches the shipped binary. Later tasks in this feature add the eviction
//! helpers and the ignored measurement driver here. This is the one file in the
//! crate where `unsafe` is permitted, and every block carries a safety comment.

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::formats::{ConvertSettings, OutputFormat, Quality};

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};

#[cfg(target_os = "linux")]
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, AtomicU64};
#[cfg(target_os = "linux")]
use std::thread::JoinHandle;

/// Scan is allowed 15% of the matching conversion bar: 9 s of the 200-image
/// run's 60 s and 45 s of the 1,000-image run's 300 s.
pub const SCAN_SHARE: f64 = 0.15;

/// The reference machine's 200-image wall-clock bar.
pub const BAR_200: Duration = Duration::from_secs(60);
/// The reference machine's 1,000-image wall-clock bar.
pub const BAR_1000: Duration = Duration::from_secs(300);
/// Peak resident set the 1,000-image run must stay under.
pub const MEM_BAR: u64 = 1024 * 1024 * 1024;
/// Readiness (scan plus one thumbnail per file) for 1,000 files.
pub const READINESS_BAR: Duration = Duration::from_secs(45);
/// The list prefix the app asks for when the queue opens (§6b), and the only
/// readiness measurement this driver takes.
pub const READINESS_SCREENFUL: usize = 40;
/// Readiness bar for the [`READINESS_SCREENFUL`]-file phase. The reference
/// release run measured 4.6 s for those 40 thumbnails (2026-11-24 evidence), so
/// 8 s is about 1.7× the measurement: enough headroom that a cold cache or a
/// busy disk does not flake the run, while a 2× regression still fails. It is
/// deliberately not `READINESS_BAR` scaled by 40/1,000 (1.8 s), because the
/// per-run fixed cost dominates at this size and that scaled bar would fail a
/// correct run. The bar belongs to the release profile the evidence uses; a
/// debug-profile smoke run is not evidence either way.
pub const SCREENFUL_BAR: Duration = Duration::from_secs(8);
/// Click -> "Cancelling..." acknowledgement (recorded, not asserted here).
pub const ACK_BAR: Duration = Duration::from_secs(2);

/// The machine the bars were derived from.
pub const REFERENCE_MODEL: &str = "Intel(R) Core(TM) Ultra 7 268V";
/// The reference machine's logical CPU count.
pub const REFERENCE_CORES: usize = 8;

/// Bumped when the batch recipe changes, so a stale `recipe.json` is rebuilt.
pub const SCALE_RECIPE_VERSION: &str = "1";

/// Points the benchmark at a specific root; otherwise the cache directory is
/// used.
pub const SCALE_DIR_ENV: &str = "HIC_SCALE_DIR";
/// Set to `1` to accept a tmpfs root. A tmpfs number is never the bar.
pub const SCALE_ALLOW_TMPFS_ENV: &str = "HIC_SCALE_ALLOW_TMPFS";
/// Slot count for a run; unset means [`RECIPE_SLOTS`]. `40` exercises every
/// phase of the §3 protocol in a fraction of a full run's time.
pub const SCALE_TOTAL_ENV: &str = "HIC_SCALE_TOTAL";
/// Set to `1` to turn printed `FAIL` verdict lines into a panic.
pub const SCALE_ENFORCE_ENV: &str = "HIC_SCALE_ENFORCE";
/// Set to `1` to leave the `out-*/` folders behind after a run.
pub const SCALE_KEEP_ENV: &str = "HIC_SCALE_KEEP";

/// The only directory leaf name the harness will create or clean under. A root
/// passed through `HIC_SCALE_DIR` is a user-supplied path, so the name is the
/// first, cheapest proof that the harness claimed it.
pub const SCALE_ROOT_NAME: &str = "hic-scale";
/// Ownership marker written into a root on first creation. Anything destructive
/// (`batch/`, `batch-200/`, `out-*`) requires it, so a foreign directory that
/// happens to share one of those names is never removed.
pub const SCALE_SENTINEL: &str = ".hic-scale-root";

/// §1 decision 6: a sampled resident share above this labels the run
/// `warm-partial`; a successful eviction is never assumed to have left 0%.
pub const COLD_SHARE: f64 = 0.05;

/// §2's staff batch size, and the prefix the 200-image run converts.
pub const RECIPE_SLOTS: usize = 1000;
pub const RECIPE_SLOTS_200: usize = 200;

/// Something measured against one of the bars above.
pub trait BarValue: Copy {
    /// True when the measurement is inside the bar (the bar itself passes).
    fn within(self, bar: Self) -> bool;
    /// How the value reads in a verdict line.
    fn render(self) -> String;
}

impl BarValue for Duration {
    fn within(self, bar: Self) -> bool {
        self <= bar
    }

    fn render(self) -> String {
        let seconds = self.as_secs_f64();
        if (seconds - seconds.round()).abs() < 0.05 {
            format!("{seconds:.0} s")
        } else {
            format!("{seconds:.1} s")
        }
    }
}

impl BarValue for u64 {
    fn within(self, bar: Self) -> bool {
        self <= bar
    }

    fn render(self) -> String {
        const MIB: f64 = 1024.0 * 1024.0;
        format!("{:.1} MiB", self as f64 / MIB)
    }
}

/// Compares one measurement to its bar. The caller prefixes the returned line
/// with `PASS` or `FAIL`, so the two halves of a verdict never drift apart.
pub fn bar_verdict<V: BarValue>(value: V, bar: V) -> (bool, String) {
    let passed = value.within(bar);
    (passed, format!("{} ≤ {}", value.render(), bar.render()))
}

/// [`bar_verdict`] with the phase name attached, for the driver's verdict block.
pub fn bar_verdict_labelled<V: BarValue>(label: &str, value: V, bar: V) -> (bool, String) {
    let (passed, line) = bar_verdict(value, bar);
    (passed, format!("{label} {line}"))
}

/// The readiness bar for a phase that measured exactly `files` files, so a
/// verdict can never quote a bar for a different count than the one measured.
/// `None` means no bar exists for that count and the caller must not invent one.
pub fn bar_for(files: usize) -> Option<Duration> {
    match files {
        READINESS_SCREENFUL => Some(SCREENFUL_BAR),
        RECIPE_SLOTS => Some(READINESS_BAR),
        _ => None,
    }
}

/// One printed `PASS`/`FAIL` line: the rendered measurement and bar, plus
/// whether the value was inside the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// True when the measurement was inside its bar.
    pub passed: bool,
    /// The line, printed behind `PASS` or `FAIL`.
    pub line: String,
}

/// The facts about a run that decide whether its numbers can be "the bar" at
/// all. Counts and the machine are not verdicts about the product; they are
/// preconditions for treating any verdict as evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunShape {
    /// Files the batch was built with (`HIC_SCALE_TOTAL`, else the recipe).
    pub files: usize,
    /// True when the scale root is tmpfs/ramfs.
    pub tmpfs: bool,
    /// Who ran the benchmark.
    pub fingerprint: MachineFingerprint,
}

/// The enforce gate behind `HIC_SCALE_ENFORCE=1`: a run is only evidence when it
/// measured the full recipe on a real filesystem on the reference machine, and
/// no verdict is over its bar. The three shape conditions and the over-bar
/// check are reported independently, so a run that is wrong in several ways
/// names every one of them. Pure, so the failure conditions are unit-tested
/// without a measurement.
pub fn enforce(run: RunShape, verdicts: &[Verdict]) -> Result<(), String> {
    let mut failures = Vec::new();
    if run.files != RECIPE_SLOTS {
        failures.push(format!(
            "run shape: {} files measured but the enforceable recipe is {}; a reduced or \
             extended run is never the bar",
            run.files, RECIPE_SLOTS
        ));
    }
    if run.tmpfs {
        failures.push(
            "run shape: the scale root is tmpfs, so these wall clocks are not the real-disk bar"
                .to_string(),
        );
    }
    if !run.fingerprint.is_reference() {
        failures.push(format!(
            "run shape: {} is not the reference machine, so these numbers are not the bar",
            run.fingerprint.describe()
        ));
    }
    let over_bar: Vec<&str> = verdicts
        .iter()
        .filter(|verdict| !verdict.passed)
        .map(|verdict| verdict.line.as_str())
        .collect();
    if !over_bar.is_empty() {
        failures.push(format!(
            "{} verdict line(s) over their bar: {over_bar:#?}",
            over_bar.len()
        ));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The scan's time budget for a run of `total_run` images, from [`SCAN_SHARE`].
/// The recipe has two totals; anything up to 200 uses the 200-image bar.
pub fn scan_budget(total_run: usize) -> Duration {
    let bar = if total_run <= 200 { BAR_200 } else { BAR_1000 };
    // Round to the nanosecond the same way `Duration::mul_f64` does, so the
    // 60 s and 300 s bars land on exactly 9 s and 45 s.
    let nanos = (bar.as_nanos() as f64 * SCAN_SHARE).round() as u64;
    Duration::from_nanos(nanos)
}

/// Who ran the benchmark. Printed on every run so a non-reference number is
/// never presented as the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineFingerprint {
    pub cpu_model: String,
    pub cores: usize,
    pub mem_total_bytes: u64,
    pub filesystem: String,
}

impl MachineFingerprint {
    /// Reads `/proc/cpuinfo`, `nproc`, `/proc/meminfo`, and the filesystem type
    /// of `root` from `/proc/mounts`.
    #[allow(dead_code)] // Used by the measurement driver in Task 5.
    #[cfg(target_os = "linux")]
    pub fn read(root: &Path) -> Self {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let nproc = std::process::Command::new("nproc")
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();

        let mut fingerprint = Self::parse(&cpuinfo, &nproc, &meminfo).unwrap_or_else(|| Self {
            cpu_model: "unknown".into(),
            cores: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(0),
            mem_total_bytes: 0,
            filesystem: "unknown".into(),
        });
        fingerprint.filesystem = mount_filesystem(root).unwrap_or_else(|| "unknown".into());
        fingerprint
    }

    /// Non-Linux builds report nothing rather than inventing a fingerprint; the
    /// measurement driver itself only runs on Linux.
    #[allow(dead_code)] // Used by the measurement driver in Task 5.
    #[cfg(not(target_os = "linux"))]
    pub fn read(_root: &Path) -> Self {
        Self {
            cpu_model: "unsupported".into(),
            cores: 0,
            mem_total_bytes: 0,
            filesystem: "unsupported".into(),
        }
    }

    /// The pure parse behind [`MachineFingerprint::read`], over the three text
    /// inputs, so the unit test does not need a particular machine. The
    /// filesystem is filled in separately, from `/proc/mounts`.
    pub fn parse(cpuinfo: &str, nproc: &str, meminfo: &str) -> Option<Self> {
        let cpu_model = parse_cpu_model(cpuinfo)?;
        let cores = nproc.trim().parse::<usize>().ok().filter(|n| *n > 0)?;
        let mem_total_bytes = parse_mem_total(meminfo)?;
        Some(Self {
            cpu_model,
            cores,
            mem_total_bytes,
            filesystem: "unknown".into(),
        })
    }

    /// True only for the machine the bars were derived from.
    pub fn is_reference(&self) -> bool {
        const MARKER: &str = "Ultra 7 268V";
        self.cpu_model.contains(MARKER) && self.cores == REFERENCE_CORES
    }

    /// One line naming model, core count, RAM, filesystem, and whether this is
    /// the reference machine.
    pub fn describe(&self) -> String {
        let gib = self.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        format!(
            "{} | {} logical CPUs | {gib:.1} GiB RAM | {} | {}",
            self.cpu_model,
            self.cores,
            self.filesystem,
            if self.is_reference() {
                "reference machine"
            } else {
                "not the reference machine"
            }
        )
    }
}

/// First `model name` value in `/proc/cpuinfo`.
fn parse_cpu_model(cpuinfo: &str) -> Option<String> {
    cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() != "model name" {
            return None;
        }
        let model = value.trim();
        (!model.is_empty()).then(|| model.to_string())
    })
}

/// `MemTotal` from `/proc/meminfo`, in bytes (the file reports KiB).
fn parse_mem_total(meminfo: &str) -> Option<u64> {
    meminfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() != "MemTotal" {
            return None;
        }
        let kib = value.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kib * 1024)
    })
}

/// Filesystem type of `root`, from the longest mount point in `/proc/mounts`
/// that contains it. A longer sibling such as `/home2` must not match `/home`.
/// `root` must already be resolved — this is a textual match, so a symlink
/// would otherwise be credited with the filesystem of the directory holding it.
fn parse_filesystem(mounts: &str, root: &Path) -> Option<String> {
    let root = root.to_string_lossy();
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let _device = fields.next()?;
            let mount_point = unescape_mount(fields.next()?);
            let filesystem = fields.next()?;
            Some((mount_point, filesystem.to_string()))
        })
        .filter(|(mount_point, _)| {
            root == *mount_point
                || (root.starts_with(mount_point.as_str())
                    && (mount_point.ends_with('/')
                        || root.as_bytes().get(mount_point.len()) == Some(&b'/')))
        })
        .max_by_key(|(mount_point, _)| mount_point.len())
        .map(|(_, filesystem)| filesystem)
}

/// `/proc/mounts` octal-escapes spaces and friends (`\040` for a space).
fn unescape_mount(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = String::with_capacity(field.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes[index] == b'\\'
            && index + 3 < bytes.len()
            && bytes[index + 1..index + 4]
                .iter()
                .all(|byte| (b'0'..=b'7').contains(byte));
        if escaped {
            let value = (bytes[index + 1] - b'0') * 64
                + (bytes[index + 2] - b'0') * 8
                + (bytes[index + 3] - b'0');
            out.push(value as char);
            index += 4;
        } else {
            out.push(bytes[index] as char);
            index += 1;
        }
    }
    out
}

/// Where the benchmark's masters, batches, and outputs live. Tests build one
/// directly; the measurement driver calls [`ScalePaths::resolve`].
pub struct ScalePaths {
    pub root: PathBuf,
    /// tmpfs is refused by default: a tmpfs wall clock is not the disk number.
    pub allow_tmpfs: bool,
}

impl ScalePaths {
    /// Resolves the root as `HIC_SCALE_DIR` → `$XDG_CACHE_HOME/hic-scale` →
    /// `$HOME/.cache/hic-scale`, then refuses a root the run must not use: a
    /// relative one (`HIC_SCALE_DIR` must be absolute), one inside this
    /// checkout, or one on tmpfs without the explicit opt-in. Reading the
    /// environment lives here; tests construct the struct directly and set
    /// nothing.
    #[allow(dead_code)] // Called by the measurement driver in Task 5.
    pub fn resolve() -> Result<Self, String> {
        let root = match non_empty_var(SCALE_DIR_ENV) {
            Some(dir) => PathBuf::from(dir),
            None => {
                let cache = non_empty_var("XDG_CACHE_HOME")
                    .map(PathBuf::from)
                    .or_else(|| non_empty_var("HOME").map(|home| PathBuf::from(home).join(".cache")))
                    .ok_or_else(|| {
                        format!(
                            "{SCALE_DIR_ENV} is unset and there is no XDG_CACHE_HOME or HOME to derive a cache directory from"
                        )
                    })?;
                cache.join("hic-scale")
            }
        };
        let allow_tmpfs = non_empty_var(SCALE_ALLOW_TMPFS_ENV)
            .is_some_and(|value| value.to_string_lossy() == "1");
        let paths = Self { root, allow_tmpfs };
        paths.ensure_usable()?;
        Ok(paths)
    }

    /// The disk guard: generated batches live outside the checkout and, by
    /// default, on a real filesystem, so a number quoted from them is a
    /// real-disk number. The root must be absolute, because a relative path can
    /// only be judged against the process's working directory. An unreadable
    /// mount table cannot prove tmpfs, so the run proceeds and the fingerprint
    /// prints whatever filesystem it saw. Finally the leaf name must be
    /// [`SCALE_ROOT_NAME`], the harness's own directory name.
    ///
    /// This checks the root's shape only; [`Self::ensure_owned`] claims it.
    #[allow(dead_code)] // Called by `ensure_batch` and the driver.
    pub fn ensure_usable(&self) -> Result<(), String> {
        refuse_relative_root(&self.root)?;
        refuse_inside_repository(&self.root, &repository_root())?;
        if !self.allow_tmpfs {
            refuse_tmpfs(self.filesystem().as_deref())?;
        }
        refuse_foreign_leaf_name(&self.root)?;
        Ok(())
    }

    /// The ownership marker, `root/.hic-scale-root`.
    pub fn sentinel_path(&self) -> PathBuf {
        self.root.join(SCALE_SENTINEL)
    }

    /// Claims the root for this harness, or refuses it. The root must already
    /// have passed [`Self::ensure_usable`]; this call is the last gate before
    /// anything is created or deleted.
    ///
    /// * A root that already carries the sentinel is reused.
    /// * A root that does not exist yet is created together with the sentinel
    ///   (first creation).
    /// * An existing root without the sentinel is refused: the harness cannot
    ///   prove it is the scale root, so it must not adopt or clean it.
    pub fn ensure_owned(&self) -> Result<(), String> {
        refuse_foreign_leaf_name(&self.root)?;
        let sentinel = self.sentinel_path();
        if sentinel.is_file() {
            return Ok(());
        }
        if self.root.exists() {
            return Err(format!(
                "{} exists but has no {SCALE_SENTINEL} marker; refusing to create or remove \
                 batch/, batch-200/, or out-* in a directory this harness did not create \
                 (create {SCALE_SENTINEL} in it once if it really is the scale root)",
                self.root.display()
            ));
        }
        std::fs::create_dir_all(&self.root)
            .map_err(|err| format!("create {}: {err}", self.root.display()))?;
        std::fs::write(&sentinel, sentinel_contents())
            .map_err(|err| format!("write {}: {err}", sentinel.display()))?;
        Ok(())
    }

    /// The filesystem type covering the root, from `/proc/mounts`, judged on
    /// the resolved path (a symlink onto tmpfs is tmpfs).
    pub fn filesystem(&self) -> Option<String> {
        mount_filesystem(&self.root)
    }

    /// The synthesized 12 MP/8 MP sources the slots are copied from.
    pub fn masters_dir(&self) -> PathBuf {
        self.root.join("masters")
    }

    /// The 1,000-slot batch the main run converts.
    pub fn batch_dir(&self) -> PathBuf {
        self.root.join("batch")
    }

    /// The 200-slot prefix the short run converts.
    pub fn batch_200_dir(&self) -> PathBuf {
        self.root.join("batch-200")
    }

    /// The batch's recipe marker, `batch/recipe.json`.
    pub fn marker_path(&self) -> PathBuf {
        self.batch_dir().join("recipe.json")
    }
}

/// An empty or absent variable is the same as unset.
fn non_empty_var(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// Filesystem type of `root`, from `/proc/mounts` (longest mount-point match).
/// The path is resolved first: a symlink onto tmpfs must read as tmpfs, and a
/// root that does not exist yet must be judged by its real parent.
fn mount_filesystem(root: &Path) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/mounts").ok()?;
    parse_filesystem(&mounts, &resolve_existing_prefix(root))
}

/// The checkout the repository guard protects: the nearest ancestor of this
/// crate's manifest directory that holds a `.git` entry — a directory in a
/// normal clone, a file in a linked worktree. Anchoring on the manifest
/// directory alone would guard only `src-tauri/`, leaving the rest of the
/// checkout writable by a generated batch. A source tree with no `.git` above
/// it at all (a packaged tarball) falls back to the manifest directory subtree,
/// which is all the anchor such a tree can offer.
fn repository_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .find(|ancestor| ancestor.join(".git").exists())
        .unwrap_or(manifest)
        .to_path_buf()
}

/// `HIC_SCALE_DIR` must be absolute: a relative root can only be judged against
/// the process's working directory, so neither tmpfs nor repository
/// containment could be proven for it.
fn refuse_relative_root(root: &Path) -> Result<(), String> {
    if root.is_absolute() {
        Ok(())
    } else {
        Err(format!(
            "the scale root {} is relative; {SCALE_DIR_ENV} must be an absolute path",
            root.display()
        ))
    }
}

/// The root's leaf name proves which directory the harness may touch. A path
/// like `$HOME` or a project folder is refused even before the sentinel check,
/// so `HIC_SCALE_DIR` can never point the harness at someone's data directory.
fn refuse_foreign_leaf_name(root: &Path) -> Result<(), String> {
    let leaf = root.file_name().map(|name| name.to_string_lossy());
    match leaf.as_deref() {
        Some(SCALE_ROOT_NAME) => Ok(()),
        Some(other) => Err(format!(
            "the scale root {} ends in '{other}', not '{SCALE_ROOT_NAME}'; the harness only \
             creates and removes batch/, batch-200/, and out-* under a directory named \
             {SCALE_ROOT_NAME}",
            root.display()
        )),
        None => Err(format!(
            "the scale root {} has no directory name; it must end in {SCALE_ROOT_NAME}",
            root.display()
        )),
    }
}

/// What the sentinel says: enough for a person to recognise the marker and
/// know it is safe to delete alongside the generated trees.
fn sentinel_contents() -> String {
    format!(
        "hic-scale root: created by the scale benchmark in src-tauri/src/scale_bench.rs.\n\
         The harness removes batch/, batch-200/, and out-* here. Delete this marker\n\
         (and the generated trees) when the scale measurements are done.\n"
    )
}

/// Removes one `out-*` folder, refusing when its parent root has lost the
/// sentinel. The guard sits immediately before `remove_dir_all`, so no caller
/// can reach a recursive delete without proving ownership. It proves the
/// sentinel, not the leaf name; that is safe for driver-derived paths because
/// they are direct children of a root that already passed
/// [`refuse_foreign_leaf_name`] in `ensure_usable`.
pub fn remove_output(out: &Path) -> Result<(), String> {
    let root = out.parent().filter(|parent| !parent.as_os_str().is_empty());
    let root = root.ok_or_else(|| format!("{} has no parent scale root", out.display()))?;
    if !root.join(SCALE_SENTINEL).is_file() {
        return Err(format!(
            "refusing to remove {}: {} has no {SCALE_SENTINEL} marker",
            out.display(),
            root.display()
        ));
    }
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|err| format!("remove {}: {err}", out.display()))?;
    }
    Ok(())
}

/// The driver's end-of-run cleanup: remove each `out-*` folder in turn unless
/// the caller asked to keep them. One shared entry point, so the driver's
/// success path and the ownership guard in [`remove_output`] cannot drift.
pub fn cleanup_outputs(outs: &[&Path]) -> Result<(), String> {
    for out in outs {
        remove_output(out)?;
    }
    Ok(())
}

/// Clears one output folder before a phase, or creates it when missing. Same
/// ownership guard as [`remove_output`], checked before the delete and before
/// the recreate.
pub fn reset_output(out: &Path) -> Result<(), String> {
    remove_output(out)?;
    std::fs::create_dir_all(out).map_err(|err| format!("create {}: {err}", out.display()))
}

/// tmpfs and ramfs are refused unless the caller opted in: neither has the
/// disk behavior the bars were derived on.
fn refuse_tmpfs(filesystem: Option<&str>) -> Result<(), String> {
    match filesystem {
        Some(kind @ ("tmpfs" | "ramfs")) => Err(format!(
            "the scale root is on {kind}, whose wall clock is not the real-disk bar; \
             choose a real filesystem or set {SCALE_ALLOW_TMPFS_ENV}=1"
        )),
        _ => Ok(()),
    }
}

/// A generated batch inside the checkout would show up in `git status` and
/// could be committed, so any root at or below the checkout root is refused.
fn refuse_inside_repository(root: &Path, repository: &Path) -> Result<(), String> {
    if path_is_inside(repository, root) {
        Err(format!(
            "the scale root {} is inside the repository {}; generated batches live outside it",
            root.display(),
            repository.display()
        ))
    } else {
        Ok(())
    }
}

/// True when `child` is `parent` or below it, comparing resolved paths so a
/// symlink or a not-yet-created root cannot slip past the guard.
fn path_is_inside(parent: &Path, child: &Path) -> bool {
    let parent = parent
        .canonicalize()
        .unwrap_or_else(|_| parent.to_path_buf());
    let child = resolve_existing_prefix(child);
    child == parent || child.starts_with(&parent)
}

/// Canonicalizes the longest existing prefix of `path` and re-appends the rest,
/// so a root that does not exist yet is still judged against its real parent.
fn resolve_existing_prefix(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut remainder: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(canonical) = existing.canonicalize() {
            let mut resolved = canonical;
            for part in remainder.iter().rev() {
                resolved.push(part);
            }
            return resolved;
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                remainder.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

// ── Batch recipe and materialization (§2) ────────────────────────────────────

/// One line of §2's table: a master and how many of the 1,000 slots it fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecipeMaster {
    pub spec: MasterSpec,
    pub copies: usize,
}

/// §2's seven-master table, verbatim. Three masters (a, b, d) are 12.2 MP, so
/// 600 of the 1,000 slots are 12.2 MP; c adds 200 slots at 8.0 MP.
pub const SCALE_RECIPE: &[RecipeMaster] = &[
    RecipeMaster {
        spec: MasterSpec {
            name: "photo-a.heic",
            kind: MasterKind::Heic,
            width: 4032,
            height: 3024,
            content: MasterContent::Photo(Tint::COOL),
        },
        copies: 200,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "photo-b.heic",
            kind: MasterKind::Heic,
            width: 4032,
            height: 3024,
            content: MasterContent::Photo(Tint::WARM),
        },
        copies: 200,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "photo-c.heic",
            kind: MasterKind::Heic,
            width: 3264,
            height: 2448,
            content: MasterContent::Photo(Tint::NEUTRAL),
        },
        copies: 200,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "photo-d.jpg",
            kind: MasterKind::Jpeg,
            width: 4032,
            height: 3024,
            content: MasterContent::Photo(Tint::DAYLIGHT),
        },
        copies: 200,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "scan-e.jpg",
            kind: MasterKind::Jpeg,
            width: 2400,
            height: 3200,
            content: MasterContent::Scan,
        },
        copies: 100,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "shot-f.png",
            kind: MasterKind::Png,
            width: 2560,
            height: 1440,
            content: MasterContent::Screenshot { alpha: false },
        },
        copies: 60,
    },
    RecipeMaster {
        spec: MasterSpec {
            name: "shot-g.png",
            kind: MasterKind::Png,
            width: 1920,
            height: 1080,
            content: MasterContent::Screenshot { alpha: true },
        },
        copies: 40,
    },
];

/// Interleaving order for the three kinds in [`Recipe::slot_list`].
const RECIPE_KINDS: [MasterKind; 3] = [MasterKind::Heic, MasterKind::Jpeg, MasterKind::Png];

/// One named input in the batch: `img-0001.heic` and the master it copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// 1-based queue position; also the zero-padded part of `name`.
    pub number: usize,
    pub name: String,
    /// Zero-based index into [`SCALE_RECIPE`].
    pub master_index: usize,
}

impl Slot {
    /// The master this slot copies.
    pub fn master(&self) -> &'static RecipeMaster {
        &SCALE_RECIPE[self.master_index]
    }
}

/// The §2 table at a chosen slot count. [`Recipe::with_total`] with
/// [`RECIPE_SLOTS`] is the staff batch; a smaller total keeps the same mix
/// proportionally, with at least one slot per master so every master is
/// exercised by a short run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    total: usize,
    counts: Vec<usize>,
}

impl Recipe {
    pub fn with_total(total: usize) -> Self {
        Self {
            total,
            counts: allocate_counts(total),
        }
    }

    pub fn total(&self) -> usize {
        self.total
    }

    /// One count per [`SCALE_RECIPE`] line, in table order.
    pub fn counts(&self) -> &[usize] {
        &self.counts
    }

    pub fn masters(&self) -> &'static [RecipeMaster] {
        SCALE_RECIPE
    }

    /// The seven masters, in table order, with the dimensions the batch copies.
    pub fn shapes(&self) -> Vec<MasterShape> {
        SCALE_RECIPE
            .iter()
            .map(|master| MasterShape {
                name: master.spec.name.to_string(),
                kind: master.spec.kind.label().to_string(),
                width: master.spec.width,
                height: master.spec.height,
            })
            .collect()
    }

    /// The marker `batch/recipe.json` carries.
    pub fn marker(&self) -> BatchMarker {
        BatchMarker {
            version: SCALE_RECIPE_VERSION.to_string(),
            total: self.total,
            slots_in_200: self.total.min(RECIPE_SLOTS_200),
            masters: SCALE_RECIPE
                .iter()
                .zip(&self.counts)
                .map(|(master, &copies)| MarkerMaster {
                    name: master.spec.name.to_string(),
                    kind: master.spec.kind.label().to_string(),
                    width: master.spec.width,
                    height: master.spec.height,
                    copies,
                })
                .collect(),
        }
    }

    /// The receipt `masters/recipe.json` carries. It deliberately leaves the
    /// slot counts out: changing the run's total must not re-encode 12 MP
    /// masters, while any content change bumps [`SCALE_RECIPE_VERSION`].
    pub fn receipt(&self) -> MasterReceipt {
        MasterReceipt {
            version: SCALE_RECIPE_VERSION.to_string(),
            masters: self.shapes(),
        }
    }

    /// The queue: `img-0001..` with the kind mix interleaved rather than
    /// blocked. Kinds get smooth weighted round-robin (nginx's algorithm) on
    /// their slot totals; inside a kind the masters take a second, nested
    /// smooth round-robin on their own counts, so `photo-d` still fills twice
    /// as many slots as `scan-e`.
    pub fn slot_list(&self) -> Vec<Slot> {
        let mut kind_weights = [0i64; RECIPE_KINDS.len()];
        let mut kind_masters: [Vec<usize>; RECIPE_KINDS.len()] =
            [Vec::new(), Vec::new(), Vec::new()];
        for (index, master) in SCALE_RECIPE.iter().enumerate() {
            let kind = RECIPE_KINDS
                .iter()
                .position(|candidate| *candidate == master.spec.kind)
                .expect("every recipe kind is listed in RECIPE_KINDS");
            kind_weights[kind] += self.counts[index] as i64;
            if self.counts[index] > 0 {
                kind_masters[kind].push(index);
            }
        }
        let kind_total: i64 = kind_weights.iter().sum();

        let mut kind_current = [0i64; RECIPE_KINDS.len()];
        let mut master_current = vec![0i64; SCALE_RECIPE.len()];
        let mut slots = Vec::with_capacity(self.total);
        for number in 1..=self.total {
            for (kind, weight) in kind_weights.iter().enumerate() {
                kind_current[kind] += weight;
            }
            let mut picked = None;
            for (kind, weight) in kind_weights.iter().enumerate() {
                if *weight == 0 {
                    continue;
                }
                if picked.is_none_or(|best| kind_current[kind] > kind_current[best]) {
                    picked = Some(kind);
                }
            }
            let picked = picked.expect("a non-empty recipe has a kind with slots");
            kind_current[picked] -= kind_total;

            let masters = &kind_masters[picked];
            let master_total: i64 = masters.iter().map(|&index| self.counts[index] as i64).sum();
            let mut chosen = None;
            for &index in masters {
                master_current[index] += self.counts[index] as i64;
                if chosen.is_none_or(|best| master_current[index] > master_current[best]) {
                    chosen = Some(index);
                }
            }
            let master_index = chosen.expect("a kind with slots has a master with slots");
            master_current[master_index] -= master_total;

            slots.push(Slot {
                number,
                name: format!(
                    "img-{number:04}.{}",
                    SCALE_RECIPE[master_index].spec.kind.extension()
                ),
                master_index,
            });
        }
        slots
    }
}

/// Per-master slot counts for `total` slots. The staff total is the table
/// verbatim; any other total splits proportionally by largest remainder.
fn allocate_counts(total: usize) -> Vec<usize> {
    let weight_sum: usize = SCALE_RECIPE.iter().map(|master| master.copies).sum();
    assert!(weight_sum > 0, "the recipe needs a master");
    if total == weight_sum {
        return SCALE_RECIPE.iter().map(|master| master.copies).collect();
    }

    // Short runs keep one slot per master; a run shorter than the table cannot.
    let base = usize::from(total >= SCALE_RECIPE.len());
    let mut counts = vec![base; SCALE_RECIPE.len()];
    let remaining = total - base * SCALE_RECIPE.len();
    if remaining == 0 {
        return counts;
    }

    let mut handed_out = 0;
    let mut remainders: Vec<(usize, usize)> = Vec::with_capacity(SCALE_RECIPE.len());
    for (index, master) in SCALE_RECIPE.iter().enumerate() {
        let share = master.copies * remaining;
        let whole = share / weight_sum;
        counts[index] += whole;
        handed_out += whole;
        remainders.push((share % weight_sum, index));
    }
    // Largest remainder first; ties go to the earlier table line.
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, index) in remainders.into_iter().take(remaining - handed_out) {
        counts[index] += 1;
    }
    counts
}

/// A master's name, kind, and pixel size, as the two markers record them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasterShape {
    pub name: String,
    pub kind: String,
    pub width: u32,
    pub height: u32,
}

/// One table line plus its slot count, for `batch/recipe.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerMaster {
    pub name: String,
    pub kind: String,
    pub width: u32,
    pub height: u32,
    pub copies: usize,
}

/// `batch/recipe.json`: everything a reuse decision needs, and nothing that
/// requires reading an image. A marker that is absent, unparsable, or unequal
/// to the expected one forces a rebuild.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchMarker {
    pub version: String,
    pub total: usize,
    pub slots_in_200: usize,
    pub masters: Vec<MarkerMaster>,
}

/// `masters/recipe.json`: the recipe version and the seven masters' shapes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasterReceipt {
    pub version: String,
    pub masters: Vec<MasterShape>,
}

/// One input in a materialized batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchFile {
    pub path: PathBuf,
    /// Zero-based index into [`SCALE_RECIPE`].
    pub master_index: usize,
    /// 1-based queue position.
    pub number: usize,
}

impl BatchFile {
    pub fn kind(&self) -> MasterKind {
        SCALE_RECIPE[self.master_index].spec.kind
    }

    /// The master's file name, e.g. `photo-a.heic`.
    pub fn master(&self) -> &'static str {
        SCALE_RECIPE[self.master_index].spec.name
    }
}

/// A materialized batch: both directories, the queue in order, and the marker
/// the reuse decision was made from.
pub struct Batch {
    pub root: PathBuf,
    pub masters_dir: PathBuf,
    pub batch_dir: PathBuf,
    pub batch_200_dir: PathBuf,
    pub marker_path: PathBuf,
    pub marker: BatchMarker,
    /// `batch/`, in queue order.
    pub files: Vec<BatchFile>,
    /// The `batch-200/` prefix of the same queue.
    pub files_200: Vec<BatchFile>,
    /// True when the marker agreed and the counts matched: nothing was written.
    pub reused: bool,
}

/// Materializes `masters/`, `batch/`, `batch-200/`, and the marker, or reuses
/// them when the marker agrees and the two file counts match. Generation is
/// setup, never part of a timed phase, and the batch is never hashed.
pub fn ensure_batch(paths: &ScalePaths, total: usize) -> Batch {
    paths
        .ensure_usable()
        .and_then(|()| paths.ensure_owned())
        .unwrap_or_else(|err| panic!("refusing the scale root {}: {err}", paths.root.display()));

    let recipe = Recipe::with_total(total);
    let marker = recipe.marker();
    let masters_dir = paths.masters_dir();
    let batch_dir = paths.batch_dir();
    let batch_200_dir = paths.batch_200_dir();
    let marker_path = paths.marker_path();
    let slots = recipe.slot_list();
    let slots_200 = slots.len().min(RECIPE_SLOTS_200);

    let marker_agrees = read_json::<BatchMarker>(&marker_path).as_ref() == Some(&marker);
    let counts_agree = count_slot_files(&batch_dir) == slots.len()
        && count_slot_files(&batch_200_dir) == slots_200;

    let reused = marker_agrees && counts_agree;
    if !reused {
        ensure_masters(&masters_dir, &recipe);
        for dir in [&batch_dir, &batch_200_dir] {
            if dir.exists() {
                std::fs::remove_dir_all(dir)
                    .unwrap_or_else(|err| panic!("remove {}: {err}", dir.display()));
            }
            std::fs::create_dir_all(dir)
                .unwrap_or_else(|err| panic!("create {}: {err}", dir.display()));
        }
        for (index, slot) in slots.iter().enumerate() {
            let source = masters_dir.join(slot.master().spec.name);
            let target = batch_dir.join(&slot.name);
            std::fs::copy(&source, &target).unwrap_or_else(|err| {
                panic!("copy {} to {}: {err}", source.display(), target.display())
            });
            if index < slots_200 {
                let target = batch_200_dir.join(&slot.name);
                std::fs::copy(&source, &target).unwrap_or_else(|err| {
                    panic!("copy {} to {}: {err}", source.display(), target.display())
                });
            }
        }
        let json = serde_json::to_string_pretty(&marker).expect("the marker is serializable");
        std::fs::write(&marker_path, format!("{json}\n"))
            .unwrap_or_else(|err| panic!("write {}: {err}", marker_path.display()));
    }

    let files: Vec<BatchFile> = slots
        .into_iter()
        .map(|slot| BatchFile {
            path: batch_dir.join(&slot.name),
            master_index: slot.master_index,
            number: slot.number,
        })
        .collect();
    let files_200 = files.iter().take(RECIPE_SLOTS_200).cloned().collect();

    Batch {
        root: paths.root.clone(),
        masters_dir,
        batch_dir,
        batch_200_dir,
        marker_path,
        marker,
        files,
        files_200,
        reused,
    }
}

/// Encodes the masters only when the receipt disagrees or a master is missing,
/// so a rebuild after a marker disagreement does not pay for three 12 MP HEIC
/// encodes again.
fn ensure_masters(masters_dir: &Path, recipe: &Recipe) {
    let receipt_path = masters_dir.join("recipe.json");
    let expected = recipe.receipt();
    let receipt_agrees = read_json::<MasterReceipt>(&receipt_path).as_ref() == Some(&expected);

    std::fs::create_dir_all(masters_dir)
        .unwrap_or_else(|err| panic!("create {}: {err}", masters_dir.display()));
    for master in recipe.masters() {
        let path = masters_dir.join(master.spec.name);
        if receipt_agrees && path.exists() {
            continue;
        }
        let bytes = master.spec.encode();
        std::fs::write(&path, bytes)
            .unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
    }
    if !receipt_agrees {
        let json = serde_json::to_string_pretty(&expected).expect("the receipt is serializable");
        std::fs::write(&receipt_path, format!("{json}\n"))
            .unwrap_or_else(|err| panic!("write {}: {err}", receipt_path.display()));
    }
}

/// Slot files only: `batch/recipe.json` shares the directory but is not a slot.
fn count_slot_files(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("img-"))
        .filter(|entry| entry.path().is_file())
        .count()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

// ── Content synthesis and masters (§2) ───────────────────────────────────────
//
// Every master is built from integer math: a fixed seed, a splitmix-style hash,
// and bilinear interpolation. No clock, no RNG, no OS entropy, no external tool
// and no committed photo, so the pixels and the bytes are reproducible on the
// same machine and toolchain.

/// How a master's pixels are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterKind {
    Heic,
    Jpeg,
    Png,
}

impl MasterKind {
    /// Lowercase extension for the copied `img-NNNN` inputs.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Heic => "heic",
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }

    /// The kind's name as a marker and a report read it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Heic => "heic",
            Self::Jpeg => "jpeg",
            Self::Png => "png",
        }
    }
}

/// A per-master channel multiplier, in 1/256ths: 256 is neutral, above it
/// boosts a channel, below it suppresses one. Integer math keeps the tint
/// deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tint {
    pub r: u16,
    pub g: u16,
    pub b: u16,
}

impl Tint {
    pub const NEUTRAL: Self = Self {
        r: 256,
        g: 256,
        b: 256,
    };
    /// Blue-shifted, as if shot under shade.
    pub const COOL: Self = Self {
        r: 232,
        g: 248,
        b: 288,
    };
    /// Red-shifted, as if shot under tungsten.
    pub const WARM: Self = Self {
        r: 288,
        g: 246,
        b: 220,
    };
    /// A mild daylight cast.
    pub const DAYLIGHT: Self = Self {
        r: 264,
        g: 256,
        b: 240,
    };

    /// One channel scaled by its multiplier, saturating at full scale.
    fn channel(self, value: u8, factor: u16) -> u8 {
        ((u32::from(value) * u32::from(factor)) / 256).min(255) as u8
    }

    fn apply(self, value: u8) -> Rgb<u8> {
        Rgb([
            self.channel(value, self.r),
            self.channel(value, self.g),
            self.channel(value, self.b),
        ])
    }
}

/// What a master's pixels are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterContent {
    /// A smooth value-noise photo field with this tint.
    Photo(Tint),
    /// A near-white scanned page with dark text rules.
    Scan,
    /// Flat UI panels; `alpha` keeps a transparent background in the master.
    Screenshot { alpha: bool },
}

/// One master in the batch recipe. Task 3 supplies the const table; this type
/// is the seam between the recipe and the synthesis/encoder below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MasterSpec {
    /// The master's file name, e.g. `photo-a.heic` (used in error messages).
    pub name: &'static str,
    pub kind: MasterKind,
    pub width: u32,
    pub height: u32,
    pub content: MasterContent,
}

impl MasterSpec {
    /// The master's pixels, synthesized from the spec alone.
    pub fn synthesize(&self) -> DynamicImage {
        match self.content {
            MasterContent::Photo(tint) => {
                DynamicImage::ImageRgb8(synthesized_photo(self.width, self.height, tint))
            }
            MasterContent::Scan => DynamicImage::ImageRgb8(scan_page(self.width, self.height)),
            MasterContent::Screenshot { alpha } => screenshot(self.width, self.height, alpha),
        }
    }

    /// Synthesize and encode in one call, which is what the batch builder wants.
    pub fn encode(&self) -> Vec<u8> {
        encode_master(self, &self.synthesize())
    }
}

/// The photo field's coarse grid: a 64x48 grid of deterministic values,
/// bilinearly upscaled to the master's dimensions.
const NOISE_GRID_WIDTH: u32 = 64;
const NOISE_GRID_HEIGHT: u32 = 48;

/// Fine per-pixel noise amplitude, as 40% of the channel range.
const FINE_NOISE_PEAK: i32 = 102;

/// Fixed seeds for the three synthesis families. Changing one changes every
/// master of that family, so [`SCALE_RECIPE_VERSION`] covers it.
pub const PHOTO_SEED: u64 = 0x5048_4F54_4F00_0001;
const GRID_SALT: u64 = 0x4752_4944_0000_0001;
const FINE_SALT: u64 = 0x4649_4E45_0000_0001;
const SCAN_SALT: u64 = 0x5343_414E_0000_0001;
const SHOT_SALT: u64 = 0x5348_4F54_0000_0001;

/// HEIC master quality and preset, from §2.
pub const HEIC_MASTER_QUALITY: u8 = 60;
/// JPEG master quality, from §2.
pub const JPEG_MASTER_QUALITY: u8 = 85;

/// splitmix64: the one hash every synthesized pixel comes from.
fn mix64(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A deterministic hash of a coordinate pair under a seed and a salt.
fn noise_at(seed: u64, x: u32, y: u32, salt: u64) -> u64 {
    let pair = (u64::from(x) << 32) | u64::from(y);
    mix64(mix64(seed ^ salt) ^ pair)
}

/// Integer bilinear blend, `t` in 0..=65535.
fn blend(a: u8, b: u8, t: u32) -> u8 {
    ((u32::from(a) * (65_536 - t) + u32::from(b) * t) >> 16) as u8
}

/// The photo field: a 64x48 grid of hashed values bilinearly upscaled, plus
/// per-pixel fine noise at [`FINE_NOISE_PEAK`]. One byte per pixel; the photo
/// tint is applied on top by [`synthesized_photo`].
pub fn value_noise(width: u32, height: u32, seed: u64) -> Vec<u8> {
    assert!(width > 0 && height > 0, "the noise field needs pixels");

    let mut grid = Vec::with_capacity((NOISE_GRID_WIDTH * NOISE_GRID_HEIGHT) as usize);
    for gy in 0..NOISE_GRID_HEIGHT {
        for gx in 0..NOISE_GRID_WIDTH {
            grid.push((noise_at(seed, gx, gy, GRID_SALT) >> 56) as u8);
        }
    }

    // Sample the grid in 16.16 fixed point so the whole walk stays integer.
    let span_x = (NOISE_GRID_WIDTH - 1) << 16;
    let span_y = (NOISE_GRID_HEIGHT - 1) << 16;
    let denom_x = u64::from(width.max(2) - 1);
    let denom_y = u64::from(height.max(2) - 1);
    let fine_span = 2 * FINE_NOISE_PEAK as u64 + 1;

    let mut field = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let fy = if height > 1 {
            (u64::from(y) * u64::from(span_y) / denom_y) as u32
        } else {
            0
        };
        let y0 = (fy >> 16) as u32;
        let y1 = (y0 + 1).min(NOISE_GRID_HEIGHT - 1);
        let ty = fy & 0xFFFF;

        for x in 0..width {
            let fx = if width > 1 {
                (u64::from(x) * u64::from(span_x) / denom_x) as u32
            } else {
                0
            };
            let x0 = (fx >> 16) as u32;
            let x1 = (x0 + 1).min(NOISE_GRID_WIDTH - 1);
            let tx = fx & 0xFFFF;

            let top = blend(
                grid[(y0 * NOISE_GRID_WIDTH + x0) as usize],
                grid[(y0 * NOISE_GRID_WIDTH + x1) as usize],
                tx,
            );
            let bottom = blend(
                grid[(y1 * NOISE_GRID_WIDTH + x0) as usize],
                grid[(y1 * NOISE_GRID_WIDTH + x1) as usize],
                tx,
            );
            let coarse = blend(top, bottom, ty);

            let fine = (noise_at(seed, x, y, FINE_SALT) % fine_span) as i32 - FINE_NOISE_PEAK;
            field.push((i32::from(coarse) + fine).clamp(0, 255) as u8);
        }
    }
    field
}

/// A synthesized photo master: the value-noise field tinted per pixel.
pub fn synthesized_photo(width: u32, height: u32, tint: Tint) -> RgbImage {
    let field = value_noise(width, height, PHOTO_SEED);
    let mut photo = RgbImage::new(width, height);
    for (y, row) in field.chunks_exact(width as usize).enumerate() {
        for (x, &value) in row.iter().enumerate() {
            photo.put_pixel(x as u32, y as u32, tint.apply(value));
        }
    }
    photo
}

/// Near-white paper and dark ink for the scan master.
const PAGE_RGB: [u8; 3] = [247, 244, 238];
const INK_RGB: [u8; 3] = [38, 38, 42];

/// A synthesized scanned page: near-white paper with dark text rules of ragged
/// length, in flat draws like the corpus.
pub fn scan_page(width: u32, height: u32) -> RgbImage {
    let mut page = RgbImage::from_pixel(width, height, Rgb(PAGE_RGB));

    let margin_x = (width / 12).max(1);
    let text_width = width.saturating_sub(2 * margin_x).max(1);
    let line_height = (height / 120).max(2);
    let ink_height = (line_height / 2).max(1);
    let line_gap = line_height.saturating_sub(ink_height).max(1);
    let margin_y = (height / 16).max(1);
    let bottom = height.saturating_sub(margin_y);

    let mut y = margin_y;
    let mut line = 0u32;
    while y + ink_height < bottom {
        // Every twelfth line is a short heading; the rest are ragged text.
        let is_heading = line % 12 == 0;
        let available = if is_heading {
            text_width / 2
        } else {
            text_width
        };
        let ragged = 55 + (mix64(SCAN_SALT ^ u64::from(line)) % 45) as u32;
        let ink_width = (available * ragged / 100).max(1);

        for row in y..y + ink_height {
            for x in margin_x..margin_x + ink_width {
                page.put_pixel(x.min(width - 1), row, Rgb(INK_RGB));
            }
        }

        line += 1;
        y += ink_height + line_gap;
        // A paragraph break roughly every nine lines.
        if line % 9 == 0 {
            y += ink_height;
        }
    }
    page
}

/// Flat UI panel colours for the screenshot master.
const SHOT_BG: [u8; 4] = [243, 244, 246, 255];
const SHOT_BAR: [u8; 4] = [31, 41, 55, 255];
const SHOT_SIDEBAR: [u8; 4] = [229, 231, 235, 255];
const SHOT_CARD: [u8; 4] = [255, 255, 255, 255];
const SHOT_ACCENT: [u8; 4] = [37, 99, 235, 255];
const SHOT_MUTED: [u8; 4] = [156, 163, 175, 255];

/// Fill an axis-aligned rectangle, clamped to the canvas.
fn fill_rect(canvas: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]) {
    let x1 = x1.min(canvas.width());
    let y1 = y1.min(canvas.height());
    let x0 = x0.min(x1);
    let y0 = y0.min(y1);
    for y in y0..y1 {
        for x in x0..x1 {
            canvas.put_pixel(x, y, Rgba(color));
        }
    }
}

/// A synthesized screenshot: a top bar, a sidebar, and a 2x2 card grid of
/// flat panels. The `alpha` variant leaves the window background transparent,
/// so its PNG master carries an alpha channel; the RGB variant fills the same
/// background opaquely.
pub fn screenshot(width: u32, height: u32, alpha: bool) -> DynamicImage {
    let background = if alpha { [0, 0, 0, 0] } else { SHOT_BG };
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba(background));

    let bar_height = (height / 14).max(1);
    let accent_height = (height / 120).max(2);
    fill_rect(&mut canvas, 0, 0, width, bar_height, SHOT_BAR);
    fill_rect(
        &mut canvas,
        0,
        bar_height,
        width,
        bar_height + accent_height,
        SHOT_ACCENT,
    );

    let sidebar_width = (width / 5).max(1);
    fill_rect(
        &mut canvas,
        0,
        bar_height + accent_height,
        sidebar_width,
        height,
        SHOT_SIDEBAR,
    );

    let margin_x = (width / 40).max(1);
    let margin_y = (height / 20).max(1);
    let content_x0 = sidebar_width + margin_x;
    let content_x1 = width.saturating_sub(margin_x).max(content_x0 + 1);
    let content_y0 = (bar_height + accent_height + margin_y).min(height);
    let content_y1 = height.saturating_sub(margin_y).max(content_y0 + 1);

    let gap = (width / 80).max(4);
    let column_width = content_x1.saturating_sub(content_x0 + gap) / 2;
    let row_height = content_y1.saturating_sub(content_y0 + gap) / 2;

    for row in 0..2u32 {
        for column in 0..2u32 {
            let x0 = content_x0 + column * (column_width + gap);
            let y0 = content_y0 + row * (row_height + gap);
            let x1 = (x0 + column_width).min(content_x1);
            let y1 = (y0 + row_height).min(content_y1);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            fill_rect(&mut canvas, x0, y0, x1, y1, SHOT_CARD);

            let pad = (column_width / 20).max(2);
            let rule = (row_height / 18).max(2);
            let inner_left = x0 + pad;
            let inner_right = x1.saturating_sub(pad).max(inner_left + 1);

            // Title rule, an accent chip, then three body rules of ragged
            // width.
            fill_rect(
                &mut canvas,
                inner_left,
                y0 + pad,
                inner_right,
                y0 + pad + rule,
                SHOT_MUTED,
            );
            fill_rect(
                &mut canvas,
                inner_left,
                y0 + pad + rule * 2,
                inner_left + rule * 3,
                y0 + pad + rule * 3,
                SHOT_ACCENT,
            );
            for line in 0..3u32 {
                let cell = (row * 2 + column) * 3 + line;
                let fraction = 45 + (mix64(SHOT_SALT ^ u64::from(cell)) % 50) as u32;
                let line_y = y0 + pad + rule * (4 + line * 2);
                let line_width = (inner_right - inner_left) * fraction / 100;
                fill_rect(
                    &mut canvas,
                    inner_left,
                    line_y.min(y1),
                    inner_left + line_width,
                    (line_y + rule).min(y1),
                    SHOT_MUTED,
                );
            }
        }
    }

    if alpha {
        DynamicImage::ImageRgba8(canvas)
    } else {
        let mut rgb = RgbImage::new(width, height);
        for (x, y, pixel) in canvas.enumerate_pixels() {
            rgb.put_pixel(x, y, Rgb([pixel[0], pixel[1], pixel[2]]));
        }
        DynamicImage::ImageRgb8(rgb)
    }
}

/// Encode a synthesized master by kind: HEIC through the seam at quality 60
/// and `Preset::Fast`, JPEG at quality 85, PNG through the `image` crate.
/// Alpha is composited onto white for the two lossy formats; the PNG master
/// keeps it.
pub fn encode_master(spec: &MasterSpec, image: &DynamicImage) -> Vec<u8> {
    match spec.kind {
        MasterKind::Heic => {
            let rgb = DynamicImage::ImageRgb8(crate::decode::flatten_to_rgb(image));
            crate::heic::encode(&rgb, HEIC_MASTER_QUALITY, crate::heic::Preset::Fast)
                .unwrap_or_else(|err| panic!("{}: HEIC master encode failed: {err}", spec.name))
        }
        MasterKind::Jpeg => {
            let rgb = crate::decode::flatten_to_rgb(image);
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, JPEG_MASTER_QUALITY)
                .write_image(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .unwrap_or_else(|err| panic!("{}: JPEG master encode failed: {err}", spec.name));
            bytes
        }
        MasterKind::Png => {
            let (raw, width, height, color) = if image.color().has_alpha() {
                let rgba = image.to_rgba8();
                let (width, height) = rgba.dimensions();
                (rgba.into_raw(), width, height, ExtendedColorType::Rgba8)
            } else {
                let rgb = image.to_rgb8();
                let (width, height) = rgb.dimensions();
                (rgb.into_raw(), width, height, ExtendedColorType::Rgb8)
            };
            let mut bytes = Vec::new();
            PngEncoder::new(&mut bytes)
                .write_image(&raw, width, height, color)
                .unwrap_or_else(|err| panic!("{}: PNG master encode failed: {err}", spec.name));
            bytes
        }
    }
}

/// How often the sampler reads `VmRSS`.
#[cfg(target_os = "linux")]
const RSS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Samples peak resident memory over a measured window by polling
/// `/proc/self/status` `VmRSS` and keeping the maximum. `VmRSS` (not `VmHWM`)
/// is used so the peak belongs to the window, not to the whole process.
#[cfg(target_os = "linux")]
pub struct RssSampler {
    peak_bytes: Arc<AtomicU64>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    seed_bytes: u64,
    running: bool,
}

#[cfg(target_os = "linux")]
impl RssSampler {
    pub fn new() -> Self {
        Self {
            peak_bytes: Arc::new(AtomicU64::new(0)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
            seed_bytes: 0,
            running: false,
        }
    }

    /// Seeds the peak with the current RSS, then starts the 50 ms poll.
    pub fn start(&mut self) {
        if self.running {
            return;
        }
        let seed = read_vm_rss().unwrap_or(0);
        self.seed_bytes = seed;
        self.peak_bytes.store(seed, Ordering::Relaxed);
        self.stop_flag.store(false, Ordering::Relaxed);

        let peak = Arc::clone(&self.peak_bytes);
        let stop = Arc::clone(&self.stop_flag);
        self.worker = Some(std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(RSS_POLL_INTERVAL);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if let Some(sample) = read_vm_rss() {
                    peak.fetch_max(sample, Ordering::Relaxed);
                }
            }
        }));
        self.running = true;
    }

    /// The RSS at `start()`, so a caller can report the rise, not just the total.
    pub fn seed(&self) -> u64 {
        self.seed_bytes
    }

    /// Stops sampling, joins the poll thread, and returns the peak. `None` when
    /// the sampler was never started.
    pub fn stop(&mut self) -> Option<u64> {
        if !self.running {
            return None;
        }
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.running = false;
        if let Some(sample) = read_vm_rss() {
            self.peak_bytes.fetch_max(sample, Ordering::Relaxed);
        }
        Some(self.peak_bytes.load(Ordering::Relaxed))
    }
}

/// Current resident set size, in bytes, from `/proc/self/status`.
#[cfg(target_os = "linux")]
fn read_vm_rss() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let rest = line.strip_prefix("VmRSS:")?;
        let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
        Some(kib * 1024)
    })
}

/// Non-Linux builds keep the harness compiling; the memory verdict is `unknown`.
#[cfg(not(target_os = "linux"))]
pub struct RssSampler {
    _private: (),
}

#[cfg(not(target_os = "linux"))]
impl RssSampler {
    pub fn new() -> Self {
        Self { _private: () }
    }

    pub fn start(&mut self) {}

    /// The RSS at `start()`.
    pub fn seed(&self) -> u64 {
        0
    }

    /// Stops sampling, joins the poll thread, and returns the peak. `None` on
    /// non-Linux platforms, where the memory verdict is `unknown`.
    pub fn stop(&mut self) -> Option<u64> {
        None
    }
}

// ── Cache eviction and phase timing (§5) ────────────────────────────────────

/// How many files `evict` measures the resident share over, spread across the
/// queue: enough to see a warm batch, cheap enough to run before every phase.
pub const EVICTION_SAMPLE: usize = 20;

/// What `evict` attempted and what the kernel reports is still resident.
/// `sample` is the subset of paths the share was measured over, so a share is
/// never quoted for files it did not cover.
#[derive(Debug, Clone, PartialEq)]
pub struct EvictionReport {
    /// Paths the eviction was attempted on.
    pub attempted: usize,
    /// Paths whose advice (or open) failed; a non-zero count means the run is
    /// not proven cold.
    pub failed: usize,
    /// The paths the resident share was measured over.
    pub sample: Vec<PathBuf>,
    /// Resident pages over total pages across `sample`, or `None` when nothing
    /// could be measured.
    pub resident_share: Option<f64>,
}

/// Times `f` once and returns its value and the elapsed span.
pub fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let value = f();
    (value, started.elapsed())
}

/// The conversion protocol this feature measures (§1 decision 2): JPEG output
/// at `Balanced`, no resize cap, overwrite off, into `out`.
pub fn settings(out: &Path) -> ConvertSettings {
    ConvertSettings {
        format: OutputFormat::Jpeg,
        quality: Quality::Balanced,
        max_dimension: None,
        output_dir: Some(out.to_string_lossy().into_owned()),
        overwrite: false,
    }
}

/// Up to [`EVICTION_SAMPLE`] paths spread evenly across the queue, so the
/// sample covers the batch instead of only its first files.
fn eviction_sample(paths: &[PathBuf]) -> Vec<PathBuf> {
    if paths.len() <= EVICTION_SAMPLE {
        return paths.to_vec();
    }
    let stride = paths.len().div_ceil(EVICTION_SAMPLE);
    paths
        .iter()
        .step_by(stride)
        .take(EVICTION_SAMPLE)
        .cloned()
        .collect()
}

/// Best-effort cold cache without root (§1 decision 6): flush dirty pages once,
/// ask the kernel to drop each file's clean pages, then report how much actually
/// left the cache. Advisory calls are counted, never assumed.
#[cfg(target_os = "linux")]
pub fn evict(paths: &[PathBuf]) -> EvictionReport {
    use std::os::unix::io::AsRawFd;

    // Safety: `sync(2)` takes no arguments and no pointers and touches no memory
    // this process owns. It asks the kernel to flush dirty pages so the advice
    // below is allowed to drop them.
    unsafe { libc::sync() };

    let mut failed = 0usize;
    for path in paths {
        let advised = std::fs::File::open(path).ok().is_some_and(|file| {
            // Safety: `file` owns a live descriptor for the whole call. The advice
            // value is a valid constant and (offset, length) = (0, 0) means "to the
            // end of the file"; no pointer or buffer is passed.
            let status =
                unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
            status == 0
        });
        if !advised {
            failed += 1;
        }
    }

    let sample = eviction_sample(paths);
    let sample_refs: Vec<&Path> = sample.iter().map(PathBuf::as_path).collect();
    EvictionReport {
        attempted: paths.len(),
        failed,
        resident_share: resident_share(&sample_refs),
        sample,
    }
}

/// The share of sampled pages the kernel still reports resident, from
/// `mmap`/`mincore`. `None` when nothing could be measured — an unknown cache
/// state is never reported as cold.
#[cfg(target_os = "linux")]
pub fn resident_share(paths: &[&Path]) -> Option<f64> {
    use std::os::unix::io::AsRawFd;

    // Safety: `sysconf` passes no pointer and `_SC_PAGESIZE` is a process-wide
    // constant; the return value is checked before use.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page_size <= 0 {
        return None;
    }
    let page_size = page_size as u64;

    let mut resident_pages: u64 = 0;
    let mut total_pages: u64 = 0;
    for path in paths {
        let file = std::fs::File::open(path).ok()?;
        let length = file.metadata().ok()?.len();
        if length == 0 {
            continue;
        }
        let pages = length.div_ceil(page_size);
        let len = usize::try_from(length).ok()?;
        let mut residency = vec![0u8; usize::try_from(pages).ok()?];

        // Safety: `file` is open for reading for the whole mapping, the mapping is
        // read-only, its length is exactly `len`, and the returned address is only
        // handed to `mincore`/`munmap`: this process never dereferences it.
        let addr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if addr == libc::MAP_FAILED {
            return None;
        }

        // Safety: `addr`/`len` describe the live mapping above and `residency`
        // holds one byte per page of that mapping, which is exactly what
        // `mincore` writes into it.
        let status = unsafe { libc::mincore(addr, len, residency.as_mut_ptr()) };
        // Safety: `addr`/`len` are precisely what `mmap` returned and mapped, and
        // the mapping is unmapped exactly once here, before any return.
        let unmapped = unsafe { libc::munmap(addr, len) };
        if status != 0 || unmapped != 0 {
            return None;
        }

        resident_pages += residency.iter().filter(|byte| **byte & 1 == 1).count() as u64;
        total_pages += pages;
    }

    if total_pages == 0 {
        None
    } else {
        Some(resident_pages as f64 / total_pages as f64)
    }
}

/// Non-Linux builds keep the harness compiling: nothing is evicted and the
/// cache state is `unknown`.
#[cfg(not(target_os = "linux"))]
pub fn evict(_paths: &[PathBuf]) -> EvictionReport {
    EvictionReport {
        attempted: 0,
        failed: 0,
        sample: Vec::new(),
        resident_share: None,
    }
}

/// Non-Linux builds report no resident share, so a number is never invented.
#[cfg(not(target_os = "linux"))]
pub fn resident_share(_paths: &[&Path]) -> Option<f64> {
    None
}

// ── Readiness (§3 step 5) ───────────────────────────────────────────────────

/// What the readiness phase observed: one `scan::thumbnail(path, 128)` per file
/// with `threads` requests in flight.
#[derive(Debug, Clone)]
pub struct Readiness {
    /// Files measured.
    pub files: usize,
    /// Requests kept in flight (capped at `files`).
    pub threads: usize,
    /// Whole phase, wall clock.
    pub wall: Duration,
    /// Mean duration of one thumbnail call.
    pub mean: Duration,
    /// True when every thumbnail returned `Ok`.
    pub all_ok: bool,
    /// Thumbnail calls that returned an error.
    pub failures: usize,
    /// Most thumbnail calls observed running at once.
    pub max_in_flight: usize,
}

impl Readiness {
    /// One line for the driver's report.
    pub fn describe(&self) -> String {
        format!(
            "{} files, {} in flight (peak {}), {:.3} s wall, {:.1} ms mean per thumbnail, {}",
            self.files,
            self.threads,
            self.max_in_flight,
            self.wall.as_secs_f64(),
            self.mean.as_secs_f64() * 1000.0,
            if self.all_ok {
                "all thumbnails ok".to_string()
            } else {
                format!("{} thumbnail failures", self.failures)
            }
        )
    }
}

/// Times one thumbnail per file through a bounded pump: exactly `threads`
/// requests in flight, so this is the app's four-in-flight queue build rather
/// than a rayon free-for-all.
pub fn measure_readiness(files: &[PathBuf], threads: usize) -> Readiness {
    let pumped = pump(files.len(), threads, |index| {
        let (result, elapsed) = timed(|| match files[index].to_str() {
            Some(path) => crate::scan::thumbnail(path, 128).map(|_| ()),
            None => Err("path is not valid UTF-8".to_string()),
        });
        (result, elapsed)
    });

    let mut failures = 0usize;
    let mut total = Duration::ZERO;
    for (result, elapsed) in &pumped.results {
        total += *elapsed;
        if result.is_err() {
            failures += 1;
        }
    }
    let mean = if pumped.results.is_empty() {
        Duration::ZERO
    } else {
        total / u32::try_from(pumped.results.len()).unwrap_or(u32::MAX)
    };

    Readiness {
        files: files.len(),
        threads: threads.max(1),
        wall: pumped.wall,
        mean,
        all_ok: failures == 0,
        failures,
        max_in_flight: pumped.max_in_flight,
    }
}

/// One bounded run: every index is claimed exactly once by at most `threads`
/// scoped threads, so the in-flight count is the requested width. Rayon's
/// process-global pool is deliberately not used — other tests own it.
struct Pumped<T> {
    /// One result per index, in index order.
    results: Vec<T>,
    /// Whole pump, wall clock, including thread spawn and join.
    wall: Duration,
    /// Most calls observed running at the same time.
    max_in_flight: usize,
}

fn pump<T, F>(count: usize, threads: usize, work: F) -> Pumped<T>
where
    T: Send,
    F: Fn(usize) -> T + Sync,
{
    if count == 0 {
        return Pumped {
            results: Vec::new(),
            wall: Duration::ZERO,
            max_in_flight: 0,
        };
    }
    let threads = threads.max(1).min(count);
    let cursor = AtomicUsize::new(0);
    let in_flight = AtomicUsize::new(0);
    let peak = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..count).map(|_| None).collect());

    let started = Instant::now();
    std::thread::scope(|scope| {
        let work = &work;
        let cursor = &cursor;
        let in_flight = &in_flight;
        let peak = &peak;
        let results = &results;
        for _ in 0..threads {
            scope.spawn(move || {
                loop {
                    let index = cursor.fetch_add(1, Ordering::Relaxed);
                    if index >= count {
                        break;
                    }
                    let active = in_flight.fetch_add(1, Ordering::Relaxed) + 1;
                    peak.fetch_max(active, Ordering::Relaxed);
                    let value = work(index);
                    results.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(value);
                    in_flight.fetch_sub(1, Ordering::Relaxed);
                }
            });
        }
    });
    let wall = started.elapsed();

    let results = results
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .into_iter()
        .map(|slot| slot.expect("every claimed index must store exactly one result"))
        .collect();

    Pumped {
        results,
        wall,
        max_in_flight: peak.load(Ordering::Relaxed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_bar_verdicts_read_pass_and_fail() {
        assert_eq!(SCAN_SHARE, 0.15);

        let one_second = Duration::from_secs(1);
        for (label, bar) in [
            ("200-image wall clock", BAR_200),
            ("1,000-image wall clock", BAR_1000),
            ("readiness", READINESS_BAR),
            ("cancellation acknowledgment", ACK_BAR),
        ] {
            assert!(
                bar_verdict(bar - one_second, bar).0,
                "{label}: under must pass"
            );
            assert!(bar_verdict(bar, bar).0, "{label}: the bar must pass");
            assert!(
                !bar_verdict(bar + one_second, bar).0,
                "{label}: over must fail"
            );
        }

        let one_mib = 1024 * 1024;
        assert!(bar_verdict(MEM_BAR - one_mib, MEM_BAR).0);
        assert!(bar_verdict(MEM_BAR, MEM_BAR).0);
        assert!(!bar_verdict(MEM_BAR + one_mib, MEM_BAR).0);

        // The line has to read correctly once the driver prefixes it.
        let (passed, line) = bar_verdict_labelled(
            "200-image wall clock",
            Duration::from_millis(43_200),
            BAR_200,
        );
        assert!(passed);
        assert_eq!(
            format!("PASS {line}"),
            "PASS 200-image wall clock 43.2 s ≤ 60 s"
        );

        let (passed, line) =
            bar_verdict_labelled("200-image wall clock", Duration::from_secs(61), BAR_200);
        assert!(!passed);
        assert_eq!(
            format!("FAIL {line}"),
            "FAIL 200-image wall clock 61 s ≤ 60 s"
        );

        let (_, line) = bar_verdict_labelled("1,000-image peak RSS", MEM_BAR, MEM_BAR);
        assert_eq!(
            format!("PASS {line}"),
            "PASS 1,000-image peak RSS 1024.0 MiB ≤ 1024.0 MiB"
        );

        // Both scan budgets fall out of the one 15% share.
        assert_eq!(scan_budget(200), Duration::from_secs(9));
        assert_eq!(scan_budget(1000), Duration::from_secs(45));
        assert!(
            (scan_budget(1000).as_secs_f64() - BAR_1000.as_secs_f64() * SCAN_SHARE).abs() < 1e-9
        );
        assert!((scan_budget(200).as_secs_f64() - BAR_200.as_secs_f64() * SCAN_SHARE).abs() < 1e-9);

        for (label, total) in [
            ("200-image scan budget", 200usize),
            ("1,000-image scan budget", 1000),
        ] {
            let budget = scan_budget(total);
            assert!(
                bar_verdict(budget - Duration::from_millis(500), budget).0,
                "{label}: under must pass"
            );
            assert!(bar_verdict(budget, budget).0, "{label}: the bar must pass");
            assert!(
                !bar_verdict(budget + Duration::from_millis(500), budget).0,
                "{label}: over must fail"
            );
        }
    }

    /// A fingerprint that [`MachineFingerprint::is_reference`] accepts.
    fn reference_fingerprint() -> MachineFingerprint {
        MachineFingerprint {
            cpu_model: REFERENCE_MODEL.to_string(),
            cores: REFERENCE_CORES,
            mem_total_bytes: 32 * 1024 * 1024 * 1024,
            filesystem: "ext4".to_string(),
        }
    }

    fn non_reference_fingerprint() -> MachineFingerprint {
        MachineFingerprint {
            cpu_model: "AMD Ryzen 9 7950X 16-Core Processor".to_string(),
            cores: 16,
            ..reference_fingerprint()
        }
    }

    /// The full recipe on a real disk on the reference machine: the only shape
    /// whose numbers are the bar.
    fn full_reference_run() -> RunShape {
        RunShape {
            files: RECIPE_SLOTS,
            tmpfs: false,
            fingerprint: reference_fingerprint(),
        }
    }

    fn verdict(passed: bool, line: &str) -> Verdict {
        Verdict {
            passed,
            line: line.to_string(),
        }
    }

    #[test]
    fn scale_enforce_accepts_a_full_reference_disk_run() {
        assert_eq!(enforce(full_reference_run(), &[]), Ok(()));
        let passing = [verdict(true, "200-image wall clock 38.2 s ≤ 60 s")];
        assert_eq!(enforce(full_reference_run(), &passing), Ok(()));
    }

    /// Each shape failure is caught on its own: fixing the other two must not
    /// make a reduced, tmpfs, or non-reference run enforceable.
    #[test]
    fn scale_enforce_refuses_a_reduced_count_independently() {
        let err = enforce(
            RunShape {
                files: 40,
                ..full_reference_run()
            },
            &[],
        )
        .expect_err("a 40-file run is not the 1,000-file bar");

        assert!(
            err.contains("40 files measured but the enforceable recipe is 1000"),
            "the reduced count needs its own message: {err}"
        );
        assert!(!err.contains("tmpfs"), "only the count failed: {err}");
        assert!(
            !err.contains("not the reference machine"),
            "only the count failed: {err}"
        );
    }

    #[test]
    fn scale_enforce_refuses_a_tmpfs_root_independently() {
        let err = enforce(
            RunShape {
                tmpfs: true,
                ..full_reference_run()
            },
            &[],
        )
        .expect_err("a tmpfs wall clock is not the real-disk bar");

        assert!(
            err.contains("the scale root is tmpfs"),
            "the tmpfs root needs its own message: {err}"
        );
        assert!(
            !err.contains("enforceable recipe"),
            "only the root failed: {err}"
        );
        assert!(
            !err.contains("not the reference machine"),
            "only the root failed: {err}"
        );
    }

    #[test]
    fn scale_enforce_refuses_a_non_reference_machine_independently() {
        let err = enforce(
            RunShape {
                fingerprint: non_reference_fingerprint(),
                ..full_reference_run()
            },
            &[],
        )
        .expect_err("a non-reference number is not the bar");

        assert!(
            err.contains("AMD Ryzen 9 7950X"),
            "the message must name the machine that ran: {err}"
        );
        assert!(
            err.contains("not the reference machine"),
            "the non-reference machine needs its own message: {err}"
        );
        assert!(
            !err.contains("enforceable recipe"),
            "only the machine failed: {err}"
        );
        assert!(!err.contains("tmpfs"), "only the machine failed: {err}");
    }

    #[test]
    fn scale_enforce_keeps_failing_over_bar_verdicts() {
        let over = [verdict(false, "1,000-image wall clock 301 s ≤ 300 s")];
        let err = enforce(full_reference_run(), &over)
            .expect_err("an over-bar verdict must still fail enforcement");

        assert!(err.contains("1 verdict line(s) over their bar"), "{err}");
        assert!(err.contains("1,000-image wall clock 301 s"), "{err}");
        assert!(
            !err.contains("run shape"),
            "the run shape is valid here: {err}"
        );
    }

    #[test]
    fn scale_enforce_reports_every_failure_at_once() {
        let run = RunShape {
            files: 200,
            tmpfs: true,
            fingerprint: non_reference_fingerprint(),
        };
        let over = [verdict(false, "1,000-image scan 46 s ≤ 45 s")];
        let err = enforce(run, &over).expect_err("three shape failures and one verdict");

        for expected in [
            "200 files measured but the enforceable recipe is 1000",
            "the scale root is tmpfs",
            "not the reference machine",
            "1 verdict line(s) over their bar",
        ] {
            assert!(err.contains(expected), "missing {expected:?} in {err}");
        }
    }

    /// A verdict's bar must belong to the count it measured: the screenful and
    /// the full list never share one, and no other count gets an invented bar.
    #[test]
    fn scale_bar_for_matches_the_count_it_measured() {
        assert_eq!(READINESS_SCREENFUL, 40);
        assert_eq!(RECIPE_SLOTS, 1_000);

        assert_eq!(bar_for(40), Some(SCREENFUL_BAR));
        assert_eq!(bar_for(1_000), Some(READINESS_BAR));
        assert_ne!(
            bar_for(40),
            bar_for(1_000),
            "a 40-file phase must never be measured against the 1,000-file bar"
        );
        for count in [0, 1, 39, 41, 200, 999, 1_001] {
            assert_eq!(
                bar_for(count),
                None,
                "{count} files has no bar, so the driver must not quote one"
            );
        }

        assert!(
            SCREENFUL_BAR < READINESS_BAR,
            "the screenful bar must not be looser than the full-list bar"
        );
        assert!(
            SCREENFUL_BAR > READINESS_BAR * 40 / 1_000,
            "the screenful bar is set from the measured screenful cost, not by scaling the \
             1,000-file bar down to 1.8 s, which a correct run cannot meet"
        );
    }

    /// Anti-cheat: a measured number is evidence and lives in
    /// `docs/verification/<run-date>/`, never in source. Only bars may be
    /// constants here. `include_str!` sees this file as written, so the needles
    /// are assembled at compile time and cannot satisfy their own search.
    #[test]
    fn scale_source_holds_no_recorded_measurement_constant() {
        const SOURCE: &str = include_str!("scale_bench.rs");
        for (what, needle) in [
            (
                "the retired 1,000-thumbnail constant",
                concat!("READINESS_PREFIX", "_1000"),
            ),
            (
                "the recorded full-list readiness figure",
                concat!("107", "_400"),
            ),
            (
                "the recorded full-list readiness figure in prose",
                concat!("107", ".4"),
            ),
        ] {
            assert!(
                !SOURCE.contains(needle),
                "scale_bench.rs must not hardcode {what} ({needle:?}); record the measurement in \
                 docs/verification/ and keep only bars in source"
            );
        }
    }

    #[test]
    fn scale_machine_fingerprint_names_the_reference_machine() {
        let cpuinfo = "processor\t: 0\n\
                       model name\t: Intel(R) Core(TM) Ultra 7 268V\n\
                       cpu MHz\t\t: 2200.000\n\
                       \n\
                       processor\t: 1\n\
                       model name\t: Intel(R) Core(TM) Ultra 7 268V\n";
        let meminfo = "MemTotal:       32515304 kB\n\
                       MemFree:         1234567 kB\n\
                       MemAvailable:    9876543 kB\n";

        let reference = MachineFingerprint::parse(cpuinfo, "8\n", meminfo).expect("parses");
        assert_eq!(reference.cpu_model, REFERENCE_MODEL);
        assert_eq!(reference.cores, REFERENCE_CORES);
        assert_eq!(reference.mem_total_bytes, 32_515_304 * 1024);
        assert!(reference.is_reference(), "{}", reference.describe());
        assert!(reference.describe().contains("reference machine"));

        let four_cpus = MachineFingerprint::parse(cpuinfo, "4\n", meminfo).expect("parses");
        assert!(!four_cpus.is_reference());

        let other_cpu = cpuinfo.replace(REFERENCE_MODEL, "Intel(R) Core(TM) i7-9700K");
        let other = MachineFingerprint::parse(&other_cpu, "8", meminfo).expect("parses");
        assert!(!other.is_reference());

        // The reader behind `parse` must at least produce a fingerprint here;
        // none of the assertions above depend on which machine this is.
        #[cfg(target_os = "linux")]
        {
            let live = MachineFingerprint::read(Path::new("/"));
            assert!(!live.describe().is_empty());
            assert!(live.cores > 0);
            assert_ne!(live.filesystem, "unknown");
        }

        // The filesystem comes from the longest matching mount point, and a
        // sibling such as /home2 must not satisfy /home.
        let mounts = "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n\
                      /dev/nvme0n1p3 /home ext4 rw 0 0\n\
                      tmpfs /home/darticus/.cache tmpfs rw 0 0\n\
                      /dev/sdb1 /home2 xfs rw 0 0\n\
                      /dev/sdc1 /mnt/with\\040space btrfs rw 0 0\n";
        let filesystem = |root: &str| {
            parse_filesystem(mounts, Path::new(root)).expect("a mount point covers every path")
        };
        assert_eq!(filesystem("/home/darticus/.cache/hic-scale"), "tmpfs");
        assert_eq!(filesystem("/home/darticus/Code"), "ext4");
        assert_eq!(filesystem("/home2/archive"), "xfs");
        assert_eq!(filesystem("/srv"), "ext4");
        assert_eq!(filesystem("/mnt/with space"), "btrfs");
    }

    /// One sampler attempt at observing a rise: allocate `touched` bytes, take
    /// the baseline while the pages are still untouched, write one byte per
    /// page, and hold the buffer over several poll intervals before stopping.
    /// Returns the sampler's peak and the seed it took.
    #[cfg(target_os = "linux")]
    fn rss_rise_for_touched(touched: usize) -> (u64, u64) {
        const PAGE: usize = 4096;

        // `vec![0u8; n]` is lazily zeroed: the address space exists, but RSS only
        // grows when a page is written below. So the seed taken here does not
        // count the buffer, and touching it is a real resident-memory delta.
        let mut buffer = vec![0u8; touched];
        let mut sampler = RssSampler::new();
        sampler.start();
        let seed = sampler.seed();

        for offset in (0..touched).step_by(PAGE) {
            buffer[offset] = 0xA5;
        }
        std::hint::black_box(&buffer);

        // The sampler polls every 50 ms; hold the buffer over several intervals
        // so a sample cannot miss it.
        std::thread::sleep(Duration::from_millis(250));

        let peak = sampler
            .stop()
            .expect("VmRSS sampling is available on Linux");
        std::hint::black_box(&buffer);
        (peak, seed)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn scale_rss_sampler_reports_a_rise_for_a_touched_buffer() {
        const TOUCHED: usize = 128 * 1024 * 1024;
        // Half the buffer. This is the assertion the test exists for: a sampler
        // that never reports the touched pages fails here.
        const REQUIRED: u64 = (TOUCHED as u64) / 2;
        // RSS is a whole-process number, and `cargo test` runs these in parallel:
        // another test can free more than a buffer's worth of images inside one
        // 250 ms window, dragging the process RSS below the seed. Each attempt
        // allocates a fresh buffer and re-takes its baseline as late as possible;
        // retrying only the environment's interference, never the assertion,
        // keeps the required rise at half a buffer. A sampler that never reports
        // a rise misses every attempt and still fails.
        const ATTEMPTS: usize = 4;

        let mut samples = Vec::with_capacity(ATTEMPTS);
        for _ in 0..ATTEMPTS {
            let (peak, seed) = rss_rise_for_touched(TOUCHED);
            assert!(
                peak >= seed,
                "peak {peak} must never read below the seed {seed}"
            );
            let rise = peak.saturating_sub(seed);
            samples.push(rise);
            if rise >= REQUIRED {
                return;
            }
        }

        panic!(
            "expected at least {} MiB of rise above the seed in one of {ATTEMPTS} attempts; \
             sampled rises {:?} MiB",
            REQUIRED / (1024 * 1024),
            samples
                .iter()
                .map(|rise| rise / (1024 * 1024))
                .collect::<Vec<_>>()
        );
    }

    fn master(kind: MasterKind, width: u32, height: u32, content: MasterContent) -> MasterSpec {
        MasterSpec {
            name: "test-master",
            kind,
            width,
            height,
            content,
        }
    }

    /// §2: every master's pixels and encoded bytes come from integer math, so
    /// two independent synthesis passes must agree exactly. The photo field
    /// must also be a real image — non-flat, with coarse structure above the
    /// fine detail — or the batch would be a benchmark of flat fills.
    #[test]
    fn scale_synthesis_is_deterministic_and_photo_like() {
        const W: u32 = 640;
        const H: u32 = 480;

        // The field under the tint, and the tinted photo, are both reproducible.
        assert_eq!(
            value_noise(W, H, PHOTO_SEED),
            value_noise(W, H, PHOTO_SEED),
            "the value-noise field must be reproducible"
        );
        assert_ne!(
            value_noise(W, H, PHOTO_SEED),
            value_noise(W, H, PHOTO_SEED + 1),
            "the seed must reach the field"
        );

        let first = synthesized_photo(W, H, Tint::DAYLIGHT);
        let second = synthesized_photo(W, H, Tint::DAYLIGHT);
        assert_eq!(first.dimensions(), second.dimensions());
        assert_eq!(
            first.as_raw(),
            second.as_raw(),
            "photo pixels must be reproducible"
        );
        assert_ne!(
            first.as_raw(),
            synthesized_photo(W, H, Tint::COOL).as_raw(),
            "the tint must reach the pixels"
        );
        assert_ne!(
            synthesized_photo(W, H, Tint::COOL).as_raw(),
            synthesized_photo(W, H, Tint::WARM).as_raw(),
            "each master tint must be distinct"
        );
        assert_eq!(
            synthesized_photo(W, H, Tint::NEUTRAL).as_raw(),
            &value_noise(W, H, PHOTO_SEED)
                .iter()
                .flat_map(|&value| [value; 3])
                .collect::<Vec<u8>>()[..],
            "the neutral tint must pass the field through untouched"
        );

        // Not flat: the photo has a real tonal spread.
        let mean = first
            .as_raw()
            .iter()
            .map(|&value| value as u64)
            .sum::<u64>()
            / first.as_raw().len() as u64;
        let variance = first
            .as_raw()
            .iter()
            .map(|&value| {
                let delta = i64::from(value) - mean as i64;
                (delta * delta) as u64
            })
            .sum::<u64>()
            / first.as_raw().len() as u64;
        assert!(
            variance > 400,
            "the photo field is nearly flat: variance {variance} (mean {mean})"
        );

        // Coarse structure: 16x16 block means still vary, which the fine noise
        // alone could not cause.
        let mut block_means = Vec::new();
        for block_y in (0..H).step_by(16) {
            for block_x in (0..W).step_by(16) {
                let mut sum = 0u64;
                let mut count = 0u64;
                for y in block_y..(block_y + 16).min(H) {
                    for x in block_x..(block_x + 16).min(W) {
                        sum += u64::from(first.get_pixel(x, y)[0]);
                        count += 1;
                    }
                }
                block_means.push(sum / count);
            }
        }
        let block_mean = block_means.iter().sum::<u64>() / block_means.len() as u64;
        let block_variance = block_means
            .iter()
            .map(|value| {
                let delta = *value as i64 - block_mean as i64;
                (delta * delta) as u64
            })
            .sum::<u64>()
            / block_means.len() as u64;
        assert!(
            block_variance > 400,
            "the photo field has no coarse structure: block-mean variance {block_variance}"
        );

        // One 640x480 photo master per kind: both encoders in the dispatch are
        // exercised, and HEIC determinism is the one that could surprise.
        let image = DynamicImage::ImageRgb8(first.clone());
        for kind in [MasterKind::Heic, MasterKind::Jpeg, MasterKind::Png] {
            let spec = master(kind, W, H, MasterContent::Photo(Tint::DAYLIGHT));
            let one = encode_master(&spec, &image);
            let two = encode_master(&spec, &DynamicImage::ImageRgb8(second.clone()));
            assert!(!one.is_empty(), "{kind:?}: empty master");
            assert_eq!(one, two, "{kind:?}: encoded bytes must be reproducible");
            println!("640x480 {kind:?} photo master: {} bytes", one.len());
        }

        // The scan page is a near-white page with dark rules, and it encodes
        // reproducibly as the JPEG master the recipe uses.
        let scan = scan_page(W, H);
        let scan_twin = scan_page(W, H);
        assert_eq!(scan.as_raw(), scan_twin.as_raw(), "scan pixels");
        let scan_mean = scan
            .as_raw()
            .iter()
            .map(|&value| u64::from(value))
            .sum::<u64>()
            / scan.as_raw().len() as u64;
        assert!(
            scan_mean > 128,
            "a scan page is mostly page, but mean luma is {scan_mean}"
        );
        let scan_spec = master(MasterKind::Jpeg, W, H, MasterContent::Scan);
        let scan_one = encode_master(&scan_spec, &DynamicImage::ImageRgb8(scan));
        let scan_two = encode_master(&scan_spec, &DynamicImage::ImageRgb8(scan_twin));
        assert_eq!(scan_one, scan_two, "JPEG scan bytes must be reproducible");
        println!("640x480 JPEG scan master: {} bytes", scan_one.len());

        // Both screenshot variants: flat RGB panels, and panels over a
        // transparent background whose PNG master keeps its alpha channel.
        for alpha in [false, true] {
            let label = if alpha { "RGBA" } else { "RGB" };
            let shot = screenshot(W, H, alpha);
            let shot_twin = screenshot(W, H, alpha);
            assert_eq!(
                shot.to_rgba8().into_raw(),
                shot_twin.to_rgba8().into_raw(),
                "{label} screenshot pixels"
            );
            assert_eq!(
                shot.color().has_alpha(),
                alpha,
                "{label} screenshot colour type"
            );
            let spec = master(MasterKind::Png, W, H, MasterContent::Screenshot { alpha });
            let one = encode_master(&spec, &shot);
            let two = encode_master(&spec, &shot_twin);
            assert_eq!(one, two, "{label} PNG bytes must be reproducible");
            println!("640x480 {label} PNG master: {} bytes", one.len());
        }
    }

    /// §2: the synthesized photo must compress like a photograph at the JPEG
    /// master's quality 85 — inside 1.5-8 MiB for 12.2 MP. A flat fill would
    /// be tiny and pure noise would be huge, so the band proves both.
    #[test]
    fn scale_synthesized_photo_size_is_realistic() {
        const W: u32 = 4032;
        const H: u32 = 3024;

        let photo = synthesized_photo(W, H, Tint::DAYLIGHT);
        let spec = master(MasterKind::Jpeg, W, H, MasterContent::Photo(Tint::DAYLIGHT));

        let started = Instant::now();
        let bytes = encode_master(&spec, &DynamicImage::ImageRgb8(photo));
        let elapsed = started.elapsed();

        let mib = bytes.len() as f64 / (1024.0 * 1024.0);
        println!(
            "{W}x{H} JPEG quality {JPEG_MASTER_QUALITY}: {} bytes ({mib:.2} MiB) in {:.1} s",
            bytes.len(),
            elapsed.as_secs_f64()
        );

        assert!(
            bytes.len() >= 1_572_864,
            "12 MP JPEG is {} bytes ({mib:.2} MiB), below the 1.5 MiB floor: the photo is flat",
            bytes.len()
        );
        assert!(
            bytes.len() <= 8_388_608,
            "12 MP JPEG is {} bytes ({mib:.2} MiB), above the 8 MiB ceiling: the photo is noise",
            bytes.len()
        );
    }

    /// §2: the recipe is the staff batch — 1,000 slots, 600 HEIC / 300 JPEG /
    /// 100 PNG, seven masters with three at 12.2 MP and 600 of the slots at
    /// that size — and the queue interleaves kinds instead of blocking them.
    #[test]
    fn scale_recipe_is_the_staff_batch() {
        let recipe = Recipe::with_total(RECIPE_SLOTS);
        let slots = recipe.slot_list();

        assert_eq!(RECIPE_SLOTS, 1000, "§2's staff batch is 1,000 slots");
        assert_eq!(recipe.total(), RECIPE_SLOTS);
        assert_eq!(slots.len(), RECIPE_SLOTS);
        assert_eq!(SCALE_RECIPE.len(), 7, "§2 has seven masters");
        assert_eq!(recipe.masters().len(), 7);

        // The table's own totals, and the kind mix that falls out of them.
        let table_slots: usize = SCALE_RECIPE.iter().map(|master| master.copies).sum();
        assert_eq!(table_slots, RECIPE_SLOTS);
        assert_eq!(recipe.counts(), &[200, 200, 200, 200, 100, 60, 40]);
        assert_eq!(recipe.counts().iter().sum::<usize>(), RECIPE_SLOTS);

        let kind_slots = |kind: MasterKind| {
            slots
                .iter()
                .filter(|slot| slot.master().spec.kind == kind)
                .count()
        };
        assert_eq!(kind_slots(MasterKind::Heic), 600);
        assert_eq!(kind_slots(MasterKind::Jpeg), 300);
        assert_eq!(kind_slots(MasterKind::Png), 100);
        assert_eq!(
            kind_slots(MasterKind::Heic)
                + kind_slots(MasterKind::Jpeg)
                + kind_slots(MasterKind::Png),
            RECIPE_SLOTS
        );

        // Three masters at 4032x3024, and 600 of the 1,000 slots at that size.
        let at = |width: u32, height: u32| {
            slots
                .iter()
                .filter(|slot| {
                    let spec = &slot.master().spec;
                    spec.width == width && spec.height == height
                })
                .count()
        };
        let twelve_megapixel_masters = SCALE_RECIPE
            .iter()
            .filter(|master| master.spec.width == 4032 && master.spec.height == 3024)
            .count();
        assert_eq!(twelve_megapixel_masters, 3, "a, b, and d are 12.2 MP");
        assert_eq!(at(4032, 3024), 600);
        assert_eq!(at(3264, 2448), 200, "photo-c's 8.0 MP slots");

        // Both PNG variants: 8-bit RGB and alpha-carrying RGBA.
        let png_contents: Vec<MasterContent> = SCALE_RECIPE
            .iter()
            .filter(|master| master.spec.kind == MasterKind::Png)
            .map(|master| master.spec.content)
            .collect();
        assert_eq!(png_contents.len(), 2);
        assert!(png_contents.contains(&MasterContent::Screenshot { alpha: false }));
        assert!(png_contents.contains(&MasterContent::Screenshot { alpha: true }));

        // Names are unique, zero-padded, in queue order, and carry the
        // master's extension.
        let names: Vec<&str> = slots.iter().map(|slot| slot.name.as_str()).collect();
        let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "slot names must be unique");
        for (index, slot) in slots.iter().enumerate() {
            assert_eq!(slot.number, index + 1);
            assert_eq!(
                slot.name,
                format!(
                    "img-{:04}.{}",
                    index + 1,
                    slot.master().spec.kind.extension()
                ),
                "slot {} must be the next zero-padded name",
                index + 1
            );
        }
        assert_eq!(names.first().copied(), Some("img-0001.heic"));
        assert_eq!(names.last().copied(), Some("img-1000.heic"));

        // Interleaved, not blocked: every window of ten consecutive slots holds
        // all three kinds, and no kind runs longer than three slots.
        for window in slots.windows(10) {
            let kinds: std::collections::HashSet<&str> = window
                .iter()
                .map(|slot| slot.master().spec.kind.label())
                .collect();
            assert_eq!(
                kinds.len(),
                3,
                "a window of ten slots is missing a kind: {:?}",
                window
                    .iter()
                    .map(|slot| slot.name.as_str())
                    .collect::<Vec<_>>()
            );
        }
        let mut longest_run = 1;
        let mut run = 1;
        for pair in slots.windows(2) {
            if pair[0].master().spec.kind == pair[1].master().spec.kind {
                run += 1;
                longest_run = longest_run.max(run);
            } else {
                run = 1;
            }
        }
        assert!(longest_run <= 3, "kinds are blocked: run of {longest_run}");

        println!("first 15 slots of the staff batch:");
        for slot in slots.iter().take(15) {
            println!(
                "  {} -> {} ({:?} {}x{})",
                slot.name,
                slot.master().spec.name,
                slot.master().spec.kind,
                slot.master().spec.width,
                slot.master().spec.height
            );
        }

        // The short-run hook keeps the mix and reaches every master.
        let short = Recipe::with_total(14);
        assert_eq!(short.total(), 14);
        assert_eq!(short.counts().iter().sum::<usize>(), 14);
        assert_eq!(short.slot_list().len(), 14);
        let short_masters: std::collections::HashSet<usize> = short
            .slot_list()
            .iter()
            .map(|slot| slot.master_index)
            .collect();
        assert_eq!(
            short_masters.len(),
            SCALE_RECIPE.len(),
            "a 14-slot run must exercise every master"
        );
        assert_eq!(Recipe::with_total(200).counts().iter().sum::<usize>(), 200);

        // The marker records the recipe, not the pixels.
        let marker = recipe.marker();
        assert_eq!(marker.version, SCALE_RECIPE_VERSION);
        assert_eq!(marker.total, RECIPE_SLOTS);
        assert_eq!(marker.slots_in_200, RECIPE_SLOTS_200);
        assert_eq!(marker.masters.len(), SCALE_RECIPE.len());
        assert_eq!(
            marker
                .masters
                .iter()
                .map(|master| master.copies)
                .collect::<Vec<_>>(),
            vec![200, 200, 200, 200, 100, 60, 40]
        );
        assert_eq!(
            (marker.masters[0].width, marker.masters[0].height),
            (4032, 3024)
        );
        assert_eq!(marker.masters[0].kind, "heic");
        assert_eq!(marker.masters[3].kind, "jpeg");
        assert_eq!(marker.masters[6].kind, "png");
        // A changed total is a different marker, so a stale batch is rebuilt.
        assert_ne!(Recipe::with_total(14).marker(), marker);
    }

    fn batch_fingerprints(files: &[BatchFile]) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
        fingerprint_paths(files.iter().map(|file| file.path.clone()))
    }

    /// The same queue's copies in `batch-200/`, so the reuse proof covers both
    /// batches rather than only `batch/`.
    fn batch_200_fingerprints(
        files: &[BatchFile],
        dir: &Path,
    ) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
        fingerprint_paths(files.iter().map(|file| {
            dir.join(
                file.path
                    .file_name()
                    .unwrap_or_else(|| panic!("{} has no file name", file.path.display())),
            )
        }))
    }

    fn fingerprint_paths(
        paths: impl Iterator<Item = PathBuf>,
    ) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
        paths
            .map(|path| {
                let meta = std::fs::metadata(&path)
                    .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
                let modified = meta
                    .modified()
                    .unwrap_or_else(|err| panic!("{} mtime: {err}", path.display()));
                (path, meta.len(), modified)
            })
            .collect()
    }

    /// §2's reuse contract, at 14 slots in a tempdir: the first call writes
    /// both batches and the marker, the second reuses them untouched, and a
    /// disagreeing marker forces a rewrite.
    #[test]
    fn scale_batch_reuses_its_marker_and_rebuilds_on_disagreement() {
        const TOTAL: usize = 14;

        let root = tempfile::tempdir().expect("a tempdir for the scale root");
        let paths = ScalePaths {
            root: root.path().join(SCALE_ROOT_NAME),
            allow_tmpfs: true,
        };

        let started = Instant::now();
        let first = ensure_batch(&paths, TOTAL);
        let built = started.elapsed();
        assert!(!first.reused, "the first call must build the batch");
        assert!(
            paths.sentinel_path().is_file(),
            "the first call must claim the root with {SCALE_SENTINEL}"
        );
        println!(
            "14-slot build (debug profile): {:.1} s",
            built.as_secs_f64()
        );
        assert_eq!(first.root, paths.root);
        assert_eq!(first.masters_dir, paths.masters_dir());
        assert_eq!(first.batch_dir, paths.batch_dir());
        assert_eq!(first.batch_200_dir, paths.batch_200_dir());
        assert_eq!(first.marker_path, paths.marker_path());

        let batch_files = count_slot_files(&first.batch_dir);
        let batch_200_files = count_slot_files(&first.batch_200_dir);
        assert_eq!((batch_files, batch_200_files), (14, 14));
        println!("{batch_files} files in batch/, {batch_200_files} in batch-200/");

        assert_eq!(first.marker.version, SCALE_RECIPE_VERSION);
        assert_eq!(first.marker.total, TOTAL);
        assert_eq!(first.marker.slots_in_200, TOTAL);
        assert!(
            first.marker_path.exists(),
            "batch/recipe.json must be written"
        );

        // The queue is the recipe's: named, ordered, kind-mixed, and every
        // master reached.
        assert_eq!(first.files.len(), TOTAL);
        assert_eq!(first.files_200.len(), TOTAL);
        for (index, file) in first.files.iter().enumerate() {
            assert_eq!(file.number, index + 1);
            assert_eq!(
                file.path.file_name().unwrap().to_string_lossy(),
                format!("img-{:04}.{}", index + 1, file.kind().extension())
            );
            assert!(file.path.is_file(), "{} missing", file.path.display());
            assert!(
                first
                    .batch_200_dir
                    .join(file.path.file_name().unwrap())
                    .is_file(),
                "{} has no batch-200/ copy",
                file.path.display()
            );
        }
        let masters_used: std::collections::HashSet<&str> =
            first.files.iter().map(|file| file.master()).collect();
        assert_eq!(masters_used.len(), SCALE_RECIPE.len());
        assert!(
            first
                .files
                .iter()
                .any(|file| file.kind() == MasterKind::Png),
            "the 14-slot run must carry a PNG slot"
        );

        // Copies, not hardlinks: each input has its own inode.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            for file in &first.files {
                let master = first.masters_dir.join(file.master());
                let copied = std::fs::metadata(&file.path).expect("batch file");
                let source = std::fs::metadata(&master).expect("master file");
                assert_ne!(
                    copied.ino(),
                    source.ino(),
                    "{} must be a copy, not a hardlink",
                    file.path.display()
                );
            }
        }

        // A second call with the same recipe reuses everything, untouched.
        let before = batch_fingerprints(&first.files);
        let before_200 = batch_200_fingerprints(&first.files, &first.batch_200_dir);
        let marker_before = std::fs::read(&first.marker_path).expect("marker");
        let second = ensure_batch(&paths, TOTAL);
        assert!(second.reused, "an agreeing marker must be reused");
        assert_eq!(
            batch_fingerprints(&second.files),
            before,
            "a reused batch must not be rewritten"
        );
        assert_eq!(
            batch_200_fingerprints(&second.files, &second.batch_200_dir),
            before_200,
            "a reused batch-200/ must not be rewritten"
        );
        assert_eq!(
            count_slot_files(&second.batch_200_dir),
            TOTAL,
            "the 200 prefix must survive reuse"
        );
        assert_eq!(
            std::fs::read(&second.marker_path).expect("marker"),
            marker_before
        );

        // Windows `std::fs::copy` preserves mtime, so prove the rewrite by
        // content: corrupt the copies and require the rebuild to restore them.
        let first_name = first.files[0]
            .path
            .file_name()
            .expect("the first batch file has a name")
            .to_os_string();
        let first_batch_200 = first.batch_200_dir.join(&first_name);
        let original_batch = std::fs::read(&first.files[0].path).expect("original batch file");
        let original_batch_200 = std::fs::read(&first_batch_200).expect("original batch-200 file");
        std::fs::write(&first.files[0].path, b"tampered").expect("tamper with the batch file");
        std::fs::write(&first_batch_200, b"tampered-200").expect("tamper with the batch-200 file");

        // Disagree with the marker: the batches are rebuilt from the masters.
        let mut marker: serde_json::Value =
            serde_json::from_str(&String::from_utf8(marker_before.clone()).expect("utf-8 marker"))
                .expect("the marker is JSON");
        marker["version"] = serde_json::Value::String("stale-recipe".into());
        std::fs::write(
            &first.marker_path,
            serde_json::to_string_pretty(&marker).expect("re-encode"),
        )
        .expect("tamper with the marker");
        std::thread::sleep(Duration::from_millis(20));

        let third = ensure_batch(&paths, TOTAL);
        assert!(!third.reused, "a disagreeing marker must force a rebuild");
        assert_eq!(third.marker.version, SCALE_RECIPE_VERSION);
        assert_eq!(
            (
                count_slot_files(&third.batch_dir),
                count_slot_files(&third.batch_200_dir)
            ),
            (14, 14)
        );
        assert_eq!(
            std::fs::read(&third.marker_path).expect("marker"),
            marker_before,
            "the rebuild must restore the marker the recipe describes"
        );
        assert_eq!(
            std::fs::read(&third.files[0].path).expect("rebuilt batch file"),
            original_batch,
            "a rebuild must rewrite the batch files from the masters"
        );
        let rebuilt_batch_200 = third.batch_200_dir.join(&first_name);
        assert_eq!(
            std::fs::read(&rebuilt_batch_200).expect("rebuilt batch-200 file"),
            original_batch_200,
            "a rebuild must rewrite the batch-200 files from the masters"
        );
    }

    /// S1: a root that already holds `batch/` and `out-*` but has no sentinel is
    /// not the harness's. Both foreign files must survive a refused run, so a
    /// `HIC_SCALE_DIR` pointed at someone's data directory cannot delete it.
    #[test]
    fn scale_root_refuses_foreign_batch_and_output_without_the_sentinel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(SCALE_ROOT_NAME);
        std::fs::create_dir_all(root.join("batch")).expect("foreign batch");
        std::fs::write(root.join("batch/keepme"), b"foreign batch").expect("foreign file");
        std::fs::create_dir_all(root.join("out-1000")).expect("foreign output");
        std::fs::write(root.join("out-1000/keepme"), b"foreign output").expect("foreign file");

        let paths = ScalePaths {
            root: root.clone(),
            allow_tmpfs: true,
        };
        paths
            .ensure_usable()
            .expect("the root's shape is fine; ownership is what is missing");
        let refused = paths
            .ensure_owned()
            .expect_err("a root without the sentinel must be refused");
        assert!(refused.contains(SCALE_SENTINEL), "{refused}");
        assert!(refused.contains(&root.display().to_string()), "{refused}");

        let panicked =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ensure_batch(&paths, 2)));
        assert!(
            panicked.is_err(),
            "ensure_batch must refuse the unmarked root"
        );

        assert_eq!(
            std::fs::read(root.join("batch/keepme")).expect("foreign batch survived"),
            b"foreign batch"
        );
        assert_eq!(
            std::fs::read(root.join("out-1000/keepme")).expect("foreign output survived"),
            b"foreign output"
        );
        assert!(
            !paths.sentinel_path().exists(),
            "a refused root must not be adopted by writing the sentinel"
        );
    }

    /// S1: a leaf name other than `hic-scale` is refused by the shape guard, so
    /// `HIC_SCALE_DIR=$HOME` can never reach the batch cleanup.
    #[test]
    fn scale_root_refuses_a_leaf_name_that_is_not_the_harness_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("not-mine");
        std::fs::create_dir_all(root.join("batch")).expect("foreign batch");
        std::fs::write(root.join("batch/keepme"), b"foreign batch").expect("foreign file");

        let paths = ScalePaths {
            root: root.clone(),
            allow_tmpfs: true,
        };
        let refused = paths
            .ensure_usable()
            .expect_err("a foreign leaf name is refused");
        assert!(refused.contains(SCALE_ROOT_NAME), "{refused}");
        assert!(
            paths.ensure_owned().is_err(),
            "ownership also refuses a foreign leaf name"
        );

        let panicked =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ensure_batch(&paths, 2)));
        assert!(
            panicked.is_err(),
            "ensure_batch must refuse the foreign root"
        );
        assert_eq!(
            std::fs::read(root.join("batch/keepme")).expect("foreign batch survived"),
            b"foreign batch"
        );
        assert!(!root.join(SCALE_SENTINEL).exists());
    }

    /// First use claims the root and writes the sentinel once; a second call
    /// reuses it untouched, so repeated runs do not need a manual marker.
    #[test]
    fn scale_root_is_claimed_on_first_use_and_reused_afterwards() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(SCALE_ROOT_NAME);
        let paths = ScalePaths {
            root: root.clone(),
            allow_tmpfs: true,
        };
        assert!(!root.exists(), "the root must not exist before first use");

        paths.ensure_owned().expect("first use creates the root");
        assert!(root.is_dir(), "the root must be created");
        assert!(
            paths.sentinel_path().is_file(),
            "first use must write {SCALE_SENTINEL}"
        );
        let first = std::fs::read_to_string(paths.sentinel_path()).expect("sentinel");

        paths.ensure_owned().expect("repeated use is allowed");
        assert_eq!(
            std::fs::read_to_string(paths.sentinel_path()).expect("sentinel"),
            first,
            "a repeated call must not rewrite the sentinel"
        );
    }

    /// X1/S1 at the delete site: an `out-*` under an unmarked root survives, and
    /// one under a marked root is recreated empty.
    #[test]
    fn scale_output_reset_refuses_a_root_without_the_sentinel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(SCALE_ROOT_NAME);
        let out = root.join("out-1000");
        std::fs::create_dir_all(&out).expect("foreign output");
        std::fs::write(out.join("keepme"), b"foreign output").expect("foreign file");

        let refused = reset_output(&out).expect_err("an unmarked root must not be reset");
        assert!(refused.contains(SCALE_SENTINEL), "{refused}");
        assert_eq!(
            std::fs::read(out.join("keepme")).expect("foreign output survived"),
            b"foreign output"
        );

        std::fs::write(root.join(SCALE_SENTINEL), b"test root\n").expect("sentinel");
        reset_output(&out).expect("an owned root's output is recreated");
        assert!(out.is_dir());
        assert!(
            !out.join("keepme").exists(),
            "an owned output folder is cleared before the phase"
        );
    }

    /// The driver's end-of-run cleanup wiring: the same `cleanup_outputs` call
    /// removes every phase's `out-*` folder under a marked root, and it refuses
    /// an unmarked root without removing anything. Cheap: no batch or phase is
    /// built, only the three output folders the driver would leave behind.
    #[test]
    fn scale_end_of_run_cleanup_wiring_removes_outputs_under_a_marked_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(SCALE_ROOT_NAME);
        let outs: Vec<PathBuf> = ["out-200", "out-1000", "out-cancel"]
            .iter()
            .map(|name| root.join(name))
            .collect();
        for out in &outs {
            std::fs::create_dir_all(out).expect("output folder");
            std::fs::write(out.join("img-0001.jpg"), b"output").expect("output file");
        }
        let refs: Vec<&Path> = outs.iter().map(PathBuf::as_path).collect();

        // No sentinel: the shared cleanup refuses and every tree survives.
        let refused = cleanup_outputs(&refs).expect_err("an unmarked root must not be cleaned");
        assert!(refused.contains(SCALE_SENTINEL), "{refused}");
        for out in &outs {
            assert!(
                out.join("img-0001.jpg").is_file(),
                "{} must survive a refused cleanup",
                out.display()
            );
        }

        // Marked: the driver's cleanup path removes all three.
        std::fs::write(root.join(SCALE_SENTINEL), b"test root\n").expect("sentinel");
        cleanup_outputs(&refs).expect("a marked root's outputs are removed");
        for out in &outs {
            assert!(
                !out.exists(),
                "{} must be gone after the end-of-run cleanup",
                out.display()
            );
        }
    }

    /// The disk guard: tmpfs needs the opt-in, and no root inside the
    /// repository is accepted — including through a symlink or before the
    /// directory exists.
    #[test]
    fn scale_paths_guard_refuses_tmpfs_and_the_repository() {
        for filesystem in [Some("ext4"), Some("btrfs"), Some("xfs"), None] {
            assert!(
                refuse_tmpfs(filesystem).is_ok(),
                "{filesystem:?} is a real or unknown filesystem"
            );
        }
        let refused = refuse_tmpfs(Some("tmpfs")).expect_err("tmpfs is refused");
        assert!(refused.contains(SCALE_ALLOW_TMPFS_ENV), "{refused}");
        assert!(refuse_tmpfs(Some("ramfs")).is_err());

        let dir = tempfile::tempdir().expect("tempdir");
        let repository = dir.path().join("repo");
        std::fs::create_dir_all(repository.join("src-tauri")).expect("repo tree");

        assert!(refuse_inside_repository(&repository.join("scale"), &repository).is_err());
        assert!(refuse_inside_repository(&repository, &repository).is_err());
        assert!(
            refuse_inside_repository(&repository.join("not/yet/created"), &repository).is_err(),
            "a root that does not exist yet is judged by its parent"
        );
        assert!(refuse_inside_repository(&dir.path().join("elsewhere"), &repository).is_ok());
        assert!(
            refuse_inside_repository(&dir.path().join("repo2"), &repository).is_ok(),
            "a sibling with the repository's prefix is not inside it"
        );

        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&repository, &link).expect("symlink");
            assert!(
                refuse_inside_repository(&link.join("scale"), &repository).is_err(),
                "a symlink into the repository must not slip past the guard"
            );
        }
    }

    /// The production anchor: the checkout root production derives from
    /// `CARGO_MANIFEST_DIR` (its nearest `.git` ancestor). A root anywhere in
    /// that checkout — the repository root itself, or a sibling of the crate —
    /// is refused, a cache directory outside it is accepted, and a relative
    /// root is refused outright.
    #[test]
    fn scale_paths_guard_refuses_the_real_repository_anchor() {
        let anchor = repository_root();
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let nearest_git = manifest.ancestors().find(|dir| dir.join(".git").exists());

        // Follow whichever anchor production resolved, so the test means the
        // same thing in a git checkout (`.git` above the crate) and in a
        // packaged source tree (no `.git` anywhere above it).
        match nearest_git {
            Some(git_root) => {
                assert_eq!(
                    anchor.as_path(),
                    git_root,
                    "the guard must anchor on the nearest .git ancestor"
                );
                if git_root != manifest {
                    assert_ne!(
                        anchor.as_path(),
                        manifest,
                        "the checkout root, not the crate directory, is the anchor"
                    );
                }
            }
            None => assert_eq!(
                anchor.as_path(),
                manifest,
                "without a .git ancestor the crate subtree is the fallback anchor"
            ),
        }

        for root in [
            anchor.clone(),
            anchor.join("bench"),
            anchor.join("docs/scale"),
            anchor.join(".ssc/scale"),
            manifest.to_path_buf(),
            manifest.join("target/scale"),
            manifest.join("not/yet/created"),
        ] {
            assert!(
                refuse_inside_repository(&root, &anchor).is_err(),
                "{} is inside the checkout and must be refused",
                root.display()
            );
            let refused = ScalePaths {
                root,
                allow_tmpfs: true,
            }
            .ensure_usable()
            .expect_err("the production guard must refuse a root inside the checkout");
            assert!(refused.contains("inside the repository"), "{refused}");
        }

        let outside = tempfile::tempdir().expect("a cache directory outside the checkout");
        assert!(
            refuse_inside_repository(outside.path(), &anchor).is_ok(),
            "{} is outside {}",
            outside.path().display(),
            anchor.display()
        );
        ScalePaths {
            root: outside.path().join(SCALE_ROOT_NAME),
            allow_tmpfs: true,
        }
        .ensure_usable()
        .expect("a cache directory outside the checkout is usable");

        for relative in [
            Path::new("scale"),
            Path::new("bench/scale"),
            Path::new("./scale"),
        ] {
            let refused = refuse_relative_root(relative).expect_err("a relative root is refused");
            assert!(refused.contains(SCALE_DIR_ENV), "{refused}");
            let refused = ScalePaths {
                root: relative.to_path_buf(),
                allow_tmpfs: true,
            }
            .ensure_usable()
            .expect_err("a relative root is refused before any lookup");
            assert!(refused.contains("absolute"), "{refused}");
        }
    }

    /// The first tmpfs mount point that exists as a directory, so the symlink
    /// test has a real tmpfs target wherever the tempdir happens to live.
    fn tmpfs_mount_point(mounts: &str) -> Option<PathBuf> {
        mounts
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let _device = fields.next()?;
                let mount_point = PathBuf::from(unescape_mount(fields.next()?));
                let filesystem = fields.next()?;
                (filesystem == "tmpfs").then_some(mount_point)
            })
            .find(|mount_point| mount_point.is_dir())
    }

    /// The filesystem guard judges the resolved root: a symlink from a tempdir
    /// onto tmpfs — and a root that does not exist yet below it — is refused,
    /// where the raw path would have been credited with the tempdir's own
    /// filesystem.
    #[cfg(unix)]
    #[test]
    fn scale_paths_guard_resolves_a_symlinked_root_before_the_filesystem_lookup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        let Some(tmpfs) = tmpfs_mount_point(&mounts) else {
            eprintln!("no tmpfs mount point on this machine; the symlink proof has no target");
            return;
        };

        let link = dir.path().join("cache");
        std::os::unix::fs::symlink(&tmpfs, &link).expect("symlink onto tmpfs");
        assert_eq!(
            mount_filesystem(&link).as_deref(),
            Some("tmpfs"),
            "{} reaches {}, so the root is tmpfs however the path is spelled",
            link.display(),
            tmpfs.display()
        );
        assert_eq!(
            mount_filesystem(&link.join("hic-scale")).as_deref(),
            Some("tmpfs"),
            "a root that does not exist yet is judged by its existing parent"
        );

        let refused = ScalePaths {
            root: link.clone(),
            allow_tmpfs: false,
        }
        .ensure_usable()
        .expect_err("a root on tmpfs needs the opt-in");
        assert!(refused.contains(SCALE_ALLOW_TMPFS_ENV), "{refused}");
        ScalePaths {
            root: link.join(SCALE_ROOT_NAME),
            allow_tmpfs: true,
        }
        .ensure_usable()
        .expect("the opt-in accepts a tmpfs root");

        // Two links in one directory: an unresolved textual match would credit
        // both with the directory's filesystem, so two different answers prove
        // the guard resolved them before the lookup.
        let checkout = repository_root();
        if mount_filesystem(&checkout).as_deref() == Some("tmpfs") {
            eprintln!("the checkout is on tmpfs here; the two-link proof needs a real disk");
            return;
        }
        let real = dir.path().join("checkout");
        std::os::unix::fs::symlink(&checkout, &real).expect("symlink onto the checkout");
        assert_eq!(mount_filesystem(&real), mount_filesystem(&checkout));
        assert_ne!(
            mount_filesystem(&link),
            mount_filesystem(&real),
            "{} and {} live in one directory; only a resolved lookup tells them apart",
            tmpfs.display(),
            checkout.display()
        );
    }

    /// A small real PNG fixture: big enough to be mapped and timed, small enough
    /// that the test stays cheap.
    fn scale_png(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        let image = RgbImage::from_fn(width, height, |x, y| {
            Rgb([
                (x % 256) as u8,
                (y % 256) as u8,
                ((x * 7 + y * 3) % 256) as u8,
            ])
        });
        image.save(&path).expect("write a png fixture");
        path
    }

    /// §1 decision 2: the measured protocol is JPEG at Balanced, no cap, no
    /// overwrite, into the run's output folder.
    #[test]
    fn scale_settings_are_the_staff_protocol() {
        let protocol = settings(Path::new("/tmp/hic-scale/out-1000"));
        assert_eq!(protocol.format, OutputFormat::Jpeg);
        assert_eq!(protocol.quality, Quality::Balanced);
        assert_eq!(protocol.max_dimension, None);
        assert_eq!(
            protocol.output_dir.as_deref(),
            Some("/tmp/hic-scale/out-1000")
        );
        assert!(!protocol.overwrite);
    }

    /// `timed` must return the closure's value and report a span that includes
    /// real work.
    #[test]
    fn scale_timed_returns_the_closure_value_and_its_duration() {
        let (value, elapsed) = timed(|| 41 + 1);
        assert_eq!(value, 42);
        assert!(
            elapsed <= Duration::from_secs(5),
            "an instant closure cannot take {elapsed:?}"
        );

        let (value, elapsed) = timed(|| {
            std::thread::sleep(Duration::from_millis(30));
            "done"
        });
        assert_eq!(value, "done");
        assert!(
            elapsed >= Duration::from_millis(20),
            "a 30 ms closure must show in the span, saw {elapsed:?}"
        );
    }

    /// §5: eviction advises every path, samples a bounded subset, and reports a
    /// share that really came from `mincore` over mapped files.
    #[cfg(target_os = "linux")]
    #[test]
    fn scale_evict_reports_the_resident_share() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths: Vec<PathBuf> = (0..5)
            .map(|index| scale_png(dir.path(), &format!("evict-{index}.png"), 96, 96))
            .collect();

        let report = evict(&paths);
        println!(
            "eviction: attempted {}, failed {}, sampled {}, resident share {}",
            report.attempted,
            report.failed,
            report.sample.len(),
            report.resident_share.map_or_else(
                || "unknown".to_string(),
                |share| format!("{:.1}%", share * 100.0)
            )
        );

        assert_eq!(
            report.attempted,
            paths.len(),
            "every queued path must have its advice attempted"
        );
        assert_eq!(
            report.sample.len(),
            paths.len(),
            "a five-file run fits inside the sample"
        );
        assert!(report.failed <= report.attempted);
        // The share is what the kernel reports, not what we hoped: on a tmpfs
        // root the pages are the file itself, so a high share is the honest
        // answer and the driver records the run as warm-partial, never cold.
        let share = report
            .resident_share
            .expect("real files can be mapped read-only and asked of mincore");
        assert!(
            (0.0..=1.0).contains(&share),
            "a resident share is a fraction of pages, got {share}"
        );

        assert_eq!(
            resident_share(&[]),
            None,
            "an empty sample is unknown, never a cold cache"
        );
        assert!(
            eviction_sample(&paths).len() <= EVICTION_SAMPLE,
            "the sample is capped at {EVICTION_SAMPLE}"
        );
    }

    /// §3 step 5: one thumbnail per file, four requests in flight, every call
    /// `Ok`, with a wall clock and a per-thumbnail mean that are not zero.
    #[cfg(target_os = "linux")]
    #[test]
    fn scale_readiness_times_three_thumbnails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let files: Vec<PathBuf> = (0..3)
            .map(|index| scale_png(dir.path(), &format!("thumb-{index}.png"), 320, 240))
            .collect();

        let readiness = measure_readiness(&files, 4);
        println!("readiness: {}", readiness.describe());

        assert_eq!(readiness.files, 3);
        assert_eq!(readiness.threads, 4, "the app's pump is four wide");
        assert!(
            readiness.wall > Duration::ZERO,
            "a real phase takes time, got {:?}",
            readiness.wall
        );
        assert!(
            readiness.mean > Duration::ZERO,
            "a real thumbnail takes time, got {:?}",
            readiness.mean
        );
        assert!(
            readiness.all_ok,
            "every fixture thumbnail must decode, {} failed",
            readiness.failures
        );
        assert_eq!(readiness.failures, 0);
        assert!(
            readiness.max_in_flight >= 1 && readiness.max_in_flight <= 4,
            "the pump must respect its width, peak {}",
            readiness.max_in_flight
        );

        // An unsupported file is a per-request error, not a collapsed phase.
        let broken = dir.path().join("not-an-image.txt");
        std::fs::write(&broken, b"not an image").expect("write the bad file");
        let failed = measure_readiness(&[files[0].clone(), broken], 2);
        assert!(!failed.all_ok);
        assert_eq!(failed.failures, 1);
    }

    /// The pump's width is exact, not approximate: with as many items as threads
    /// and a barrier of that width, every worker must be mid-request for the
    /// barrier to release. A pool that ran wider or narrower would deadlock or
    /// never reach the barrier.
    #[cfg(target_os = "linux")]
    #[test]
    fn scale_readiness_pump_runs_exactly_threads_in_flight() {
        use std::sync::Barrier;

        const WIDTH: usize = 4;
        let barrier = Barrier::new(WIDTH);
        let pumped = pump(WIDTH, WIDTH, |_index| {
            barrier.wait();
            std::thread::sleep(Duration::from_millis(5));
        });

        assert_eq!(pumped.results.len(), WIDTH);
        assert_eq!(
            pumped.max_in_flight, WIDTH,
            "the pump must have all {WIDTH} requests in flight at once, peak {}",
            pumped.max_in_flight
        );
        assert!(pumped.wall > Duration::ZERO);
    }

    // ── §3 measurement driver ───────────────────────────────────────────────
    //
    // One ignored test runs the whole protocol in one process, in order: the
    // 200-image run, the 1,000-image run, the cancellation run at half, readiness
    // over the batch, and the estimate. Every phase is a small helper below; the
    // numbers are printed as Markdown and the structural invariants always
    // assert, whether or not `HIC_SCALE_ENFORCE` turns the verdicts into
    // assertions.

    /// The pool width `convert_all` will use for this batch. There is one
    /// implementation of the arithmetic, `crate::convert::worker_count`, and the
    /// driver calls it directly: no clamps live here to drift from production.
    /// The driver measures JPEG output (the staff protocol), so the gate-share
    /// denominator on this eight-core machine is four — the conversion pool's
    /// width, not a hardcoded number and not the CPU count.
    fn conversion_workers(cores: usize, settings: &ConvertSettings) -> usize {
        crate::convert::worker_count(settings.format, cores)
    }

    /// The gate-wait share is divided by the worker count, so that count must be
    /// the one `convert_all` really runs. `conversion_workers` holds no
    /// arithmetic, so this loop's expected values come from the production
    /// function itself: if anyone forks the clamps back into the driver, the
    /// two sides diverge on at least one core count and the test fails.
    ///
    /// The equality loop alone cannot notice a change to the real clamps (both
    /// sides are the same function), so the anchors below pin the reference
    /// machine's measured JPEG width, its HEIC width, both caps, both floors,
    /// and the HEIC base rate below the cap. Specifically: HEIC at 11 is a point
    /// where `/5` diverges from `/6` (2 against 1), HEIC at 12 and 18 are where
    /// `/7` diverges from `/6`, and one core on JPEG plus three on HEIC are
    /// where a floor of 0 diverges from a floor of 1. A driver-side fork fails
    /// the loop above.
    #[test]
    fn scale_conversion_workers_match_the_convert_pool() {
        let jpeg = settings(Path::new("/tmp/hic-scale/out-1000"));
        assert_eq!(jpeg.format, OutputFormat::Jpeg);
        let heic = ConvertSettings {
            format: OutputFormat::Heic,
            ..settings(Path::new("/tmp/hic-scale/out-1000"))
        };

        for cores in 1..=32 {
            assert_eq!(
                conversion_workers(cores, &jpeg),
                crate::convert::worker_count(OutputFormat::Jpeg, cores),
                "JPEG output on {cores} logical CPUs"
            );
            assert_eq!(
                conversion_workers(cores, &heic),
                crate::convert::worker_count(OutputFormat::Heic, cores),
                "HEIC output on {cores} logical CPUs"
            );
        }

        // The reference machine's widths: `(8 / 2).clamp(1, 6)` = 4 for the
        // measured JPEG pool and `(8 / 6).clamp(1, 3)` = 1 for HEIC.
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Jpeg, REFERENCE_CORES),
            REFERENCE_CORES / 2,
            "the measured JPEG pool on the reference machine"
        );
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, REFERENCE_CORES),
            1,
            "the HEIC pool on the reference machine"
        );
        // Both caps, reached well before 32 CPUs: the top of each clamp.
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Jpeg, 32),
            6,
            "the JPEG pool cap"
        );
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, 32),
            3,
            "the HEIC pool cap"
        );
        // Both floors: fewer CPUs than the base rate must still give one worker.
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Jpeg, 1),
            1,
            "the JPEG pool floor"
        );
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, 3),
            1,
            "the HEIC pool floor"
        );
        // The HEIC base rate below the cap. At 11, `/5` would give 2; at 12 and
        // 18, `/7` would give 1 and 2.
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, 11),
            1,
            "the HEIC base rate below the cap (11)"
        );
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, 12),
            2,
            "the HEIC base rate below the cap (12)"
        );
        assert_eq!(
            crate::convert::worker_count(OutputFormat::Heic, 18),
            3,
            "the HEIC base rate at the cap boundary (18)"
        );
    }

    /// §3: the whole measurement protocol, in one process and one test. Ignored
    /// because it takes minutes and generates gigabytes; the verify command runs
    /// it deliberately with `--ignored --nocapture --test-threads=1`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "measures the 200/1,000-image batch: run it deliberately with --ignored --nocapture --test-threads=1"]
    fn scale_measurements() {
        measurement::run();
    }

    /// §3's phases, their timing, and the report. `unsafe` here is limited to
    /// `statvfs` for the disk line; the rest of the driver is safe code.
    #[cfg(target_os = "linux")]
    mod measurement {
        use super::*;

        use crate::convert::{ConvertItem, FileOutcome, convert_all, metrics};
        use crate::estimate::EstimateItem;
        use crate::scan::SourceFile;

        /// The app keeps four thumbnail requests in flight (§3 step 5).
        const READINESS_THREADS: usize = 4;

        /// One timed conversion phase: the wall clock and scan span from §3, the
        /// test-only phase counters, and the structural facts the driver asserts.
        ///
        /// §7 (finding N2): the scan reads every HEIC file in full, so the cache
        /// reading that describes the conversion has to be taken after the scan.
        /// `scan_eviction` is the reading before the scan (the scan's own cache
        /// state) and `eviction` is the reading immediately before `convert_all`
        /// (the conversion's cache state). Both are printed, never merged.
        struct Phase {
            files: usize,
            wall: Duration,
            scan: Duration,
            /// How long the post-scan eviction and mincore probe took. Outside
            /// `wall`, which is timed work only.
            eviction_span: Duration,
            /// `convert_all`'s span, timed on its own after the probe.
            conversion: Duration,
            metrics: metrics::Metrics,
            workers: usize,
            peak_rss: Option<u64>,
            rss_seed: u64,
            /// The cache state at scan start (before the scan read anything).
            scan_eviction: EvictionReport,
            /// The cache state at conversion start, taken after the scan.
            eviction: EvictionReport,
            /// The scan's own rows, so the estimate phase reads the same result
            /// the conversion did instead of re-deriving dimensions.
            source_files: Vec<SourceFile>,
        }

        /// What the cancellation run observed (§3 steps 4 and decision 8).
        struct Cancellation {
            total: usize,
            cancel_at: usize,
            prefix: usize,
            drain: Duration,
            wall: Duration,
            outputs: usize,
            eviction: EvictionReport,
        }

        pub(super) fn run() {
            let started = Instant::now();

            let paths = ScalePaths::resolve()
                .unwrap_or_else(|err| panic!("the scale root is not usable: {err}"));
            let total = env_total();
            let enforcing = env_flag(SCALE_ENFORCE_ENV);
            let keep = env_flag(SCALE_KEEP_ENV);
            assert!(
                total >= 2,
                "{SCALE_TOTAL_ENV}={total} is too small: the cancellation phase cancels at half \
                 and asserts 0 < k < total"
            );

            // §3 step 1: both batches are built once and reused. Generation is
            // setup, never part of a timed phase.
            let batch = ensure_batch(&paths, total);
            let setup = started.elapsed();

            let fingerprint = MachineFingerprint::read(&paths.root);
            let filesystem = fingerprint.filesystem.clone();
            let tmpfs = matches!(filesystem.as_str(), "tmpfs" | "ramfs");
            let reduced = total < RECIPE_SLOTS;

            let batch_files: Vec<PathBuf> =
                batch.files.iter().map(|file| file.path.clone()).collect();
            let batch_200_files: Vec<PathBuf> = batch
                .files_200
                .iter()
                .map(|file| file.path.clone())
                .collect();
            let out_200 = paths.root.join("out-200");
            let out_1000 = paths.root.join("out-1000");
            let out_cancel = paths.root.join("out-cancel");
            let estimate_out = paths.root.join("out-estimate");

            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4);
            let workers = conversion_workers(cores, &settings(&out_1000));

            println!();
            println!(
                "# Scale measurement — {} files{}",
                thousands(total),
                if reduced { " (reduced run)" } else { "" }
            );
            println!();
            println!("- machine: {}", fingerprint.describe());
            println!("- disk: {}", disk_text(&paths.root));
            println!("- scale root: {} ({filesystem})", paths.root.display());
            println!(
                "- batch: {} files in batch/ ({}), {} in batch-200/ ({}), {}",
                thousands(batch.files.len()),
                tree_bytes(&batch.batch_dir).render(),
                thousands(batch.files_200.len()),
                tree_bytes(&batch.batch_200_dir).render(),
                if batch.reused {
                    "reused: the marker and both counts agreed"
                } else {
                    "built now"
                }
            );
            println!(
                "- batch setup: {} (excluded from every timed phase)",
                setup.render()
            );
            println!(
                "- conversion pool: {workers} workers for JPEG output on {cores} logical CPUs"
            );
            println!(
                "- protocol: JPEG at Balanced, no resize cap, overwrite off, into out-*/ on the same filesystem"
            );
            println!(
                "- enforcement: {}",
                if enforcing {
                    format!(
                        "{SCALE_ENFORCE_ENV}=1: a reduced count, a tmpfs root, a non-reference \
                         machine, or any FAIL verdict panics"
                    )
                } else {
                    format!(
                        "{SCALE_ENFORCE_ENV} unset: verdicts are printed only (structural invariants still assert)"
                    )
                }
            );
            println!(
                "- outputs: {}",
                if keep {
                    format!("kept after the run ({SCALE_KEEP_ENV}=1)")
                } else {
                    format!("removed after the run (set {SCALE_KEEP_ENV}=1 to keep them)")
                }
            );
            if reduced {
                println!(
                    "- reduced run: every phase runs at {total} files instead of {}. The 60 s, 300 s, \
                     1 GiB, 9 s, 45 s, and 45 s bars are printed for comparison, but a {total}-file \
                     number is not the bar.",
                    thousands(RECIPE_SLOTS)
                );
            }
            if tmpfs {
                println!(
                    "- warning: the scale root is on {filesystem}; these wall clocks are not the real-disk bar."
                );
            }

            // §3 step 2: the 200-image run (or the whole batch when it is
            // shorter), on its own 200-file directory.
            let title_200 = phase_title(RECIPE_SLOTS_200, batch_200_files.len());
            let phase_200 = run_phase(
                &title_200,
                &batch_200_files,
                &batch.batch_200_dir,
                &out_200,
                &settings(&out_200),
                workers,
            );
            print_phase(&title_200, &phase_200);

            // §3 step 3: the 1,000-image run (or the whole batch).
            let title_1000 = phase_title(RECIPE_SLOTS, batch_files.len());
            let phase_1000 = run_phase(
                &title_1000,
                &batch_files,
                &batch.batch_dir,
                &out_1000,
                &settings(&out_1000),
                workers,
            );
            print_phase(&title_1000, &phase_1000);
            println!("\nCache: {}", cache_summary(&[&phase_200, &phase_1000]));

            // §3 step 4: cancel at half from the progress callback.
            let cancellation = run_cancel_phase(
                &batch_files,
                &batch.batch_dir,
                &out_cancel,
                &settings(&out_cancel),
                total,
            );
            print_table(
                &format!(
                    "Cancellation run (cancel at {})",
                    thousands(cancellation.cancel_at)
                ),
                &cancel_rows(&cancellation),
            );

            // §3 step 5, post-§6b: readiness over the first screenful — the rows
            // the app now asks for when the list opens — one thumbnail per file,
            // four in flight. The full-list phase is not measured, so no
            // 1,000-file readiness verdict is printed.
            let readiness_files = &batch_files[..batch_files.len().min(READINESS_SCREENFUL)];
            let readiness = measure_readiness(readiness_files, READINESS_THREADS);
            assert!(
                readiness.all_ok && readiness.failures == 0,
                "readiness: {} of {} thumbnails failed, so this phase never proved the queue is readable",
                readiness.failures,
                readiness.files
            );
            print_table(
                "Readiness (post-§6b screenful: first 40 files, warm sources)",
                &readiness_rows(&readiness),
            );
            if readiness.files < RECIPE_SLOTS {
                println!(
                    "\nnot measured: full-list readiness — this run measured {} files against {} \
                     (the screenful the app asks for on open); no {}-file thumbnail phase ran here, \
                     so no {}-file readiness verdict is printed.",
                    thousands(readiness.files),
                    bar_for(readiness.files)
                        .map_or_else(|| "no matching bar".to_string(), |bar| bar.render()),
                    thousands(RECIPE_SLOTS),
                    thousands(RECIPE_SLOTS),
                );
            }

            // §3 step 6: the estimator over the 1,000 scan result. Sources are
            // warm; the number is recorded and is not part of the bar.
            let estimate_items: Vec<EstimateItem> = phase_1000
                .source_files
                .iter()
                .map(|file| EstimateItem {
                    path: file.path.clone(),
                    width: file.width,
                    height: file.height,
                })
                .collect();
            let (estimate, estimate_wall) =
                timed(|| crate::estimate::estimate(&estimate_items, &settings(&estimate_out)));
            let estimate = estimate.unwrap_or_else(|err| {
                panic!(
                    "the estimate phase failed on {} items: {err}",
                    estimate_items.len()
                )
            });
            assert_eq!(
                estimate.items.len(),
                estimate_items.len(),
                "the estimate phase must return one row per scanned item; {} of {} came back \
                 (a missing dimension or an unsupported kind would drop a row)",
                estimate.items.len(),
                estimate_items.len()
            );
            print_table(
                "Estimate (warm sources, not part of the bar)",
                &estimate_rows(&estimate, estimate_items.len(), estimate_wall),
            );

            // §3's verdict block. Lines are prefixed PASS/FAIL; a reduced or
            // tmpfs run says so on the line itself, and a readiness verdict only
            // ever quotes the bar for the count it measured.
            let note_200 = verdict_note(phase_200.files, RECIPE_SLOTS_200, tmpfs);
            let note_1000 = verdict_note(phase_1000.files, RECIPE_SLOTS, tmpfs);
            let mut verdicts: Vec<Verdict> = Vec::new();
            push_verdict(
                &mut verdicts,
                "200-image wall clock",
                phase_200.wall,
                BAR_200,
                &note_200,
            );
            push_verdict(
                &mut verdicts,
                "1,000-image wall clock",
                phase_1000.wall,
                BAR_1000,
                &note_1000,
            );
            match phase_1000.peak_rss {
                Some(peak) => push_verdict(
                    &mut verdicts,
                    "1,000-image peak RSS",
                    peak,
                    MEM_BAR,
                    &note_1000,
                ),
                None => verdicts.push(Verdict {
                    passed: false,
                    line: format!(
                        "1,000-image peak RSS unknown: VmRSS sampling is unavailable, so the 1 GiB \
                         bar cannot be shown{note_1000}"
                    ),
                }),
            }
            // scan within its 15% share (1.4s of 45 s); metadata probe not required
            push_verdict(
                &mut verdicts,
                "200-image scan",
                phase_200.scan,
                scan_budget(RECIPE_SLOTS_200),
                &note_200,
            );
            push_verdict(
                &mut verdicts,
                "1,000-image scan",
                phase_1000.scan,
                scan_budget(RECIPE_SLOTS),
                &note_1000,
            );
            match bar_for(readiness.files) {
                Some(bar) => {
                    let label = if readiness.files == READINESS_SCREENFUL {
                        format!("readiness ({}-file screenful)", thousands(readiness.files))
                    } else {
                        format!("readiness ({} files)", thousands(readiness.files))
                    };
                    let note = verdict_note(readiness.files, READINESS_SCREENFUL, tmpfs);
                    push_verdict(&mut verdicts, &label, readiness.wall, bar, &note);
                }
                None => println!(
                    "\nNo readiness verdict: no bar exists for a {}-file readiness phase, and a \
                     bar for a different count must not be quoted.",
                    thousands(readiness.files)
                ),
            }

            println!("\n### Verdicts\n");
            for verdict in &verdicts {
                println!(
                    "{} {}",
                    if verdict.passed { "PASS" } else { "FAIL" },
                    verdict.line
                );
            }
            let failed: Vec<&str> = verdicts
                .iter()
                .filter(|verdict| !verdict.passed)
                .map(|verdict| verdict.line.as_str())
                .collect();
            println!();
            if failed.is_empty() {
                println!("All {} verdict lines pass.", verdicts.len());
            } else {
                println!("{} of {} verdict lines fail.", failed.len(), verdicts.len());
            }

            // §3 step 7: the output folders go unless the caller asked to keep
            // them. Cleanup is outside every timed phase.
            if keep {
                println!(
                    "\nOutputs kept: {}, {}, {}",
                    out_200.display(),
                    out_1000.display(),
                    out_cancel.display()
                );
            } else {
                cleanup_outputs(&[out_200.as_path(), out_1000.as_path(), out_cancel.as_path()])
                    .unwrap_or_else(|err| panic!("{err}"));
                println!("\nOutputs removed; set {SCALE_KEEP_ENV}=1 to keep them.");
            }
            println!(
                "\nRun wall time: {} (batch setup {} plus every phase).",
                started.elapsed().render(),
                setup.render()
            );

            if enforcing {
                let run_shape = RunShape {
                    files: total,
                    tmpfs,
                    fingerprint: fingerprint.clone(),
                };
                if let Err(reason) = enforce(run_shape, &verdicts) {
                    panic!("the run is not enforceable with {SCALE_ENFORCE_ENV}=1:\n{reason}");
                }
            }
        }

        /// One conversion phase, in §7's order: clear the output folder, evict
        /// the batch and measure its resident share so the scan starts cold,
        /// start the RSS sampler, time the scan, evict again and take the
        /// mincore reading immediately before `convert_all`, then time the
        /// conversion. The scan drains every HEIC file in full (`heic::dimensions`
        /// documents the one-file read), so an eviction taken only before the
        /// scan would leave the conversion reading pages the scan just pulled in
        /// and the evidence could not call that state cold.
        ///
        /// Every eviction, the mincore probe, and the sampler sit outside the
        /// timed spans; `wall` is the scan plus the conversion.
        fn run_phase(
            title: &str,
            batch_files: &[PathBuf],
            scan_dir: &Path,
            out: &Path,
            settings: &ConvertSettings,
            workers: usize,
        ) -> Phase {
            reset_output(out).unwrap_or_else(|err| panic!("{err}"));
            // The scan's own cache state: the scan reading is only comparable to
            // earlier runs when it was taken from a cold source cache too.
            let scan_eviction = evict(batch_files);

            let mut sampler = RssSampler::new();
            sampler.start();
            let rss_seed = sampler.seed();

            let t0 = Instant::now();
            let scan = crate::scan::scan(&[scan_dir.to_string_lossy().into_owned()]);
            let t1 = Instant::now();
            assert_scan(title, &scan, batch_files.len());
            let items = scan_items(&scan);

            // §7: after the scan, before the conversion. The probe is taken on
            // the same file set the conversion is about to read, so the row's
            // resident share describes the conversion's starting state.
            let eviction_started = Instant::now();
            let eviction = evict(batch_files);
            let eviction_span = eviction_started.elapsed();

            let conversion_started = Instant::now();
            let outcome = convert_all(&items, settings, Arc::new(AtomicBool::new(false)), |_| {});
            let t2 = Instant::now();
            let peak_rss = sampler.stop();
            let counters = metrics::snapshot();

            let elapsed_scan = t1.duration_since(t0);
            let conversion = t2.duration_since(conversion_started);
            let wall = elapsed_scan + conversion;

            assert_eq!(
                outcome.results.len(),
                items.len(),
                "{title}: every item must have an outcome"
            );
            assert!(
                !outcome.cancelled,
                "{title}: a fresh batch must not come back cancelled"
            );
            assert_eq!(
                counters.items,
                items.len(),
                "{title}: the prepare counter covered {} of {} items",
                counters.items,
                items.len()
            );
            assert_outputs(title, &outcome.results, out);

            Phase {
                files: items.len(),
                wall,
                scan: elapsed_scan,
                eviction_span,
                conversion,
                metrics: counters,
                workers,
                peak_rss,
                rss_seed,
                scan_eviction,
                eviction,
                source_files: scan.files,
            }
        }

        /// §3 step 4 and decision 8: cancel at half from the progress callback,
        /// record the drain and the written prefix, and prove the prefix shape
        /// and the output tree. No drain number is asserted — only recorded.
        ///
        /// §7: the eviction is taken after the scan so the recorded cache state
        /// describes what `convert_all` actually started with, same as the timed
        /// phases.
        fn run_cancel_phase(
            batch_files: &[PathBuf],
            scan_dir: &Path,
            out: &Path,
            settings: &ConvertSettings,
            total: usize,
        ) -> Cancellation {
            reset_output(out).unwrap_or_else(|err| panic!("{err}"));

            let scan = crate::scan::scan(&[scan_dir.to_string_lossy().into_owned()]);
            assert_scan("cancellation run", &scan, batch_files.len());
            let items = scan_items(&scan);

            let eviction = evict(batch_files);

            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_at = (total / 2).max(1);
            let requested_at: Mutex<Option<Instant>> = Mutex::new(None);

            let started = Instant::now();
            let outcome = convert_all(&items, settings, Arc::clone(&cancel), |event| {
                if event.completed < cancel_at {
                    return;
                }
                let mut requested = requested_at.lock().unwrap_or_else(PoisonError::into_inner);
                if requested.is_none() {
                    *requested = Some(Instant::now());
                    cancel.store(true, Ordering::SeqCst);
                }
            });
            let returned = Instant::now();
            let requested = requested_at
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("the progress callback must reach the cancel point");
            let drain = returned.saturating_duration_since(requested);
            let wall = returned.duration_since(started);

            assert!(
                outcome.cancelled,
                "the cancellation run must report a cancelled batch"
            );
            assert_eq!(
                outcome.results.len(),
                items.len(),
                "the cancellation run must still return one outcome per item"
            );

            // The first cancelled row is the boundary: everything below wrote,
            // everything above never did.
            let prefix = outcome
                .results
                .iter()
                .position(|result| result.cancelled)
                .unwrap_or_else(|| panic!("the cancellation run never cancelled a single item"));
            assert!(
                prefix > 0,
                "the first item was cancelled: the batch never committed a prefix"
            );
            assert!(
                prefix < total,
                "every one of the {total} items was cancelled: the run never wrote a prefix"
            );
            for (index, result) in outcome.results.iter().enumerate() {
                if index < prefix {
                    assert!(
                        !result.cancelled && result.error.is_none(),
                        "item {} is inside the written prefix but did not complete: \
                         cancelled={} error={:?}",
                        index + 1,
                        result.cancelled,
                        result.error
                    );
                } else {
                    assert!(
                        result.cancelled,
                        "item {} is after the first cancelled item (prefix {prefix}) but was not \
                         cancelled",
                        index + 1
                    );
                    assert!(
                        result.output_path.is_none(),
                        "a cancelled item must not claim an output: {}",
                        result.path
                    );
                    assert!(
                        result.error.is_none(),
                        "a cancelled item must not carry an error: {}",
                        result.path
                    );
                }
            }

            // The tree holds exactly the claimed files and no `.part` file.
            assert_outputs("cancellation run", &outcome.results[..prefix], out);
            let outputs = files_under(out).len();

            Cancellation {
                total,
                cancel_at,
                prefix,
                drain,
                wall,
                outputs,
                eviction,
            }
        }

        /// A scan that returned less than the batch (or skipped anything) must
        /// fail the run with what it saw, never measure zero files.
        fn assert_scan(title: &str, scan: &crate::scan::ScanResult, expected: usize) {
            let skipped: Vec<String> = scan
                .skipped
                .iter()
                .map(|file| format!("{}: {}", file.path, file.reason))
                .collect();
            assert!(
                scan.files.len() == expected && skipped.is_empty() && !scan.truncated,
                "{title}: the scan did not return the whole batch: {} of {expected} files, \
                 truncated {}, skipped {skipped:?}",
                scan.files.len(),
                scan.truncated
            );
        }

        /// A failed scan must fail the run with a readable message instead of
        /// measuring zero files.
        #[test]
        #[should_panic(expected = "the scan did not return the whole batch")]
        fn scale_assert_scan_refuses_an_empty_scan() {
            let empty = crate::scan::ScanResult {
                files: Vec::new(),
                skipped: Vec::new(),
                truncated: false,
            };
            assert_scan("test phase", &empty, 1);
        }

        /// §7 (N2): the printed ordering row must place the eviction and its
        /// mincore reading after the scan and before `convert_all`, with the
        /// offsets showing the non-overlap. This is the transcript's proof that
        /// the conversion's cache state is the one the evidence claims.
        #[test]
        fn scale_phase_order_puts_the_probe_between_scan_and_conversion() {
            let text = phase_order(
                Duration::from_millis(1400),
                Duration::from_millis(600),
                Duration::from_secs(227),
            );
            println!("{text}");
            let scan = text.find("scan +0.00 s").expect("the row names the scan");
            let probe = text
                .find("evict + mincore probe +1.40 s → +2.00 s")
                .expect("the probe starts where the scan ended");
            let convert = text
                .find("convert_all +2.00 s → +229.00 s")
                .expect("the conversion starts where the probe ended");
            assert!(
                scan < probe && probe < convert,
                "the row must read scan, then probe, then conversion: {text}"
            );
            assert!(
                text.contains("outside the wall clock"),
                "the row must say the probe is not in the timed span: {text}"
            );
        }

        /// Decision 6: a share above the documented threshold is `warm-partial`,
        /// a failed advice is never cold, and only a measured share at or below
        /// the threshold reads cold. N2's requirement that a mis-labelled run
        /// cannot happen rests on this labelling.
        #[test]
        fn scale_cache_share_above_the_threshold_reads_warm_partial() {
            assert_eq!(cache_label(0.0, 0), "cold");
            assert_eq!(cache_label(COLD_SHARE, 0), "cold");
            assert_eq!(cache_label(COLD_SHARE + 0.0001, 0), "warm-partial");
            assert_eq!(cache_label(1.0, 0), "warm-partial");
            assert_eq!(cache_label(0.0, 1), "advice failed: not proven cold");
        }

        fn report(share: Option<f64>, failed: usize) -> EvictionReport {
            EvictionReport {
                attempted: 100,
                failed,
                sample: Vec::new(),
                resident_share: share,
            }
        }

        /// The run-level line reads cold only when every reading was measured and
        /// cold; the worst one wins when all are measured.
        #[test]
        fn scale_cache_summary_reads_cold_only_when_every_reading_is_cold() {
            let cold = report(Some(0.0), 0);
            let warm = report(Some(0.12), 0);

            let text = cache_summary_text(&[&cold, &cold, &cold, &cold], 2);
            println!("{text}");
            assert!(text.starts_with("cold —"), "{text}");
            assert!(text.contains("0.00%"), "{text}");
            assert!(text.contains("4 readings"), "{text}");
            assert!(text.contains("sync(2) + POSIX_FADV_DONTNEED"), "{text}");
            assert!(!text.contains("unknown"), "{text}");

            let text = cache_summary_text(&[&cold, &warm], 1);
            println!("{text}");
            assert!(text.starts_with("warm-partial —"), "{text}");
            assert!(text.contains("12.00%"), "{text}");
        }

        /// One unmeasured reading fails the whole line closed: a `None` share is
        /// never papered over by the 0.00% readings around it.
        #[test]
        fn scale_cache_summary_is_unknown_when_any_reading_was_not_measured() {
            let cold = report(Some(0.0), 0);
            let unmeasured = report(None, 0);
            let text = cache_summary_text(&[&cold, &unmeasured], 1);
            println!("{text}");
            assert!(text.starts_with("unknown:"), "{text}");
            assert!(text.contains("not proven cold"), "{text}");
            assert!(
                text.contains("1 of 2 readings had no sampled share"),
                "{text}"
            );
        }

        /// A failed advice call fails the whole line closed even when a share was
        /// measured.
        #[test]
        fn scale_cache_summary_is_unknown_when_any_advice_call_failed() {
            let cold = report(Some(0.0), 0);
            let failed = report(Some(0.0), 2);
            let text = cache_summary_text(&[&cold, &failed], 1);
            println!("{text}");
            assert!(text.starts_with("unknown:"), "{text}");
            assert!(text.contains("not proven cold"), "{text}");
            assert!(text.contains("2 advice call(s) failed"), "{text}");
        }

        fn scan_items(scan: &crate::scan::ScanResult) -> Vec<ConvertItem> {
            scan.files
                .iter()
                .map(|file| ConvertItem {
                    path: file.path.clone(),
                    root: file.root.clone(),
                    relative: file.relative.clone(),
                })
                .collect()
        }

        /// Structural invariants that hold on every run: every item has an
        /// outcome, none failed, every claimed output exists and is non-empty
        /// inside the requested folder, the tree holds exactly the claimed files,
        /// and no `.part` file is left behind.
        fn assert_outputs(title: &str, outcomes: &[FileOutcome], root: &Path) {
            for (index, outcome) in outcomes.iter().enumerate() {
                assert!(
                    !outcome.cancelled && outcome.error.is_none(),
                    "{title}: item {} ({}) failed: cancelled={} error={:?}",
                    index + 1,
                    outcome.path,
                    outcome.cancelled,
                    outcome.error
                );
                let path = outcome.output_path.as_deref().unwrap_or_else(|| {
                    panic!(
                        "{title}: item {} ({}) has no output path",
                        index + 1,
                        outcome.path
                    )
                });
                let claimed = Path::new(path);
                assert!(
                    claimed.starts_with(root),
                    "{title}: {path} is outside the requested output folder {}",
                    root.display()
                );
                let meta = std::fs::metadata(claimed).unwrap_or_else(|err| {
                    panic!("{title}: claimed output {path} is missing: {err}")
                });
                assert!(
                    meta.is_file(),
                    "{title}: claimed output {path} is not a file"
                );
                assert!(meta.len() > 0, "{title}: claimed output {path} is empty");
                assert_eq!(
                    outcome.output_bytes,
                    Some(meta.len()),
                    "{title}: {path} reports {} bytes but holds {}",
                    outcome
                        .output_bytes
                        .map_or("none".to_string(), |b| b.to_string()),
                    meta.len()
                );
            }

            let on_disk = files_under(root);
            let partial: Vec<String> = on_disk
                .iter()
                .filter(|path| path.to_string_lossy().ends_with(".part"))
                .map(|path| path.display().to_string())
                .collect();
            assert!(
                partial.is_empty(),
                "{title}: {} .part file(s) left in {}: {partial:?}",
                partial.len(),
                root.display()
            );
            assert_eq!(
                on_disk.len(),
                outcomes.len(),
                "{title}: {} claimed outputs but {} files in {} — the tree must hold exactly the \
                 claimed files",
                outcomes.len(),
                on_disk.len(),
                root.display()
            );
        }

        /// Every file below `root`, sorted. Panics with the path when the tree
        /// cannot be read: a structural check must never pass by finding nothing.
        fn files_under(root: &Path) -> Vec<PathBuf> {
            let mut files = Vec::new();
            let mut pending = vec![root.to_path_buf()];
            while let Some(dir) = pending.pop() {
                let entries = std::fs::read_dir(&dir)
                    .unwrap_or_else(|err| panic!("read {}: {err}", dir.display()));
                for entry in entries {
                    let entry = entry
                        .unwrap_or_else(|err| panic!("read an entry of {}: {err}", dir.display()));
                    let path = entry.path();
                    let file_type = entry
                        .file_type()
                        .unwrap_or_else(|err| panic!("file type of {}: {err}", path.display()));
                    if file_type.is_dir() {
                        pending.push(path);
                    } else {
                        files.push(path);
                    }
                }
            }
            files.sort();
            files
        }

        fn tree_bytes(root: &Path) -> u64 {
            files_under(root)
                .iter()
                .map(|path| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0))
                .sum()
        }

        // ── Printing ────────────────────────────────────────────────────────

        fn print_phase(title: &str, phase: &Phase) {
            print_table(title, &phase_rows(phase));
        }

        fn print_table(title: &str, rows: &[(&str, String)]) {
            println!("\n#### {title}\n");
            println!("| metric | value |");
            println!("| --- | --- |");
            for (label, value) in rows {
                println!("| {label} | {value} |");
            }
        }

        fn phase_rows(phase: &Phase) -> Vec<(&'static str, String)> {
            let wall = phase.wall.as_secs_f64();
            let workers = phase.workers as f64;
            let worker_seconds = wall * workers;
            let prepare = phase.metrics.prepare_nanos as f64 / 1e9;
            let gate = phase.metrics.gate_nanos as f64 / 1e9;
            let commit = phase.metrics.commit_nanos as f64 / 1e9;
            let busy = prepare + gate + commit;
            let files = phase.files.max(1) as u64;
            let per_item = |nanos: u64| Duration::from_nanos(nanos / files);
            let gate_share = if worker_seconds > 0.0 {
                gate / worker_seconds * 100.0
            } else {
                0.0
            };
            let busy_share = if worker_seconds > 0.0 {
                busy / worker_seconds * 100.0
            } else {
                0.0
            };
            let concurrency = if wall > 0.0 { busy / wall } else { 0.0 };

            vec![
                ("files converted", thousands(phase.files)),
                ("wall (scan + convert)", phase.wall.render()),
                ("scan", phase.scan.render()),
                (
                    "scan share of wall",
                    percent(phase.scan.as_secs_f64() / wall),
                ),
                ("conversion (convert_all)", phase.conversion.render()),
                (
                    "phase order (offsets from the phase start)",
                    phase_order(phase.scan, phase.eviction_span, phase.conversion),
                ),
                (
                    "prepare sum (decode + resize + encode)",
                    Duration::from_nanos(phase.metrics.prepare_nanos).render(),
                ),
                (
                    "prepare mean",
                    millis(per_item(phase.metrics.prepare_nanos)),
                ),
                (
                    "gate wait sum (worker-seconds)",
                    Duration::from_nanos(phase.metrics.gate_nanos).render(),
                ),
                (
                    "gate share of wall × workers",
                    format!(
                        "{gate_share:.2}% of {worker_seconds:.1} worker-seconds ({workers:.0} workers)"
                    ),
                ),
                (
                    "commit sum (dirs + atomic write + rename)",
                    Duration::from_nanos(phase.metrics.commit_nanos).render(),
                ),
                ("commit mean", millis(per_item(phase.metrics.commit_nanos))),
                (
                    "concurrency (prepare+gate+commit)/wall",
                    format!("{concurrency:.2}× ({busy_share:.1}% of {workers:.0} workers busy)"),
                ),
                (
                    "peak RSS",
                    phase
                        .peak_rss
                        .map_or_else(|| "unknown".to_string(), |bytes| bytes.render()),
                ),
                (
                    "RSS sampler",
                    format!("VmRSS, 50 ms poll, seeded at {}", phase.rss_seed.render()),
                ),
                (
                    "cache state at scan start (before the scan read anything)",
                    eviction_text(&phase.scan_eviction),
                ),
                (
                    "cache state at conversion start (after the scan, before convert_all)",
                    eviction_text(&phase.eviction),
                ),
            ]
        }

        fn cancel_rows(run: &Cancellation) -> Vec<(&'static str, String)> {
            vec![
                ("files in the batch", thousands(run.total)),
                ("cancel requested at", thousands(run.cancel_at)),
                ("written prefix k", thousands(run.prefix)),
                ("cancelled items", thousands(run.total - run.prefix)),
                ("cancellation drain (flag set → return)", run.drain.render()),
                ("wall (conversion only)", run.wall.render()),
                ("outputs on disk", thousands(run.outputs)),
                (
                    "cache state at conversion start (after the scan, before convert_all)",
                    eviction_text(&run.eviction),
                ),
            ]
        }

        fn readiness_rows(readiness: &Readiness) -> Vec<(&'static str, String)> {
            vec![
                ("files", thousands(readiness.files)),
                (
                    "work",
                    "one scan::thumbnail(path, 128) per file".to_string(),
                ),
                (
                    "requests in flight",
                    format!("{} (peak {})", readiness.threads, readiness.max_in_flight),
                ),
                ("wall", readiness.wall.render()),
                ("mean per thumbnail", millis(readiness.mean)),
                (
                    "thumbnails",
                    if readiness.all_ok {
                        "all ok".to_string()
                    } else {
                        format!("{} failed", readiness.failures)
                    },
                ),
                (
                    "sources",
                    "warm: the timed runs and the cancellation run decoded them".to_string(),
                ),
            ]
        }

        fn estimate_rows(
            result: &crate::estimate::EstimateResult,
            items: usize,
            wall: Duration,
        ) -> Vec<(&'static str, String)> {
            let mean = if items == 0 {
                Duration::ZERO
            } else {
                wall / u32::try_from(items).unwrap_or(u32::MAX)
            };
            vec![
                ("items", thousands(items)),
                ("wall", wall.render()),
                ("samples encoded", result.sampled.to_string()),
                ("estimated output", result.estimated_total_bytes.render()),
                ("mean per item", millis(mean)),
                (
                    "label",
                    "warm sources; not part of the bar and no verdict".to_string(),
                ),
            ]
        }

        // ── Small formatting and environment helpers ────────────────────────

        /// `1,000` rather than `1000`, so a phase name reads like the spec.
        fn thousands(value: usize) -> String {
            let digits = value.to_string();
            let mut out = String::with_capacity(digits.len() + digits.len() / 3);
            for (index, digit) in digits.chars().enumerate() {
                if index > 0 && (digits.len() - index) % 3 == 0 {
                    out.push(',');
                }
                out.push(digit);
            }
            out
        }

        fn percent(fraction: f64) -> String {
            format!("{:.1}%", fraction * 100.0)
        }

        fn millis(duration: Duration) -> String {
            format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
        }

        fn gib(bytes: u64) -> String {
            format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
        }

        fn phase_title(nominal: usize, files: usize) -> String {
            match files.cmp(&nominal) {
                std::cmp::Ordering::Equal => {
                    format!("{}-image run", thousands(nominal))
                }
                std::cmp::Ordering::Less => format!(
                    "{}-image run (reduced: {} of {} files)",
                    thousands(nominal),
                    thousands(files),
                    thousands(nominal)
                ),
                std::cmp::Ordering::Greater => format!(
                    "{}-image run (extended past {})",
                    thousands(files),
                    thousands(nominal)
                ),
            }
        }

        /// The parenthetical a verdict line carries when it is not the bar: a
        /// reduced or extended run, or a tmpfs root. Empty on a full reference
        /// run.
        fn verdict_note(files: usize, nominal: usize, tmpfs: bool) -> String {
            let mut notes = Vec::new();
            if files != nominal {
                let kind = if files < nominal {
                    "reduced"
                } else {
                    "extended"
                };
                notes.push(format!(
                    "{kind} run: {} of {} files, so this is not the {}-file bar",
                    thousands(files),
                    thousands(nominal),
                    thousands(nominal)
                ));
            }
            if tmpfs {
                notes.push("tmpfs root, not the real-disk bar".to_string());
            }
            if notes.is_empty() {
                String::new()
            } else {
                format!(" ({})", notes.join("; "))
            }
        }

        fn push_verdict<V: BarValue>(
            verdicts: &mut Vec<Verdict>,
            label: &str,
            value: V,
            bar: V,
            note: &str,
        ) {
            let (passed, line) = bar_verdict_labelled(label, value, bar);
            verdicts.push(Verdict {
                passed,
                line: format!("{line}{note}"),
            });
        }

        /// §1 decision 6: a share above [`COLD_SHARE`] reads `warm-partial`, and
        /// a failed advice is never called cold.
        fn cache_label(share: f64, failed: usize) -> &'static str {
            if failed > 0 {
                "advice failed: not proven cold"
            } else if share <= COLD_SHARE {
                "cold"
            } else {
                "warm-partial"
            }
        }

        fn eviction_text(report: &EvictionReport) -> String {
            let share = match report.resident_share {
                Some(share) => {
                    format!(
                        "{:.2}% resident ({})",
                        share * 100.0,
                        cache_label(share, report.failed)
                    )
                }
                None => "resident share unknown — not proven cold".to_string(),
            };
            format!(
                "attempted {}, failed {}, sampled {}, {}",
                report.attempted,
                report.failed,
                report.sample.len(),
                share
            )
        }

        /// Seconds with two decimals, so a sub-second probe is still visible in
        /// the ordering row (whole seconds made a 0 s eviction look like none).
        fn seconds(duration: Duration) -> String {
            format!("{:.2} s", duration.as_secs_f64())
        }

        /// §7: the row that proves the transcript's order — scan first, then the
        /// eviction and its mincore reading, then `convert_all`. Offsets are
        /// measured from the phase start, and the eviction/probe span is not part
        /// of the wall clock.
        fn phase_order(scan: Duration, eviction: Duration, conversion: Duration) -> String {
            let scan_end = seconds(scan);
            let eviction_end = seconds(scan + eviction);
            let conversion_end = seconds(scan + eviction + conversion);
            format!(
                "scan +0.00 s → +{scan_end}; evict + mincore probe +{scan_end} → +{eviction_end}; \
                 convert_all +{eviction_end} → +{conversion_end} (eviction and probe are outside \
                 the wall clock)"
            )
        }

        /// One cache state for the run: fail closed. A single unmeasured
        /// reading, or a single failed advice call, makes the whole run
        /// `unknown — not proven cold`; cold is never inferred from the readings
        /// that happened to work. Otherwise the worst measured share labels the
        /// run, so a warm scan or a warm conversion cannot hide behind a cold
        /// sibling. §7 records two readings per timed phase — scan start and
        /// conversion start — and both count here.
        fn cache_summary(phases: &[&Phase]) -> String {
            let mut reports = Vec::with_capacity(phases.len() * 2);
            for phase in phases {
                reports.push(&phase.scan_eviction);
                reports.push(&phase.eviction);
            }
            cache_summary_text(&reports, phases.len())
        }

        /// The report-level half of [`cache_summary`], unit-testable without a
        /// `Phase`. `phases` is only for the prose (two readings per phase).
        fn cache_summary_text(reports: &[&EvictionReport], phases: usize) -> String {
            let failed: usize = reports.iter().map(|report| report.failed).sum();
            let unmeasured = reports
                .iter()
                .filter(|report| report.resident_share.is_none())
                .count();
            if reports.is_empty() || unmeasured > 0 || failed > 0 {
                return format!(
                    "unknown: not proven cold — {unmeasured} of {} readings had no sampled share \
                     and {failed} advice call(s) failed (scan start and conversion start of {phases} \
                     timed phases; sync(2) + POSIX_FADV_DONTNEED, measured with mincore)",
                    reports.len()
                );
            }
            let worst = reports
                .iter()
                .filter_map(|report| report.resident_share)
                .fold(0.0_f64, f64::max);
            format!(
                "{} — worst sampled resident share {:.2}% across {} readings (scan start and \
                 conversion start of {} timed phases; sync(2) + POSIX_FADV_DONTNEED, measured with \
                 mincore)",
                cache_label(worst, failed),
                worst * 100.0,
                reports.len(),
                phases
            )
        }

        fn env_flag(name: &str) -> bool {
            non_empty_var(name).is_some_and(|value| value.to_string_lossy() == "1")
        }

        fn env_total() -> usize {
            let Some(raw) = non_empty_var(SCALE_TOTAL_ENV) else {
                return RECIPE_SLOTS;
            };
            raw.to_string_lossy()
                .trim()
                .parse::<usize>()
                .unwrap_or_else(|err| {
                    panic!("{SCALE_TOTAL_ENV} must be a whole number of files, got {raw:?}: {err}")
                })
        }

        fn disk_text(root: &Path) -> String {
            match disk_space(root) {
                Some((free, total)) => format!("{} free of {}", gib(free), gib(total)),
                None => "unknown (statvfs failed)".to_string(),
            }
        }

        /// Free and total bytes on the filesystem holding `root`. The fingerprint
        /// names the filesystem's type; §1 decision 1 also asks for the disk, and
        /// `MachineFingerprint` has no field for it.
        fn disk_space(root: &Path) -> Option<(u64, u64)> {
            use std::os::unix::ffi::OsStrExt;

            let path = std::ffi::CString::new(root.as_os_str().as_bytes()).ok()?;
            // Safety: the struct is zeroed and owned by this function, and `path`
            // is a live NUL-terminated string for the whole call; `statvfs` only
            // reads the path and writes into the struct.
            let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
            // Safety: same call site and the same valid pointers as above.
            let status = unsafe { libc::statvfs(path.as_ptr(), &mut stats) };
            if status != 0 {
                return None;
            }
            let unit = if stats.f_frsize > 0 {
                stats.f_frsize
            } else {
                stats.f_bsize
            } as u64;
            Some((stats.f_bavail as u64 * unit, stats.f_blocks as u64 * unit))
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    #[ignore = "the 200/1,000 driver is Linux-only: it reads /proc/self/status and needs posix_fadvise"]
    fn scale_measurement_requires_linux() {}
}
