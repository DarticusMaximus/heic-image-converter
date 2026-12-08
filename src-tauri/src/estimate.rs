//! Size estimation. Rather than guess at bits-per-pixel from a table, we
//! actually encode a few of the user's own images at the chosen settings and
//! extrapolate a stratified output/input byte ratio across the batch. It costs
//! a second or two and is directionally honest, which a static heuristic is not.

use crate::convert;
use crate::formats::{ConvertSettings, InputKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The stratified estimator spends at most this many samples.
const MAX_SAMPLES: usize = 6;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstimateItem {
    pub path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleEstimate {
    pub name: String,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EstimateResult {
    /// Encoded bytes per output pixel, measured from the samples. This is the
    /// `global_bpp` fallback and the number the diagnostics report; rows are not
    /// computed from it.
    pub bytes_per_pixel: f64,
    pub estimated_total_bytes: u64,
    pub total_pixels: u64,
    pub sampled: usize,
    pub samples: Vec<SampleEstimate>,
    /// One entry per eligible item, in input order.
    pub items: Vec<ItemEstimate>,
}

/// The estimator's own prediction for one eligible item, in serialized camelCase
/// (`estimatedBytes`). These sum to `estimated_total_bytes`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemEstimate {
    pub path: String,
    pub estimated_bytes: u64,
}

// ── Stratification ──────────────────────────────────────────────────────────

/// Source-pixel buckets. The thresholds are fixed absolute counts so adding or
/// removing files cannot silently re-bucket a batch that was already measured:
/// <500k, <2M, <5M, <10M, and everything above.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SizeClass {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
}

impl SizeClass {
    fn from_pixels(pixels: u64) -> Self {
        match pixels {
            0..500_000 => Self::Tiny,
            500_000..2_000_000 => Self::Small,
            2_000_000..5_000_000 => Self::Medium,
            5_000_000..10_000_000 => Self::Large,
            _ => Self::Huge,
        }
    }
}

/// One stratum of the estimator: input kind, source-size class, and whether the
/// resize cap actually shrinks the image. A 12 MP photo squeezed to 1920 px and
/// a native 1920 px image have different output/input ratios and must not share
/// a stratum.
///
/// Field order is also the tie-break order for equal input masses, so it stays
/// `(kind, size, capped)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct StratumKey {
    kind: &'static str,
    size: SizeClass,
    capped: bool,
}

/// An eligible item considered for encoding, addressed by its position in the
/// caller's item slice.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    index: usize,
    path: String,
    target_pixels: u64,
    input_bytes: u64,
}

/// A stratum's candidates plus its weight in the batch: the total source bytes
/// of its members. Candidates are stored in median-first order.
#[derive(Debug, Clone)]
struct Stratum {
    key: StratumKey,
    input_bytes: u64,
    candidates: Vec<Candidate>,
}

/// An item that can be stratified and estimated: a known input kind and both
/// dimensions present. Anything else is skipped, matching today's contract, and
/// this is the single place eligibility is decided.
struct Eligible {
    index: usize,
    key: StratumKey,
    target_pixels: u64,
}

fn eligible(item: &EstimateItem, index: usize, settings: &ConvertSettings) -> Option<Eligible> {
    let (width, height) = item.width.zip(item.height)?;
    let kind = InputKind::from_path(Path::new(&item.path))?;
    Some(Eligible {
        index,
        key: StratumKey {
            kind: kind.label(),
            size: SizeClass::from_pixels(width as u64 * height as u64),
            capped: is_capped(width, height, settings.max_dimension),
        },
        target_pixels: target_pixels(width, height, settings.max_dimension),
    })
}

/// `true` when the target dimensions are smaller than the source, i.e. the
/// resize cap really is doing work.
fn is_capped(width: u32, height: u32, max_dimension: Option<u32>) -> bool {
    target_pixels(width, height, max_dimension) < width as u64 * height as u64
}

/// Group eligible items into strata, then order the strata by total source mass
/// so the sampling budget lands where the total is decided.
///
/// `input_bytes_of` is called exactly once per eligible item, which lets the
/// caller do the single `std::fs::metadata` stat there instead of holding a
/// parallel array.
fn stratify(
    items: &[EstimateItem],
    settings: &ConvertSettings,
    mut input_bytes_of: impl FnMut(usize) -> u64,
) -> Vec<Stratum> {
    let mut grouped: BTreeMap<StratumKey, Vec<Candidate>> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let Some(entry) = eligible(item, index, settings) else {
            continue;
        };
        grouped.entry(entry.key).or_default().push(Candidate {
            index: entry.index,
            path: item.path.clone(),
            target_pixels: entry.target_pixels,
            input_bytes: input_bytes_of(index),
        });
    }

    let mut strata: Vec<Stratum> = grouped
        .into_iter()
        .map(|(key, members)| Stratum {
            key,
            input_bytes: members.iter().map(|candidate| candidate.input_bytes).sum(),
            candidates: candidates(members),
        })
        .collect();
    // Heaviest first. Equal masses break by the key so the order never depends
    // on the input order or on map iteration order.
    strata.sort_by(|a, b| {
        b.input_bytes
            .cmp(&a.input_bytes)
            .then_with(|| a.key.cmp(&b.key))
    });
    strata
}

/// Median-first order: the median is the representative, and continuing in
/// sorted order wrapping to the front is the deterministic fallback when it
/// fails to encode. For five candidates the order is `[2, 3, 4, 0, 1]`.
fn candidates(mut candidates: Vec<Candidate>) -> Vec<Candidate> {
    candidates.sort_by(|a, b| {
        a.target_pixels
            .cmp(&b.target_pixels)
            .then_with(|| a.path.cmp(&b.path))
    });
    if candidates.is_empty() {
        return candidates;
    }
    let median = candidates.len() / 2;
    candidates.rotate_left(median);
    candidates
}

/// One accepted sample, tagged with the stratum it stands in for.
#[derive(Debug, Clone)]
struct AcceptedSample {
    key: StratumKey,
    sample: SampleEstimate,
}

/// The pure half of the estimator: accepted samples and eligible strata in,
/// per-item bytes out. No filesystem and no encoder, so the branch tests can
/// hand-build both inputs.
struct ComputedEstimate {
    bytes_per_pixel: f64,
    estimated_total_bytes: u64,
    total_pixels: u64,
    items: Vec<ItemEstimate>,
}

/// `Some` only when the quotient is defined; a zero denominator is never allowed
/// to produce an infinite ratio.
fn quotient(numerator: u64, denominator: u64) -> Option<f64> {
    (denominator > 0).then(|| numerator as f64 / denominator as f64)
}

/// Turn the samples into the ratio pools from §4 and apply them to every
/// eligible item in input order.
fn compute(strata: &[Stratum], samples: &[AcceptedSample]) -> ComputedEstimate {
    let mut global_out = 0;
    let mut global_in = 0;
    let mut capped_out = 0;
    let mut capped_in = 0;
    let mut uncapped_out = 0;
    let mut uncapped_in = 0;
    let mut output_pixels = 0;
    let mut per_stratum: BTreeMap<StratumKey, f64> = BTreeMap::new();

    for accepted in samples {
        let sample = &accepted.sample;
        global_out += sample.output_bytes;
        global_in += sample.input_bytes;
        output_pixels += sample.width as u64 * sample.height as u64;
        if accepted.key.capped {
            capped_out += sample.output_bytes;
            capped_in += sample.input_bytes;
        } else {
            uncapped_out += sample.output_bytes;
            uncapped_in += sample.input_bytes;
        }
        // Only a positive denominator can become a ratio. The walk discards
        // empty stats, so this is a guard, not the discard itself.
        if let Some(ratio) = quotient(sample.output_bytes, sample.input_bytes) {
            per_stratum.insert(accepted.key, ratio);
        }
    }

    let global_ratio = quotient(global_out, global_in).unwrap_or(0.0);
    let capped_ratio = quotient(capped_out, capped_in);
    let uncapped_ratio = quotient(uncapped_out, uncapped_in);
    let global_bpp = quotient(global_out, output_pixels).unwrap_or(0.0);

    let mut estimated_total_bytes = 0;
    let mut total_pixels = 0;
    let mut items = Vec::new();

    for stratum in strata {
        // A sampled stratum uses its own ratio; an unsampled one falls back to
        // the pool that matches its resize flag, and then to the global ratio
        // when that pool never got a sample.
        let pool_ratio = if stratum.key.capped {
            capped_ratio
        } else {
            uncapped_ratio
        };
        let ratio = per_stratum
            .get(&stratum.key)
            .copied()
            .or(pool_ratio)
            .unwrap_or(global_ratio);

        for candidate in &stratum.candidates {
            total_pixels += candidate.target_pixels;
            let estimated_bytes = if candidate.input_bytes == 0 || global_ratio == 0.0 {
                (global_bpp * candidate.target_pixels as f64).round() as u64
            } else {
                (candidate.input_bytes as f64 * ratio).round() as u64
            };
            estimated_total_bytes += estimated_bytes;
            items.push((
                candidate.index,
                ItemEstimate {
                    path: candidate.path.clone(),
                    estimated_bytes,
                },
            ));
        }
    }

    // Grouped by stratum on the way in; the result is one row per eligible item
    // in the caller's input order.
    items.sort_by_key(|(index, _)| *index);

    ComputedEstimate {
        bytes_per_pixel: global_bpp,
        estimated_total_bytes,
        total_pixels,
        items: items.into_iter().map(|(_, item)| item).collect(),
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into())
}

/// Encode candidates in the strata's order until each stratum has one accepted
/// sample, stopping after `MAX_SAMPLES` accepted samples. `encode` returns the
/// encoded byte length plus the encoder's dimensions.
///
/// `should_continue` is asked before every sample encode. When it returns
/// `false` the walk stops at that boundary — an encode already running is
/// allowed to finish — and the samples accepted so far are returned. That is
/// what makes a superseded estimate request cooperative: the next request's
/// generation supersedes this one, and this walk stops before spending another
/// encode on work whose result will be discarded.
///
/// A candidate is accepted only when its encode succeeds and its stat is
/// non-empty. A zero stat is discarded without encoding — it can never become a
/// denominator — and the next candidate in the stratum is tried. A stratum with
/// no accepted candidate stays unsampled and does not consume the budget.
fn sample_strata(
    strata: &[Stratum],
    mut encode: impl FnMut(&Candidate) -> Result<(u64, u32, u32), String>,
    should_continue: impl Fn() -> bool,
) -> (Vec<AcceptedSample>, Option<String>) {
    let mut accepted = Vec::new();
    // The first concrete failure is carried to the terminal error. Skipping the
    // bad sample is deliberate, but if nothing at all can be encoded the cause
    // must be reported as what it is — an encoder that cannot start must not
    // read as "unreadable images". One cause is enough: it describes the
    // condition that made every sample fail.
    let mut first_error: Option<String> = None;

    for stratum in strata {
        if accepted.len() >= MAX_SAMPLES {
            break;
        }
        for candidate in &stratum.candidates {
            if !should_continue() {
                return (accepted, first_error);
            }
            if candidate.input_bytes == 0 {
                continue;
            }
            match encode(candidate) {
                Ok((output_bytes, width, height)) => {
                    accepted.push(AcceptedSample {
                        key: stratum.key,
                        sample: SampleEstimate {
                            name: file_name(&candidate.path),
                            input_bytes: candidate.input_bytes,
                            output_bytes,
                            width,
                            height,
                        },
                    });
                    break; // one accepted sample per stratum
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
    }

    (accepted, first_error)
}

/// The no-cancellation entry point: every stratum is walked. The estimate
/// command uses [`estimate_with`] with a generation token; the tests and the
/// accuracy harness use this one.
#[cfg(test)]
pub fn estimate(
    items: &[EstimateItem],
    settings: &ConvertSettings,
) -> Result<EstimateResult, String> {
    estimate_with(items, settings, || true)
}

/// `estimate`, with a cancellation check consulted before every sample encode.
///
/// The estimate command gives each invocation a generation number; a newer
/// invocation supersedes older ones, and each older walk sees its own token go
/// false. The walk stops before the next encode and returns the samples it
/// already accepted, so a superseded job still answers with the ordinary result
/// shape (the frontend drops it because its input key no longer matches). A job
/// superseded before its first encode has nothing to compute from and returns
/// the same "could not estimate" error any unsampleable batch returns. Neither
/// path adds a field or an error variant to the IPC contract.
pub fn estimate_with(
    items: &[EstimateItem],
    settings: &ConvertSettings,
    should_continue: impl Fn() -> bool,
) -> Result<EstimateResult, String> {
    if items.is_empty() {
        return Err("nothing to estimate".into());
    }

    // One stat per eligible item, before grouping: the same number is the
    // stratum weight and the item's own estimate input. No pixel reads here;
    // dimensions come from the caller.
    let strata = stratify(items, settings, |index| {
        std::fs::metadata(&items[index].path)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    });

    if strata.is_empty() {
        // Every item was ineligible: unknown kind or missing dimensions.
        return Err("could not read image dimensions".into());
    }

    let (accepted, first_error) = sample_strata(
        &strata,
        |candidate| {
            let (bytes, width, height) =
                convert::encode_bytes(Path::new(&candidate.path), settings)?;
            Ok((bytes.len() as u64, width, height))
        },
        should_continue,
    );

    if accepted.is_empty() {
        return Err(match first_error {
            Some(cause) => format!("could not estimate from any selected image: {cause}"),
            None => "could not read any of the selected images".into(),
        });
    }

    let computed = compute(&strata, &accepted);
    let samples: Vec<SampleEstimate> = accepted.into_iter().map(|entry| entry.sample).collect();
    let sampled = samples.len();

    Ok(EstimateResult {
        bytes_per_pixel: computed.bytes_per_pixel,
        estimated_total_bytes: computed.estimated_total_bytes,
        total_pixels: computed.total_pixels,
        sampled,
        samples,
        items: computed.items,
    })
}

pub fn target_pixels(width: u32, height: u32, max_dimension: Option<u32>) -> u64 {
    let Some(max) = max_dimension else {
        return width as u64 * height as u64;
    };
    let longest = width.max(height);
    if longest <= max {
        return width as u64 * height as u64;
    }
    let scale = max as f64 / longest as f64;
    let w = (width as f64 * scale).round().max(1.0) as u64;
    let h = (height as f64 * scale).round().max(1.0) as u64;
    w * h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;
    use crate::fixture_corpus::{Fixture, fixture_path, load_manifest};
    use crate::formats::{OutputFormat, Quality};
    use std::collections::{BTreeSet, HashMap};
    use std::sync::{LazyLock, Mutex};

    fn settings(format: OutputFormat) -> ConvertSettings {
        ConvertSettings {
            format,
            quality: Quality::Balanced,
            max_dimension: None,
            output_dir: None,
            overwrite: false,
        }
    }

    fn fixture(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    fn item(path: impl Into<String>) -> EstimateItem {
        EstimateItem {
            path: path.into(),
            width: Some(40),
            height: Some(30),
        }
    }

    fn sized(path: impl Into<String>, width: u32, height: u32) -> EstimateItem {
        EstimateItem {
            path: path.into(),
            width: Some(width),
            height: Some(height),
        }
    }

    fn capped_settings(max_dimension: u32) -> ConvertSettings {
        ConvertSettings {
            max_dimension: Some(max_dimension),
            ..settings(OutputFormat::Jpeg)
        }
    }

    fn key_of(strata: &[Stratum], path: &str) -> StratumKey {
        strata
            .iter()
            .find(|stratum| stratum.candidates.iter().any(|c| c.path == path))
            .unwrap_or_else(|| panic!("no stratum holds {path}"))
            .key
    }

    // ── Helpers for the pure estimate-math tests. They hand-build strata and
    // samples so the branch tests never touch the filesystem. ──

    fn key(kind: &'static str, size: SizeClass, capped: bool) -> StratumKey {
        StratumKey { kind, size, capped }
    }

    fn cand(index: usize, path: &str, input_bytes: u64) -> Candidate {
        Candidate {
            index,
            path: path.into(),
            target_pixels: 100,
            input_bytes,
        }
    }

    fn stratum_of(key: StratumKey, candidates: Vec<Candidate>) -> Stratum {
        let input_bytes = candidates
            .iter()
            .map(|candidate| candidate.input_bytes)
            .sum();
        Stratum {
            key,
            input_bytes,
            candidates,
        }
    }

    fn accepted(
        key: StratumKey,
        input_bytes: u64,
        output_bytes: u64,
        width: u32,
        height: u32,
    ) -> AcceptedSample {
        AcceptedSample {
            key,
            sample: SampleEstimate {
                name: "sample".into(),
                input_bytes,
                output_bytes,
                width,
                height,
            },
        }
    }

    fn estimated(computed: &ComputedEstimate, path: &str) -> u64 {
        computed
            .items
            .iter()
            .find(|item| item.path == path)
            .unwrap_or_else(|| panic!("no estimate for {path}"))
            .estimated_bytes
    }

    #[test]
    fn target_pixels_respects_the_cap() {
        assert_eq!(target_pixels(4000, 3000, Some(2000)), 2000 * 1500);
        assert_eq!(target_pixels(4000, 3000, None), 4000 * 3000);
        assert_eq!(target_pixels(1000, 800, Some(2000)), 1000 * 800);
    }

    #[test]
    fn estimate_strata_split_by_kind_size_and_resize() {
        let uncapped = settings(OutputFormat::Jpeg);

        // Same 12 MP geometry, three input kinds: three strata, all Huge and
        // uncapped. An ineligible neighbour stays out entirely.
        let items = vec![
            sized("a.heic", 4000, 3000),
            sized("b.jpg", 4000, 3000),
            sized("c.png", 4000, 3000),
            EstimateItem {
                path: "d.png".into(),
                width: Some(4000),
                height: None,
            },
            sized("e.txt", 4000, 3000),
        ];
        let strata = stratify(&items, &uncapped, |_| 1_000);

        assert_eq!(strata.len(), 3);
        let mut kinds: Vec<&str> = strata.iter().map(|s| s.key.kind).collect();
        kinds.sort_unstable();
        assert_eq!(kinds, vec!["heic", "jpeg", "png"]);
        for stratum in &strata {
            assert_eq!(stratum.key.size, SizeClass::Huge);
            assert!(!stratum.key.capped, "{:?}", stratum.key);
            assert_eq!(stratum.candidates.len(), 1);
        }

        // The cap separates a 12 MP photo squeezed to 1920 px from a native
        // 1920 px image: same kind, and only the squeezed one is capped.
        let capped = capped_settings(1920);
        let items = vec![
            sized("squeezed.jpg", 4000, 3000),
            sized("native.jpg", 1920, 1080),
        ];
        let strata = stratify(&items, &capped, |_| 1_000);
        assert_eq!(strata.len(), 2);

        let squeezed = key_of(&strata, "squeezed.jpg");
        assert!(squeezed.capped, "{squeezed:?}");
        assert_eq!(squeezed.size, SizeClass::Huge);

        let native = key_of(&strata, "native.jpg");
        assert!(!native.capped, "{native:?}");
        assert_eq!(native.size, SizeClass::Medium);

        assert_eq!(squeezed.kind, native.kind);
        assert_ne!(squeezed, native);
    }

    #[test]
    fn estimate_strata_are_ordered_by_input_mass_with_stable_ties() {
        let settings = settings(OutputFormat::Jpeg);
        // Five strata: three tie at 900 bytes and must break by
        // (kind, size, capped); the two 100-byte strata follow.
        let items = vec![
            sized("a.heic", 100, 100),   // heic Tiny, 450
            sized("b.heic", 150, 150),   // heic Tiny, 450 — same stratum
            sized("c.jpg", 1920, 1080),  // jpeg Medium, 900
            sized("d.jpg", 4000, 3000),  // jpeg Huge, 900
            sized("e.heic", 4000, 3000), // heic Huge, 100
            sized("f.png", 4000, 3000),  // png Huge, 100
        ];
        let masses = [450, 450, 900, 900, 100, 100];
        let strata = stratify(&items, &settings, |i| masses[i]);

        let order: Vec<(&str, SizeClass)> = strata
            .iter()
            .map(|stratum| (stratum.key.kind, stratum.key.size))
            .collect();
        assert_eq!(
            order,
            vec![
                ("heic", SizeClass::Tiny),
                ("jpeg", SizeClass::Medium),
                ("jpeg", SizeClass::Huge),
                ("heic", SizeClass::Huge),
                ("png", SizeClass::Huge),
            ]
        );
        // The two heic Tiny files share one stratum whose mass is their sum.
        assert_eq!(strata[0].input_bytes, 900);
        assert_eq!(strata[0].candidates.len(), 2);
        assert_eq!(strata[1].input_bytes, 900);
        assert_eq!(strata[2].input_bytes, 900);
        assert_eq!(strata[3].input_bytes, 100);
        assert_eq!(strata[4].input_bytes, 100);

        // Reversing the batch changes nothing: same strata, same order, same
        // candidates.
        let mut reversed = items.clone();
        reversed.reverse();
        let mut reversed_masses = masses.to_vec();
        reversed_masses.reverse();
        let reversed_strata = stratify(&reversed, &settings, |i| reversed_masses[i]);

        let reversed_order: Vec<(&str, SizeClass)> = reversed_strata
            .iter()
            .map(|stratum| (stratum.key.kind, stratum.key.size))
            .collect();
        assert_eq!(reversed_order, order);
        assert_eq!(reversed_strata[0].input_bytes, strata[0].input_bytes);
        let paths: Vec<&str> = strata[0]
            .candidates
            .iter()
            .map(|candidate| candidate.path.as_str())
            .collect();
        let reversed_paths: Vec<&str> = reversed_strata[0]
            .candidates
            .iter()
            .map(|candidate| candidate.path.as_str())
            .collect();
        assert_eq!(paths, reversed_paths);
    }

    #[test]
    fn estimate_candidates_start_at_the_median_and_cover_the_stratum() {
        fn candidate(index: usize, pixels: u64) -> Candidate {
            Candidate {
                index,
                path: format!("/x/{index}.jpg"),
                target_pixels: pixels,
                input_bytes: 1,
            }
        }

        // Ascending target pixels means the sorted order is 0,1,2,3,4 and the
        // median is index 2.
        let five = vec![
            candidate(0, 1_000),
            candidate(1, 2_000),
            candidate(2, 3_000),
            candidate(3, 4_000),
            candidate(4, 5_000),
        ];
        let order: Vec<usize> = candidates(five).iter().map(|c| c.index).collect();
        assert_eq!(order, vec![2, 3, 4, 0, 1]);

        // The order comes from the sort, not from the arrival order.
        let shuffled = vec![
            candidate(3, 4_000),
            candidate(0, 1_000),
            candidate(4, 5_000),
            candidate(1, 2_000),
            candidate(2, 3_000),
        ];
        let order: Vec<usize> = candidates(shuffled).iter().map(|c| c.index).collect();
        assert_eq!(order, vec![2, 3, 4, 0, 1]);

        // Equal target pixels break by path, so ties are stable too.
        let mut tied = vec![
            candidate(0, 3_000),
            candidate(1, 3_000),
            candidate(2, 3_000),
        ];
        tied[0].path = "/x/c.jpg".into();
        tied[1].path = "/x/a.jpg".into();
        tied[2].path = "/x/b.jpg".into();
        let ordered = candidates(tied);
        let paths: Vec<&str> = ordered
            .iter()
            .map(|candidate| candidate.path.as_str())
            .collect();
        assert_eq!(paths, vec!["/x/b.jpg", "/x/c.jpg", "/x/a.jpg"]);

        assert!(candidates(Vec::new()).is_empty());
    }

    #[test]
    fn estimate_samples_at_most_six_strata() {
        // Eight distinct strata: every kind at the same Huge geometry, plus a
        // Tiny JPEG.
        let items = vec![
            sized("a.heic", 4000, 3000),
            sized("b.jpg", 4000, 3000),
            sized("c.png", 4000, 3000),
            sized("d.webp", 4000, 3000),
            sized("e.tiff", 4000, 3000),
            sized("f.bmp", 4000, 3000),
            sized("g.gif", 4000, 3000),
            sized("h.jpg", 100, 100),
        ];
        // Descending masses: the input order is also the stratum order.
        let strata = stratify(&items, &settings(OutputFormat::Jpeg), |index| {
            800 - 100 * index as u64
        });
        assert_eq!(strata.len(), 8);
        assert!(strata.len() > MAX_SAMPLES);

        let (accepted, error) = sample_strata(&strata, |_| Ok((1_000, 10, 10)), || true);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(accepted.len(), MAX_SAMPLES);

        // The budget went to the six heaviest strata, one sample each.
        let sampled: Vec<StratumKey> = accepted.iter().map(|entry| entry.key).collect();
        let expected: Vec<StratumKey> = strata
            .iter()
            .take(MAX_SAMPLES)
            .map(|stratum| stratum.key)
            .collect();
        assert_eq!(sampled, expected);
        assert!(accepted.iter().all(|entry| entry.key != strata[7].key));
    }

    // ── Cooperative sampling (Task 13) ──────────────────────────────────────

    /// Three distinct strata with one candidate each: the walk has three encodes
    /// available, so a token that changes between them proves where it stopped.
    fn one_candidate_strata() -> Vec<Stratum> {
        vec![
            stratum_of(
                key("jpeg", SizeClass::Tiny, false),
                vec![cand(0, "/x/a.jpg", 1_000)],
            ),
            stratum_of(
                key("jpeg", SizeClass::Small, false),
                vec![cand(1, "/x/b.jpg", 1_000)],
            ),
            stratum_of(
                key("jpeg", SizeClass::Medium, false),
                vec![cand(2, "/x/c.jpg", 1_000)],
            ),
        ]
    }

    /// A superseded job must not start another encode: with the token going
    /// false after one encode, exactly one of the three candidates is encoded
    /// and the sample it produced is still returned.
    #[test]
    fn a_superseded_estimate_stops_before_the_next_encode() {
        let strata = one_candidate_strata();
        let encodes = std::cell::Cell::new(0usize);

        let (accepted, error) = sample_strata(
            &strata,
            |_| {
                encodes.set(encodes.get() + 1);
                Ok((400, 10, 10))
            },
            || encodes.get() < 1,
        );

        assert_eq!(encodes.get(), 1, "the walk must not start a second encode");
        assert!(error.is_none(), "{error:?}");
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].sample.name, "a.jpg");
    }

    /// A job superseded before its first boundary encodes nothing at all; the
    /// public wrapper turns that into the ordinary no-sample error.
    #[test]
    fn a_superseded_estimate_does_not_encode_before_its_first_boundary() {
        let strata = one_candidate_strata();
        let encodes = std::cell::Cell::new(0usize);

        let (accepted, error) = sample_strata(
            &strata,
            |_| {
                encodes.set(encodes.get() + 1);
                Ok((400, 10, 10))
            },
            || false,
        );

        assert_eq!(encodes.get(), 0);
        assert!(accepted.is_empty());
        assert!(error.is_none(), "{error:?}");

        let items = [item(fixture("photo.png"))];
        let err = estimate_with(&items, &settings(OutputFormat::Jpeg), || false)
            .expect_err("a superseded job that encoded nothing cannot estimate");
        assert_eq!(err, "could not read any of the selected images");
    }

    /// A current token walks every stratum, the same path `estimate` takes.
    #[test]
    fn a_current_estimate_token_completes_the_walk() {
        let strata = one_candidate_strata();
        let encodes = std::cell::Cell::new(0usize);

        let (accepted, error) = sample_strata(
            &strata,
            |_| {
                encodes.set(encodes.get() + 1);
                Ok((400, 10, 10))
            },
            || true,
        );

        assert!(error.is_none(), "{error:?}");
        assert_eq!(encodes.get(), 3);
        assert_eq!(accepted.len(), 3);
    }

    #[test]
    fn estimate_with_a_current_token_matches_estimate() {
        let items = [item(fixture("photo.png"))];
        let settings = settings(OutputFormat::Jpeg);

        let plain = estimate(&items, &settings).expect("the fixture samples");
        let checked = estimate_with(&items, &settings, || true).expect("the fixture samples");

        assert_eq!(plain.estimated_total_bytes, checked.estimated_total_bytes);
        assert_eq!(plain.sampled, checked.sampled);
        assert_eq!(plain.samples.len(), checked.samples.len());
    }

    #[test]
    fn estimate_unsampled_strata_use_the_pooled_ratio() {
        let sampled_key = key("jpeg", SizeClass::Huge, false);
        let open_key = key("png", SizeClass::Huge, false);
        let squeezed_key = key("heic", SizeClass::Huge, true);

        let strata = vec![
            stratum_of(sampled_key, vec![cand(0, "/x/sampled.jpg", 1_000)]),
            stratum_of(open_key, vec![cand(1, "/x/open.png", 2_000)]),
            stratum_of(squeezed_key, vec![cand(2, "/x/squeezed.heic", 2_000)]),
        ];
        // Three distinct numbers so a wrong branch cannot pass by coincidence:
        // the sampled stratum is 500/1000 = 0.5, the uncapped pool (both
        // uncapped samples) is 1400/2000 = 0.7, the capped pool is 300/1000 =
        // 0.3, and the global ratio is 1700/3000 ≈ 0.567.
        let samples = vec![
            accepted(sampled_key, 1_000, 500, 10, 10),
            accepted(key("webp", SizeClass::Huge, false), 1_000, 900, 10, 10),
            accepted(key("webp", SizeClass::Huge, true), 1_000, 300, 10, 10),
        ];
        let computed = compute(&strata, &samples);

        assert_eq!(estimated(&computed, "/x/sampled.jpg"), 500); // ratio_s = 0.5
        assert_eq!(estimated(&computed, "/x/open.png"), 1_400); // uncapped 0.7
        assert_eq!(estimated(&computed, "/x/squeezed.heic"), 600); // capped 0.3

        // With no capped sample the capped pool is empty, so an unsampled capped
        // stratum falls back to the global ratio. Every sample is uncapped here,
        // so the global ratio coincides with the uncapped pool by construction;
        // what this rules out is the bytes-per-pixel fallback (1400/200 px = 7
        // bpp * 100 px would be 700).
        let strata = vec![
            stratum_of(sampled_key, vec![cand(0, "/x/sampled.jpg", 1_000)]),
            stratum_of(squeezed_key, vec![cand(1, "/x/squeezed.heic", 2_000)]),
        ];
        let samples = vec![
            accepted(sampled_key, 1_000, 500, 10, 10),
            accepted(key("webp", SizeClass::Huge, false), 1_000, 900, 10, 10),
        ];
        let computed = compute(&strata, &samples);

        assert_eq!(estimated(&computed, "/x/squeezed.heic"), 1_400);
    }

    #[test]
    fn estimate_samples_with_zero_input_bytes_are_discarded() {
        let jpeg_key = key("jpeg", SizeClass::Small, false);
        // Median-first order places the empty stat first, so the walk has to
        // move on within the stratum rather than divide by zero.
        let strata = vec![stratum_of(
            jpeg_key,
            vec![cand(0, "/x/empty.jpg", 0), cand(1, "/x/real.jpg", 1_000)],
        )];

        let (accepted, error) = sample_strata(&strata, |_| Ok((400, 10, 10)), || true);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].sample.name, "real.jpg");
        assert_eq!(accepted[0].sample.input_bytes, 1_000);

        let computed = compute(&strata, &accepted);
        assert!(computed.bytes_per_pixel.is_finite());
        // The real sample's ratio is 400/1000 = 0.4, and the zero-byte item
        // falls back to 400 output bytes / 100 pixels = 4 bpp * 100 target px.
        assert_eq!(estimated(&computed, "/x/real.jpg"), 400);
        assert_eq!(estimated(&computed, "/x/empty.jpg"), 400);
    }

    #[test]
    fn estimate_zero_byte_inputs_fall_back_to_pixels() {
        // A real empty file in the same stratum as a working fixture: its stat is
        // zero, so it cannot be sampled and is estimated from the measured bpp.
        let dir = tempfile::tempdir().expect("tempdir");
        let empty = dir.path().join("zero.png");
        std::fs::write(&empty, b"").expect("write empty file");

        let items = [
            item(empty.to_string_lossy().into_owned()),
            item(fixture("photo.png")),
        ];
        let result =
            estimate(&items, &settings(OutputFormat::Jpeg)).expect("one sample carries it");

        assert_eq!(result.sampled, 1);
        assert_eq!(result.samples[0].name, "photo.png");

        let zero = result
            .items
            .iter()
            .find(|entry| entry.path == items[0].path)
            .expect("one row per eligible item");
        let expected = (result.bytes_per_pixel * target_pixels(40, 30, None) as f64).round() as u64;
        assert_eq!(zero.estimated_bytes, expected);
        assert!(zero.estimated_bytes > 0);
    }

    #[test]
    fn item_estimates_sum_to_the_total() {
        let items = [
            item(fixture("garbage.png")),
            item(fixture("photo.png")),
            item(fixture("alpha.png")),
            // Not an eligible input: unknown kind, so it gets no row.
            item(fixture("notes.txt")),
        ];
        let result = estimate(&items, &settings(OutputFormat::Jpeg))
            .expect("working samples should carry the estimate");

        // One row per eligible input, in input order.
        assert_eq!(result.items.len(), items.len() - 1);
        let paths: Vec<&str> = result
            .items
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        let expected: Vec<&str> = items[..items.len() - 1]
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        assert_eq!(paths, expected);

        let sum: u64 = result.items.iter().map(|entry| entry.estimated_bytes).sum();
        assert_eq!(result.estimated_total_bytes, sum);
        assert!(sum > 0);
        assert_eq!(result.total_pixels, (items.len() - 1) as u64 * 1_200);
    }

    // ── Accuracy harness (Task 3) ───────────────────────────────────────────
    //
    // Integration-style, but here because the estimator is the subject. These
    // tests read the committed mixed-batch corpus (never a regenerated fixture),
    // measure the estimator against independent encodes of every item, and
    // compare against the spec's bar. Nothing here tunes the bar or the
    // estimator; a failure is a finding.

    /// The spec's accuracy bar: `|estimate - actual| / actual <= 0.20`.
    const ACCURACY_BAR: f64 = 0.20;

    /// The spec's PNG-heavy allowance: `|estimate - actual| / actual <= 0.30`
    /// when PNG source pixels dominate the batch.
    const PNG_HEAVY_BAR: f64 = 0.30;

    /// The PNG-heavy label is only honest above this share of source pixels.
    const PNG_HEAVY_MIN_SHARE: f64 = 0.75;

    /// The two synthesized dense fixtures: 1600x1200 8-bit RGB.
    const DENSE_PNG_WIDTH: u32 = 1600;
    const DENSE_PNG_HEIGHT: u32 = 1200;

    /// Per-file constants for the dense fixtures. Different seeds mean the two
    /// files are different images, so they are not byte-identical.
    const DENSE_PNG_SEED_A: u64 = 0x5EED_0000_0000_00A1;
    const DENSE_PNG_SEED_B: u64 = 0x5EED_0000_0000_00B2;

    /// One ground-truth encode: item path, output format, preset, and resize cap.
    /// The preset is normalized for PNG output, which ignores it.
    type GroundTruthKey = (String, &'static str, u8, Option<u32>);

    /// Process-wide encoded byte lengths. The lock is held across the encode, so
    /// parallel test threads measure a fixture/config exactly once and every
    /// later lookup is a cache hit.
    static GROUND_TRUTH: LazyLock<Mutex<HashMap<GroundTruthKey, u64>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    /// A stable, hashable name for an output format. `OutputFormat` is not
    /// `Hash`, and the application enum stays untouched.
    fn format_label(format: OutputFormat) -> &'static str {
        match format {
            OutputFormat::Jpeg => "jpeg",
            OutputFormat::Png => "png",
            OutputFormat::Heic => "heic",
        }
    }

    /// The preset part of the cache key. PNG output ignores quality (feature 02's
    /// matrix proves it), so all four presets must share one measurement.
    fn quality_key(format: OutputFormat, quality: Quality) -> u8 {
        if format == OutputFormat::Png {
            return 0;
        }
        match quality {
            Quality::Smallest => 1,
            Quality::Balanced => 2,
            Quality::High => 3,
            Quality::Maximum => 4,
        }
    }

    /// The independent ground truth for one item at one settings value: the
    /// length of what `convert::encode_bytes` actually produces. The estimator's
    /// own sample encodes are a separate call and never feed this number.
    fn actual_bytes(path: &str, settings: &ConvertSettings) -> u64 {
        let key = (
            path.to_string(),
            format_label(settings.format),
            quality_key(settings.format, settings.quality),
            settings.max_dimension,
        );
        // Release the cache lock across the encode so the capped-photo sweep can
        // measure independent configurations in parallel. Unique keys are never
        // encoded twice by that sweep; a cross-test duplicate can only waste an
        // encode, never change a number.
        {
            let cache = GROUND_TRUTH
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(bytes) = cache.get(&key) {
                return *bytes;
            }
        }

        let label = format!(
            "ground truth {} (format {}, preset {:?}, cap {:?})",
            path, key.1, settings.quality, settings.max_dimension
        );
        let (bytes, _, _) = convert::encode_bytes(Path::new(path), settings)
            .unwrap_or_else(|err| panic!("{label}: encode failed: {err}"));
        let len = bytes.len() as u64;
        GROUND_TRUTH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key, len);
        len
    }

    /// The manifest's mixed-batch fixtures. The spec names exactly thirteen, and
    /// the list is pinned so a corpus edit cannot silently change what the
    /// accuracy bars were measured on.
    fn mixed_batch() -> Vec<Fixture> {
        let manifest = load_manifest();
        let batch: Vec<Fixture> = manifest
            .fixtures
            .into_iter()
            .filter(|fixture| fixture.tags.iter().any(|tag| tag == "mixed-batch"))
            .collect();
        assert_eq!(
            batch.len(),
            13,
            "the mixed batch must hold exactly 13 fixtures; found {}",
            batch.len()
        );

        let mut files: Vec<&str> = batch.iter().map(|fixture| fixture.file.as_str()).collect();
        files.sort_unstable();
        assert_eq!(
            files,
            vec![
                "mix-01-portrait.heic",
                "mix-02-landscape.heic",
                "mix-03-square.heic",
                "mix-04-wide.heic",
                "mix-05-phone.jpg",
                "mix-06-camera.jpg",
                "mix-07-thumb.jpg",
                "mix-08-screenshot.png",
                "mix-09-screenshot-wide.png",
                "mix-10-menu.png",
                "mix-11-illustration.webp",
                "mix-12-scan.tiff",
                "mix-13-fullres.png",
            ],
            "the mixed batch is not the 13 fixtures the spec defines"
        );
        batch
    }

    /// `EstimateItem`s for a fixture set, with dimensions read through the app's
    /// own `decode::dimensions` path rather than copied from the manifest, so the
    /// harness exercises the same lookup the real scan does.
    fn estimate_items(fixtures: &[Fixture]) -> Vec<EstimateItem> {
        fixtures
            .iter()
            .map(|fixture| item_at(&fixture_path(&fixture.file)))
            .collect()
    }

    /// One `EstimateItem` from the app's own dimension lookup. Synthesized files
    /// and committed fixtures take the same path here, so the harness never
    /// trusts a hand-copied width or height.
    fn item_at(path: &Path) -> EstimateItem {
        let kind = InputKind::from_path(path)
            .unwrap_or_else(|| panic!("{}: unsupported input extension", path.display()));
        let (width, height) = decode::dimensions(path, kind)
            .unwrap_or_else(|| panic!("{}: decode::dimensions returned nothing", path.display()));
        EstimateItem {
            path: path.to_string_lossy().into_owned(),
            width: Some(width),
            height: Some(height),
        }
    }

    /// The single-format subset of a batch, by manifest kind.
    fn of_kind(batch: &[Fixture], kind: &str) -> Vec<Fixture> {
        batch
            .iter()
            .filter(|fixture| fixture.kind == kind)
            .cloned()
            .collect()
    }

    /// The spec's sweep: every preset, every output format, with and without the
    /// 1920 px cap.
    const SWEEP_PRESETS: [Quality; 4] = [
        Quality::Smallest,
        Quality::Balanced,
        Quality::High,
        Quality::Maximum,
    ];
    const SWEEP_FORMATS: [OutputFormat; 3] =
        [OutputFormat::Jpeg, OutputFormat::Png, OutputFormat::Heic];
    const SWEEP_CAPS: [Option<u32>; 2] = [None, Some(1920)];

    #[derive(Debug, Clone, Copy)]
    struct Configuration {
        format: OutputFormat,
        quality: Quality,
        cap: Option<u32>,
    }

    impl Configuration {
        fn settings(self) -> ConvertSettings {
            ConvertSettings {
                format: self.format,
                quality: self.quality,
                max_dimension: self.cap,
                output_dir: None,
                overwrite: false,
            }
        }

        /// Names all three sweep axes, so every printed line and every failure
        /// is unambiguous.
        fn label(self) -> String {
            let cap = match self.cap {
                Some(px) => format!("{px}px"),
                None => "none".to_string(),
            };
            format!(
                "format={} preset={:?} cap={cap}",
                format_label(self.format),
                self.quality
            )
        }
    }

    fn configurations() -> Vec<Configuration> {
        configurations_for_caps(&SWEEP_CAPS)
    }

    /// The same preset × format sweep over an arbitrary cap set. The capped-photo
    /// batch sweeps `{1280, 1920, 2560}`; every other batch keeps `{none, 1920}`.
    fn configurations_for_caps(caps: &[Option<u32>]) -> Vec<Configuration> {
        let mut all = Vec::new();
        for quality in SWEEP_PRESETS {
            for format in SWEEP_FORMATS {
                for &cap in caps {
                    all.push(Configuration {
                        format,
                        quality,
                        cap,
                    });
                }
            }
        }
        all
    }

    #[derive(Debug, Clone)]
    struct Measurement {
        configuration: Configuration,
        estimated: u64,
        actual: u64,
        samples: usize,
        /// The accepted samples behind `samples`, one per sampled stratum. The
        /// capped-photo accuracy test needs them to prove that an unsampled
        /// capped stratum was estimated from the capped pool rather than from a
        /// synthetic unit fixture.
        sample_records: Vec<SampleEstimate>,
        /// One entry per item that got both an estimate and an independent
        /// encode: the rows the harness reports (and never bounds).
        rows: Vec<RowMeasurement>,
        /// Items with no estimate row (the estimator withheld a prediction).
        /// They are outside the row bar — there is no prediction to judge — but
        /// they are counted and printed so a batch cannot shrink its judged
        /// rows silently.
        unestimated: Vec<String>,
    }

    impl Measurement {
        /// The spec's metric: absolute relative deviation of the batch total.
        fn deviation(&self) -> f64 {
            (self.estimated as f64 - self.actual as f64).abs() / self.actual as f64
        }

        /// The row with the largest deviation, or `None` when no row was judged.
        /// Reported only; the batch total is the single asserted value.
        fn worst_row(&self) -> Option<&RowMeasurement> {
            (!self.rows.is_empty()).then(|| worst_row(&self.rows))
        }
    }

    /// One row of the accuracy harness: the estimator's own prediction for one
    /// file, and the independent encode of that same file at the same settings.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct RowMeasurement {
        path: String,
        estimated: u64,
        actual: u64,
    }

    impl RowMeasurement {
        /// The spec's per-row metric: `|estimate - actual| / actual`.
        ///
        /// A zero `actual` cannot be a denominator. It is real encoder output,
        /// so zero means the row was not measurable: an all-zero row contributes
        /// 0%, and a non-zero estimate with no bytes produced is infinite, which
        /// fails every finite bar. Neither case is silently dropped.
        fn deviation(&self) -> f64 {
            if self.actual == 0 {
                return if self.estimated == 0 {
                    0.0
                } else {
                    f64::INFINITY
                };
            }
            (self.estimated as f64 - self.actual as f64).abs() / self.actual as f64
        }

        /// Names the path and all three numbers, so a failure is actionable
        /// without re-running the harness.
        fn detail(&self) -> String {
            let deviation = self.deviation();
            let deviation = if deviation.is_finite() {
                format!("{:.2}%", deviation * 100.0)
            } else {
                "undefined (actual=0)".to_string()
            };
            format!(
                "row {} estimate={} actual={} deviation={deviation}",
                self.path, self.estimated, self.actual
            )
        }
    }

    /// The row with the largest deviation. Ties break by path so the reported
    /// worst row never depends on map or iteration order.
    fn worst_row(rows: &[RowMeasurement]) -> &RowMeasurement {
        rows.iter()
            .max_by(|a, b| {
                a.deviation()
                    .total_cmp(&b.deviation())
                    .then_with(|| b.path.cmp(&a.path))
            })
            .expect("the caller has already rejected an empty row set")
    }

    /// The only structural assertion in the row reporting: a configuration that
    /// judged zero rows is a reduced or mislabelled run, and its "worst row"
    /// would be a fiction. This bounds no row — it only refuses a vacuous pass.
    fn assert_rows_reported(rows: &[RowMeasurement], unestimated: &[String], label: &str) {
        assert!(
            !rows.is_empty(),
            "{label}: judged no row ({} unestimated); an accuracy configuration must report at least one row",
            unestimated.len()
        );
    }

    /// Join the estimator's per-item predictions to the independent encodes:
    /// one judged row per item that got a prediction, the paths of items that
    /// got none, and the batch's actual total. An item with no prediction is
    /// outside the row report — there is nothing to compare it to — but it is
    /// counted so the printed line cannot hide a withheld row.
    fn judged_rows(
        items: &[EstimateItem],
        predictions: &HashMap<&str, u64>,
        mut actual_of: impl FnMut(&str) -> u64,
    ) -> (Vec<RowMeasurement>, Vec<String>, u64) {
        let mut rows = Vec::new();
        let mut unestimated = Vec::new();
        let mut actual = 0;
        for item in items {
            let bytes = actual_of(&item.path);
            actual += bytes;
            match predictions.get(item.path.as_str()) {
                Some(&estimated) => rows.push(RowMeasurement {
                    path: item.path.clone(),
                    estimated,
                    actual: bytes,
                }),
                None => unestimated.push(item.path.clone()),
            }
        }
        (rows, unestimated, actual)
    }

    /// One configuration: the estimator's total versus every item encoded at the
    /// same settings value, plus the per-item rows the harness reports.
    fn measure(items: &[EstimateItem], configuration: Configuration) -> Measurement {
        let settings = configuration.settings();
        let result = estimate(items, &settings).unwrap_or_else(|err| {
            panic!(
                "{}: estimate failed on {} items: {err}",
                configuration.label(),
                items.len()
            )
        });
        let predictions: HashMap<&str, u64> = result
            .items
            .iter()
            .map(|row| (row.path.as_str(), row.estimated_bytes))
            .collect();

        let (rows, unestimated, actual) =
            judged_rows(items, &predictions, |path| actual_bytes(path, &settings));
        assert!(
            actual > 0,
            "{}: the ground-truth encode produced no bytes",
            configuration.label()
        );

        Measurement {
            configuration,
            estimated: result.estimated_total_bytes,
            actual,
            samples: result.sampled,
            sample_records: result.samples.clone(),
            rows,
            unestimated,
        }
    }

    /// Run the whole sweep over one batch at the 20% bar. The PNG-heavy batch
    /// has its own allowance, so it calls `sweep_with_configurations` directly.
    fn sweep(batch: &str, items: &[EstimateItem]) -> Measurement {
        sweep_with_bar(batch, items, ACCURACY_BAR, "")
    }

    /// Run the whole sweep over one batch at the 20% bar with an extra
    /// per-configuration check. `check` runs after the total bar and row
    /// reporting, so a specialized batch (the capped-photo sweep) can assert
    /// properties of the strata the public result used without duplicating the
    /// sweep's reporting.
    fn sweep_with_bar(batch: &str, items: &[EstimateItem], bar: f64, note: &str) -> Measurement {
        sweep_with_configurations(batch, items, bar, note, configurations(), |_, _| {})
    }

    /// Run the whole sweep over one batch, printing one line per configuration
    /// (batch total, sample count, judged and un-estimated row counts) plus that
    /// configuration's worst row, and the worst line at the end. `note` is
    /// appended to the worst line so a batch can print a fact it had to measure
    /// (the PNG pixel share). The first configuration outside `bar` fails with
    /// both totals, the deviation, and the sample count.
    ///
    /// Rows are reported, not bounded: the PM revised the row clause to
    /// total-only on 2026-11-25 after the measured distribution made a 35% row
    /// bar unreachable. The only row-related assertion is that a configuration
    /// judges at least one row.
    fn sweep_with_configurations(
        batch: &str,
        items: &[EstimateItem],
        bar: f64,
        note: &str,
        configurations: Vec<Configuration>,
        mut check: impl FnMut(&Configuration, &Measurement),
    ) -> Measurement {
        let mut worst: Option<Measurement> = None;
        let mut worst_row_seen: Option<(String, RowMeasurement)> = None;

        for configuration in configurations {
            let measurement = measure(items, configuration);
            let configuration_worst = report_configuration(batch, &measurement, bar);
            check(&configuration, &measurement);
            track_worst(
                &measurement,
                configuration_worst,
                &mut worst,
                &mut worst_row_seen,
            );
        }

        finish_sweep(batch, note, worst, worst_row_seen)
    }

    /// The parallel half of the same sweep, used only by the capped-photo batch
    /// (_T4-20261125_): encoding a 3/6/9 MP photo at every preset and format is
    /// the test's cost, and each configuration is independent. PNG output
    /// ignores the preset (`quality_key` returns 0 for it), so the four PNG
    /// presets share one measurement and are reported four times; JPEG and HEIC
    /// presets differ and are measured separately.
    fn sweep_capped_photos_parallel(
        batch: &str,
        items: &[EstimateItem],
        bar: f64,
        note: &str,
        configurations: Vec<Configuration>,
        mut check: impl FnMut(&Configuration, &Measurement),
    ) -> Measurement {
        use rayon::prelude::*;

        let measure_key = |configuration: &Configuration| {
            (
                format_label(configuration.format),
                quality_key(configuration.format, configuration.quality),
                configuration.cap,
            )
        };

        let mut seen = BTreeSet::new();
        let mut unique = Vec::new();
        for configuration in &configurations {
            if seen.insert(measure_key(configuration)) {
                unique.push(*configuration);
            }
        }

        let measurements: Vec<Measurement> = {
            // Use half the cores: the rest of the test binary's suites run at the
            // same time, and an eight-way sweep starves them (measured 2026-11-25).
            // Half keeps this batch the critical path only when it would be anyway.
            let threads = (rayon::current_num_threads() / 2).max(1);
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("build the capped-photo rayon pool");
            pool.install(|| {
                unique
                    .par_iter()
                    .map(|configuration| measure(items, *configuration))
                    .collect()
            })
        };
        let by_key: HashMap<_, _> = unique
            .into_iter()
            .zip(measurements)
            .map(|(configuration, measurement)| (measure_key(&configuration), measurement))
            .collect();

        let mut worst: Option<Measurement> = None;
        let mut worst_row_seen: Option<(String, RowMeasurement)> = None;

        for configuration in configurations {
            let mut measurement = by_key
                .get(&measure_key(&configuration))
                .unwrap_or_else(|| panic!("no measurement for {}", configuration.label()))
                .clone();
            // The shared measurement was taken under the canonical preset; the
            // totals are identical, and the line must name the preset that was
            // asked for.
            measurement.configuration = configuration;

            let configuration_worst = report_configuration(batch, &measurement, bar);
            check(&configuration, &measurement);
            track_worst(
                &measurement,
                configuration_worst,
                &mut worst,
                &mut worst_row_seen,
            );
        }

        finish_sweep(batch, note, worst, worst_row_seen)
    }

    /// Print one configuration's totals and its worst row, assert the total bar
    /// and the zero-row guard, and return that configuration's worst row.
    fn report_configuration(batch: &str, measurement: &Measurement, bar: f64) -> RowMeasurement {
        let deviation = measurement.deviation();
        let detail = format!(
            "{batch}: {} estimate={} actual={} deviation={:.2}% samples={}",
            measurement.configuration.label(),
            measurement.estimated,
            measurement.actual,
            deviation * 100.0,
            measurement.samples
        );
        println!("{detail}");
        assert!(
            deviation <= bar,
            "{detail} exceeds the {:.0}% bar",
            bar * 100.0
        );

        let row_label = format!("{batch}: {}", measurement.configuration.label());
        assert_rows_reported(&measurement.rows, &measurement.unestimated, &row_label);
        let configuration_worst = measurement
            .worst_row()
            .expect("the zero-row guard just rejected an empty row set");
        println!(
            "{row_label}: rows={} unestimated={} worst {} (reported, not asserted)",
            measurement.rows.len(),
            measurement.unestimated.len(),
            configuration_worst.detail()
        );
        configuration_worst.clone()
    }

    fn track_worst(
        measurement: &Measurement,
        configuration_worst: RowMeasurement,
        worst: &mut Option<Measurement>,
        worst_row_seen: &mut Option<(String, RowMeasurement)>,
    ) {
        let is_worst_row = worst_row_seen
            .as_ref()
            .is_none_or(|(_, current)| configuration_worst.deviation() > current.deviation());
        if is_worst_row {
            worst_row_seen.replace((measurement.configuration.label(), configuration_worst));
        }

        if worst
            .as_ref()
            .is_none_or(|current| measurement.deviation() > current.deviation())
        {
            worst.replace(measurement.clone());
        }
    }

    fn finish_sweep(
        batch: &str,
        note: &str,
        worst: Option<Measurement>,
        worst_row_seen: Option<(String, RowMeasurement)>,
    ) -> Measurement {
        let worst = worst.expect("the sweep always has at least one configuration");
        println!(
            "{batch}: worst {} estimate={} actual={} deviation={:.2}% samples={}{note}",
            worst.configuration.label(),
            worst.estimated,
            worst.actual,
            worst.deviation() * 100.0,
            worst.samples
        );
        let (label, row) = worst_row_seen.expect("every measured configuration reports a row");
        println!(
            "{batch}: worst {} ({label}, reported not asserted)",
            row.detail()
        );
        worst
    }

    // ── Per-row reporting: worst row, un-estimated rows, zero-row guard ─────
    //
    // The batch total is the only asserted value. Rows are reported so a
    // regression is visible to whoever reads the run, and a configuration that
    // judges no row fails so a reduced run cannot pass vacuously. Nothing here
    // bounds a row's deviation.

    fn row(path: &str, estimated: u64, actual: u64) -> RowMeasurement {
        RowMeasurement {
            path: path.into(),
            estimated,
            actual,
        }
    }

    /// The message of a caught panic, whichever payload type the assertion used.
    fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
        if let Some(text) = payload.downcast_ref::<String>() {
            text.clone()
        } else if let Some(text) = payload.downcast_ref::<&str>() {
            (*text).to_string()
        } else {
            "non-string panic payload".to_string()
        }
    }

    #[test]
    fn the_worst_row_line_names_the_path_and_all_three_numbers() {
        // The review's own cited row, as a judge would read it. This is the
        // line every accuracy configuration prints; it names all four facts.
        let worst = row("/fixtures/mix-10-menu.png", 4_800, 20_100);
        let detail = worst.detail();
        assert!(detail.contains("/fixtures/mix-10-menu.png"), "{detail}");
        assert!(detail.contains("estimate=4800"), "{detail}");
        assert!(detail.contains("actual=20100"), "{detail}");
        assert!(detail.contains("deviation=76.12%"), "{detail}");

        // `worst_row` picks the largest deviation regardless of insertion order.
        let rows = vec![
            row("/x/good.png", 1_000, 1_000),
            row("/x/bad.png", 4_800, 20_100),
            row("/x/mid.png", 1_200, 1_000),
        ];
        assert_eq!(worst_row(&rows).path, "/x/bad.png");
    }

    #[test]
    fn rows_without_an_estimate_are_counted_but_never_judged() {
        let items = [item("/x/a.png"), item("/x/b.png"), item("/x/c.txt")];
        // The estimator withheld a prediction for c.txt: it has no row, so it
        // cannot be the worst row, but it must still be counted.
        let predictions = HashMap::from([("/x/a.png", 150_u64), ("/x/b.png", 90_u64)]);
        let (rows, unestimated, actual) = judged_rows(&items, &predictions, |_| 150);

        assert_eq!(rows.len(), 2, "one row per item with a prediction");
        assert_eq!(unestimated, vec!["/x/c.txt".to_string()]);
        assert_eq!(actual, 450, "the total still counts every encoded item");
        assert_eq!(worst_row(&rows).path, "/x/b.png");
        assert!(rows.iter().all(|row| row.path != "/x/c.txt"));
    }

    #[test]
    fn a_configuration_that_judges_no_row_fails() {
        let rows: [RowMeasurement; 0] = [];
        let unestimated = vec!["/x/a.png".to_string(), "/x/b.png".to_string()];
        let panic =
            std::panic::catch_unwind(|| assert_rows_reported(&rows, &unestimated, "empty batch"))
                .expect_err("a configuration with no judged row must not pass vacuously");
        let message = panic_message(panic.as_ref());
        assert!(message.contains("empty batch"), "{message}");
        assert!(message.contains("judged no row"), "{message}");
        assert!(message.contains("2 unestimated"), "{message}");

        // One judged row is enough: the guard bounds no row and no deviation.
        let one = [row("/x/a.png", 5_000, 100)];
        assert_rows_reported(&one, &[], "one row");
    }

    /// The zero-denominator guard is reported, never skipped: 0/0 is a true 0%,
    /// and bytes promised with none produced ranks as the worst row with an
    /// `undefined` ratio rather than a percentage.
    #[test]
    fn a_row_with_no_actual_bytes_cannot_hide_behind_the_guard() {
        assert_eq!(row("/x/empty.png", 0, 0).deviation(), 0.0);

        let phantom = row("/x/phantom.png", 5_000, 0);
        assert!(phantom.deviation().is_infinite());
        assert!(
            phantom.detail().contains("undefined (actual=0)"),
            "{}",
            phantom.detail()
        );

        let rows = [row("/x/real.png", 1_000, 1_000), phantom];
        assert_eq!(worst_row(&rows).path, "/x/phantom.png");
    }

    /// Acceptance: the 13-file mixed batch lands within 20% for all four presets,
    /// all three output formats, and both resize settings.
    #[test]
    fn estimate_is_within_twenty_percent_on_the_mixed_batch() {
        let batch = mixed_batch();
        let items = estimate_items(&batch);
        assert_eq!(
            items.len(),
            batch.len(),
            "every mixed-batch fixture must be eligible for estimation"
        );

        sweep("mixed batch", &items);
    }

    /// Acceptance: the all-JPEG and all-HEIC subsets of the mixed batch land
    /// within 20% across the same sweep. The ground-truth cache is shared with
    /// the mixed-batch test, so overlapping fixture/config measurements are not
    /// encoded twice.
    #[test]
    fn estimate_is_within_twenty_percent_on_single_format_batches() {
        let batch = mixed_batch();

        let jpeg = of_kind(&batch, "jpeg");
        let heic = of_kind(&batch, "heic");
        assert_eq!(
            jpeg.len(),
            3,
            "the mixed batch must hold exactly 3 JPEGs; found {}",
            jpeg.len()
        );
        assert_eq!(
            heic.len(),
            4,
            "the mixed batch must hold exactly 4 HEICs; found {}",
            heic.len()
        );

        sweep("jpeg batch", &estimate_items(&jpeg));
        sweep("heic batch", &estimate_items(&heic));
    }

    // ── PNG-heavy batch (Task 4) ────────────────────────────────────────────
    //
    // Two of the six items are synthesized at test time because the corpus is
    // pinned and must not grow: dense PNG pixels are what make PNG output bytes
    // content-driven, so the batch needs real noise rather than a gradient.

    /// One stateless integer hash of a pixel coordinate, a per-file seed, and a
    /// channel. There is no RNG state, no clock, and no entropy source: the same
    /// inputs always give the same byte, so the fixture is reproducible.
    fn dense_channel(x: u32, y: u32, seed: u64, channel: u64) -> u8 {
        let mut z = seed
            ^ (u64::from(x)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (u64::from(y)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ channel.wrapping_mul(0x1656_67B1_9E37_79F9);
        z = (z ^ (z >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        z = (z ^ (z >> 32)).wrapping_mul(0xA24B_AED4_963E_E407);
        z ^= z >> 32;
        (z >> 56) as u8
    }

    /// Write a 1600x1200 8-bit RGB PNG of deterministic per-pixel noise. Three
    /// channels, no clock, no RNG: only `dense_channel` decides the bytes.
    fn write_dense_png(path: &Path, seed: u64) {
        let pixels = image::RgbImage::from_fn(DENSE_PNG_WIDTH, DENSE_PNG_HEIGHT, |x, y| {
            image::Rgb([
                dense_channel(x, y, seed, 0),
                dense_channel(x, y, seed, 1),
                dense_channel(x, y, seed, 2),
            ])
        });
        pixels
            .save(path)
            .unwrap_or_else(|err| panic!("could not write {}: {err}", path.display()));
    }

    /// The six-item batch from the spec's Testing approach, in that order: two
    /// synthesized dense PNGs in `dir`, then the two committed PNGs and the two
    /// dense photos from the mixed batch.
    fn png_heavy_items(dir: &Path) -> Vec<EstimateItem> {
        let dense_a = dir.join("png-dense-a.png");
        let dense_b = dir.join("png-dense-b.png");
        write_dense_png(&dense_a, DENSE_PNG_SEED_A);
        write_dense_png(&dense_b, DENSE_PNG_SEED_B);

        let first = item_at(&dense_a);
        let second = item_at(&dense_b);
        for item in [&first, &second] {
            assert_eq!(
                (item.width, item.height),
                (Some(DENSE_PNG_WIDTH), Some(DENSE_PNG_HEIGHT)),
                "{} must decode as {DENSE_PNG_WIDTH}x{DENSE_PNG_HEIGHT}",
                item.path
            );
        }
        assert_ne!(
            std::fs::read(&dense_a).expect("read dense a"),
            std::fs::read(&dense_b).expect("read dense b"),
            "the two dense fixtures must not be byte-identical"
        );

        let mut items = vec![first, second];
        let mixed = mixed_batch();
        for name in [
            "mix-13-fullres.png",
            "mix-10-menu.png",
            "mix-02-landscape.heic",
            "mix-05-phone.jpg",
        ] {
            let fixture = mixed
                .iter()
                .find(|fixture| fixture.file == name)
                .unwrap_or_else(|| panic!("the mixed batch has no {name}"));
            items.push(item_at(&fixture_path(&fixture.file)));
        }
        items
    }

    /// Acceptance: the six-item PNG-heavy batch lands within 30% across the same
    /// sweep as the other batches, and the batch really is PNG-heavy. The
    /// ground-truth cache and sweep helpers are shared with Task 3.
    #[test]
    fn estimate_is_within_thirty_percent_on_a_png_heavy_batch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = png_heavy_items(dir.path());
        assert_eq!(
            items.len(),
            6,
            "the PNG-heavy batch must hold exactly six items"
        );

        let mut total_pixels = 0u64;
        let mut png_pixels = 0u64;
        for item in &items {
            let (width, height) = item
                .width
                .zip(item.height)
                .unwrap_or_else(|| panic!("{} must have both dimensions", item.path));
            let pixels = u64::from(width) * u64::from(height);
            total_pixels += pixels;
            let kind = InputKind::from_path(Path::new(&item.path))
                .unwrap_or_else(|| panic!("{}: unsupported input extension", item.path));
            if kind.label() == "png" {
                png_pixels += pixels;
            }
        }
        let share = png_pixels as f64 / total_pixels as f64;
        println!(
            "png-heavy batch: 6 items, {png_pixels} of {total_pixels} source pixels are PNG ({:.2}%)",
            share * 100.0
        );
        assert!(
            share >= PNG_HEAVY_MIN_SHARE,
            "the batch is only {:.2}% PNG source pixels ({png_pixels}/{total_pixels}); it must be at least {:.0}% to carry the PNG-heavy label",
            share * 100.0,
            PNG_HEAVY_MIN_SHARE * 100.0
        );

        let note = format!(
            " png_source_pixels={png_pixels}/{total_pixels} ({:.2}%)",
            share * 100.0
        );
        sweep_with_bar("png-heavy batch", &items, PNG_HEAVY_BAR, &note);
    }

    // ── Capped-photo accuracy sweep (Task 4) ────────────────────────────────
    //
    // The accuracy sweep above caps only `mix-13-fullres.png` (a flat 4032x3024
    // panel), so no capped lossy photo is ever measured. This batch generates
    // 3, 6, and 9 MP photo-like JPEGs and sweeps {1280, 1920, 2560}. The corpus
    // is pinned and must not grow, so the fixtures are synthesized at test time
    // from a stateless hash: no clock, no RNG, the same bytes every run.

    /// The caps the review asks for. 1080 and 4096 are also UI options but are
    /// outside the spec's sweep; `docs/BEHAVIOR.md` §3 discloses them as
    /// unmeasured rather than implying five caps of evidence.
    const CAPPED_CAPS: [Option<u32>; 3] = [Some(1280), Some(1920), Some(2560)];

    /// 3:2 photos at 3, 6, and 9 MP. The estimator's 2M/5M/10M thresholds put
    /// 3 MP in `Medium` and both 6 and 9 MP in `Large`; the 6 and 9 MP photos
    /// therefore share one capped stratum while having different source sizes.
    const CAPPED_PHOTO_SIZES: [(u32, u32); 3] = [
        (2_121, 1_414), // 2,999,094 px ≈ 3 MP -> Medium
        (3_000, 2_000), // 6,000,000 px      -> Large
        (3_674, 2_449), // 8,997,626 px ≈ 9 MP -> Large
    ];
    const CAPPED_PHOTO_SEEDS: [u64; 3] = [
        0x0CA9_0000_0000_0001,
        0x0CA9_0000_0000_0002,
        0x0CA9_0000_0000_0003,
    ];

    /// Witness geometry. Every witness's longest edge is 2561 px — one past the
    /// widest cap — so each witness stratum is capped at 1280, 1920, and 2560.
    /// Three Tiny witnesses and one Small witness, in distinct input kinds, make
    /// the batch's stratum count exceed `MAX_SAMPLES` without adding more large
    /// photos: with the three photos there are seven strata for six slots, so
    /// exactly one stratum is unsampled.
    const WITNESS_TINY: (u32, u32) = (2_561, 96); // 245,856 px -> Tiny
    const WITNESS_SMALL: (u32, u32) = (2_561, 480); // 1,229,280 px -> Small
    const WITNESS_SEEDS: [u64; 4] = [
        0x0CA9_0000_0000_1001,
        0x0CA9_0000_0000_1002,
        0x0CA9_0000_0000_1003,
        0x0CA9_0000_0000_1004,
    ];

    /// A cheap photo-like pixel: a diagonal tone ramp plus blocky texture, so
    /// lossy output is content-driven and the item is not a flat panel. Integer
    /// arithmetic and the existing stateless hash only — no clock, no RNG.
    fn photo_pixel(x: u32, y: u32, width: u32, height: u32, seed: u64) -> image::Rgb<u8> {
        let fx = u64::from(x) * 200 / u64::from(width.max(1));
        let fy = u64::from(y) * 120 / u64::from(height.max(1));
        let texture = u64::from(dense_channel(x >> 3, y >> 3, seed, 11) >> 3);
        image::Rgb([
            (fx / 2 + fy / 3 + texture) as u8,
            (150 + fy / 2 + texture / 2) as u8,
            (220 - fy / 2 + texture / 3) as u8,
        ])
    }

    fn write_photo(path: &Path, width: u32, height: u32, seed: u64) {
        let pixels =
            image::RgbImage::from_fn(width, height, |x, y| photo_pixel(x, y, width, height, seed));
        pixels
            .save(path)
            .unwrap_or_else(|err| panic!("could not write {}: {err}", path.display()));
    }

    /// The lightest witness: a smooth gradient with no texture. It exists only
    /// to be the stratum the six-sample budget cannot reach, and it is an order
    /// of magnitude smaller than every photo-like item so the ordering is not a
    /// guess. It is still a gradient, not a flat panel.
    fn write_gradient(path: &Path, width: u32, height: u32) {
        let pixels = image::RgbImage::from_fn(width, height, |x, y| {
            let fx = (u64::from(x) * 255 / u64::from(width.max(1))) as u8;
            let fy = (u64::from(y) * 255 / u64::from(height.max(1))) as u8;
            image::Rgb([fx / 3 + 40, 120 + fy / 4, 200 - fy / 3])
        });
        pixels
            .save(path)
            .unwrap_or_else(|err| panic!("could not write {}: {err}", path.display()));
    }

    /// The eight-item capped-photo batch: the three photo-like JPEGs, then the
    /// five capped witnesses (four input kinds, two size classes). Their strata
    /// are `jpeg/Medium`, `jpeg/Large`, `jpeg/Tiny`, `png/Tiny`, `bmp/Tiny`,
    /// `tiff/Tiny`, and `jpeg/Small`.
    fn capped_photo_items(dir: &Path) -> Vec<EstimateItem> {
        let mut paths = Vec::new();

        for (index, (width, height)) in CAPPED_PHOTO_SIZES.iter().enumerate() {
            let megapixels = ["3mp", "6mp", "9mp"][index];
            let path = dir.join(format!("capped-photo-{megapixels}.jpg"));
            write_photo(&path, *width, *height, CAPPED_PHOTO_SEEDS[index]);
            paths.push(path);
        }

        let gradient = dir.join("capped-witness-jpeg-tiny.jpg");
        write_gradient(&gradient, WITNESS_TINY.0, WITNESS_TINY.1);
        paths.push(gradient);

        for (name, seed) in [
            ("capped-witness-png-tiny.png", WITNESS_SEEDS[0]),
            ("capped-witness-bmp-tiny.bmp", WITNESS_SEEDS[1]),
            ("capped-witness-tiff-tiny.tiff", WITNESS_SEEDS[2]),
        ] {
            let path = dir.join(name);
            write_photo(&path, WITNESS_TINY.0, WITNESS_TINY.1, seed);
            paths.push(path);
        }

        let small = dir.join("capped-witness-jpeg-small.jpg");
        write_photo(&small, WITNESS_SMALL.0, WITNESS_SMALL.1, WITNESS_SEEDS[3]);
        paths.push(small);

        paths.iter().map(|path| item_at(path)).collect()
    }

    /// Assert the two coverage properties the review demands, for one
    /// configuration of the capped-photo sweep. Recomputing the strata here is
    /// cheap (one stat per item) and uses the same `stratify` the estimator used,
    /// so the test judges the public result against the plan it actually built.
    fn assert_capped_coverage(
        items: &[EstimateItem],
        configuration: Configuration,
        measurement: &Measurement,
        shared_source_sizes: &mut usize,
        capped_fallback: &mut usize,
        distinguishing_fallbacks: &mut usize,
    ) {
        let settings = configuration.settings();
        let strata = stratify(items, &settings, |index| {
            std::fs::metadata(&items[index].path)
                .map(|metadata| metadata.len())
                .unwrap_or(0)
        });

        let key_by_name: HashMap<String, StratumKey> = strata
            .iter()
            .flat_map(|stratum| {
                stratum
                    .candidates
                    .iter()
                    .map(move |candidate| (file_name(&candidate.path), stratum.key))
            })
            .collect();

        let source_pixels: HashMap<&str, u64> = items
            .iter()
            .map(|item| {
                let (width, height) = item
                    .width
                    .zip(item.height)
                    .unwrap_or_else(|| panic!("{} must have both dimensions", item.path));
                (item.path.as_str(), u64::from(width) * u64::from(height))
            })
            .collect();

        // Property 1: a capped stratum must hold two different source sizes.
        let capped_with_two_sizes: Vec<StratumKey> = strata
            .iter()
            .filter(|stratum| stratum.key.capped)
            .filter(|stratum| {
                let sizes: BTreeSet<u64> = stratum
                    .candidates
                    .iter()
                    .map(|candidate| {
                        *source_pixels
                            .get(candidate.path.as_str())
                            .unwrap_or_else(|| panic!("no pixels for {}", candidate.path))
                    })
                    .collect();
                sizes.len() >= 2
            })
            .map(|stratum| stratum.key)
            .collect();
        assert_eq!(
            capped_with_two_sizes,
            vec![key("jpeg", SizeClass::Large, true)],
            "{}: the 6 MP and 9 MP photos must share one capped stratum",
            configuration.label()
        );
        *shared_source_sizes += 1;

        // Property 2: the sample budget leaves an unsampled capped stratum, and
        // its rows are estimated from the capped pool — not from the global one
        // and not from a synthetic unit fixture.
        let sampled_keys: BTreeSet<StratumKey> = measurement
            .sample_records
            .iter()
            .filter_map(|sample| key_by_name.get(&sample.name).copied())
            .collect();
        assert_eq!(
            measurement.samples,
            MAX_SAMPLES,
            "{}: the sweep must spend the whole sample budget, or the unsampled-stratum proof is vacuous",
            configuration.label()
        );
        assert_eq!(
            sampled_keys.len(),
            measurement.samples,
            "{}: every accepted sample must map back to a stratum",
            configuration.label()
        );

        let unsampled_capped: Vec<&Stratum> = strata
            .iter()
            .filter(|stratum| stratum.key.capped && !sampled_keys.contains(&stratum.key))
            .collect();
        assert_eq!(
            unsampled_capped.len(),
            1,
            "{}: seven strata and six sample slots leave exactly one unsampled stratum, and it must be capped; found {:?}",
            configuration.label(),
            unsampled_capped
                .iter()
                .map(|stratum| stratum.key)
                .collect::<Vec<_>>()
        );
        let witness = unsampled_capped[0];
        assert_eq!(
            witness.key,
            key("jpeg", SizeClass::Tiny, true),
            "{}: the lightest witness must be the unsampled capped stratum",
            configuration.label()
        );

        let mut capped_out = 0u64;
        let mut capped_in = 0u64;
        let mut all_out = 0u64;
        let mut all_in = 0u64;
        for sample in &measurement.sample_records {
            let sample_key = *key_by_name.get(&sample.name).unwrap_or_else(|| {
                panic!(
                    "{}: sample {} has no stratum",
                    configuration.label(),
                    sample.name
                )
            });
            all_out += sample.output_bytes;
            all_in += sample.input_bytes;
            if sample_key.capped {
                capped_out += sample.output_bytes;
                capped_in += sample.input_bytes;
            }
        }
        assert!(
            capped_in > 0,
            "{}: the capped pool has no sample, so the fallback cannot be the pool",
            configuration.label()
        );
        let capped_ratio = capped_out as f64 / capped_in as f64;
        let global_ratio = all_out as f64 / all_in as f64;

        let candidate = witness.candidates.first().unwrap_or_else(|| {
            panic!(
                "{}: the unsampled capped stratum is empty",
                configuration.label()
            )
        });
        let row = measurement
            .rows
            .iter()
            .find(|row| row.path == candidate.path)
            .unwrap_or_else(|| {
                panic!(
                    "{}: no judged row for {}",
                    configuration.label(),
                    candidate.path
                )
            });
        let from_capped_pool = (candidate.input_bytes as f64 * capped_ratio).round() as u64;
        let from_global_pool = (candidate.input_bytes as f64 * global_ratio).round() as u64;
        assert_eq!(
            row.estimated,
            from_capped_pool,
            "{}: {} was not estimated from the capped pool (estimate {}, capped-pool {}, global-pool {})",
            configuration.label(),
            candidate.path,
            row.estimated,
            from_capped_pool,
            from_global_pool
        );
        *capped_fallback += 1;

        // When an uncapped sample exists (the 2560 configs) the two pools are
        // numerically different, and the assertion above becomes a proof that the
        // capped-pool branch ran rather than a coincidence with the global ratio.
        if (capped_ratio - global_ratio).abs() > f64::EPSILON {
            *distinguishing_fallbacks += 1;
            assert_ne!(
                row.estimated,
                from_global_pool,
                "{}: the capped and global pools differ, so the fallback must not match the global ratio",
                configuration.label()
            );
        }
    }

    /// Acceptance for `T4-20261125`: 3/6/9 MP lossy photos are measured at
    /// 1280/1920/2560 across every preset and output format, inside the 20%
    /// total bar; one capped stratum holds two source sizes; and the capped-pool
    /// fallback is exercised by the accuracy run itself.
    #[test]
    fn estimate_is_within_twenty_percent_on_capped_photos() {
        use std::time::Instant;

        let dir = tempfile::tempdir().expect("tempdir");
        let items = capped_photo_items(dir.path());
        assert_eq!(
            items.len(),
            8,
            "the capped-photo batch holds three photos and five capped witnesses"
        );

        println!(
            "capped-photo batch: {} items, caps {:?}",
            items.len(),
            CAPPED_CAPS
        );
        for item in &items {
            let (width, height) = item
                .width
                .zip(item.height)
                .unwrap_or_else(|| panic!("{} must have both dimensions", item.path));
            let pixels = u64::from(width) * u64::from(height);
            println!(
                "  {} {width}x{height} pixels={pixels} class={:?}",
                file_name(&item.path),
                SizeClass::from_pixels(pixels)
            );
        }

        // The spec says "one size class"; the threshold logic puts 3 MP in
        // Medium and 6/9 MP in Large. Record that honestly instead of pretending
        // all three share a bucket, and assert the shared bucket that matters.
        let photo_classes: Vec<SizeClass> = items[..3]
            .iter()
            .map(|item| {
                SizeClass::from_pixels(
                    u64::from(item.width.unwrap_or(0)) * u64::from(item.height.unwrap_or(0)),
                )
            })
            .collect();
        assert_eq!(
            photo_classes,
            vec![SizeClass::Medium, SizeClass::Large, SizeClass::Large],
            "3 MP is Medium; 6 and 9 MP are Large"
        );

        let configurations = configurations_for_caps(&CAPPED_CAPS);
        let expected_configurations = configurations.len();
        assert_eq!(expected_configurations, 36);

        let started = Instant::now();
        let mut shared_source_sizes = 0usize;
        let mut capped_fallback = 0usize;
        let mut distinguishing_fallbacks = 0usize;
        let measurement = sweep_capped_photos_parallel(
            "capped photos",
            &items,
            ACCURACY_BAR,
            "",
            configurations,
            |configuration, measurement| {
                assert_capped_coverage(
                    &items,
                    *configuration,
                    measurement,
                    &mut shared_source_sizes,
                    &mut capped_fallback,
                    &mut distinguishing_fallbacks,
                );
            },
        );
        let elapsed = started.elapsed().as_secs_f64();

        assert_eq!(
            shared_source_sizes, expected_configurations,
            "every capped-photo configuration must carry a capped stratum with two source sizes"
        );
        assert_eq!(
            capped_fallback, expected_configurations,
            "every capped-photo configuration must fill an unsampled capped stratum from the capped pool"
        );
        assert_eq!(
            distinguishing_fallbacks, 12,
            "exactly the twelve cap=2560 configurations must have a capped pool distinct from the global pool"
        );

        println!(
            "capped-photo sweep: {expected_configurations} configurations, shared_source_sizes={shared_source_sizes}, capped_fallback={capped_fallback}, capped_pool_distinct={distinguishing_fallbacks}, elapsed={elapsed:.1}s"
        );
        println!(
            "capped-photo sweep: worst {} estimate={} actual={} deviation={:.2}% samples={}",
            measurement.configuration.label(),
            measurement.estimated,
            measurement.actual,
            measurement.deviation() * 100.0,
            measurement.samples
        );
    }

    /// The estimator's own cost, not a bar: it times `estimate()` on the mixed
    /// batch for every output format at the two extreme presets, with and
    /// without the 1920 px cap. No assertion — the numbers go into
    /// `docs/BEHAVIOR.md` and the feature handoff, and feature 06 owns the
    /// 1,000-image budget.
    #[test]
    #[ignore]
    fn estimate_cost_on_the_mixed_batch() {
        use std::time::Instant;

        let batch = mixed_batch();
        let items = estimate_items(&batch);
        println!(
            "estimate cost: mixed batch, {} files, presets {:?} and {:?}, 3 formats, 2 caps",
            items.len(),
            Quality::Smallest,
            Quality::Maximum
        );
        println!(
            "{:>10}  {:>6}  {:>8}  {:>4}  {}",
            "wall_ms", "format", "preset", "cap", "samples"
        );

        let mut total_ms = 0.0;
        let mut rows = 0;
        for quality in [Quality::Smallest, Quality::Maximum] {
            for format in SWEEP_FORMATS {
                for cap in SWEEP_CAPS {
                    let settings = Configuration {
                        format,
                        quality,
                        cap,
                    }
                    .settings();
                    let started = Instant::now();
                    let result = estimate(&items, &settings).unwrap_or_else(|err| {
                        panic!(
                            "{}: estimate failed on {} items: {err}",
                            Configuration {
                                format,
                                quality,
                                cap
                            }
                            .label(),
                            items.len()
                        )
                    });
                    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
                    total_ms += wall_ms;
                    rows += 1;
                    let cap = match cap {
                        Some(px) => format!("{px}px"),
                        None => "none".to_string(),
                    };
                    println!(
                        "{wall_ms:>10.1}  {:>6}  {quality:>8?}  {cap:>4}  {}",
                        format_label(format),
                        result.sampled
                    );
                }
            }
        }
        println!(
            "estimate cost total: {rows} rows, {total_ms:.1} ms, mean {:.1} ms per estimate",
            total_ms / rows as f64
        );
    }

    /// The cost of two overlapping estimate requests, and what the cooperative
    /// stop saves. Not a bar: an opt-in measurement, like
    /// `estimate_cost_on_the_mixed_batch`.
    ///
    /// Run: `cargo test --locked estimate_overlap_cost -- --ignored --nocapture`
    ///
    /// Both jobs are real walks over the 13-file mixed batch at a 1920 px cap,
    /// where the sample encodes dominate. "Uncooperative" is the pre-fix
    /// behaviour (both walks finish); "cooperative" is the shipped one (the older
    /// walk stops at its next sample encode once the newer generation is
    /// published). Every number is measured, none is asserted.
    #[test]
    #[ignore]
    fn estimate_overlap_cost_on_the_mixed_batch() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
        use std::thread;
        use std::time::{Duration, Instant};

        let batch = mixed_batch();
        let items = estimate_items(&batch);
        let first = Configuration {
            format: OutputFormat::Jpeg,
            quality: Quality::Balanced,
            cap: Some(1920),
        };
        let second = Configuration {
            format: OutputFormat::Jpeg,
            quality: Quality::Maximum,
            cap: Some(1920),
        };

        let alone = |configuration: Configuration| {
            let started = Instant::now();
            let result = estimate(&items, &configuration.settings())
                .unwrap_or_else(|err| panic!("{}: {err}", configuration.label()));
            (started.elapsed(), result.sampled)
        };
        let (first_alone, first_samples) = alone(first);
        let (second_alone, second_samples) = alone(second);
        println!(
            "overlap cost: {} alone {:.2}s samples={first_samples}",
            first.label(),
            first_alone.as_secs_f64()
        );
        println!(
            "overlap cost: {} alone {:.2}s samples={second_samples}",
            second.label(),
            second_alone.as_secs_f64()
        );

        // The real sequence: the first request is encoding when the user changes
        // a setting, so the second request starts moments later.
        const STAGGER: Duration = Duration::from_millis(300);

        // Pre-fix behaviour: both walks run to completion and contend.
        let uncooperative_started = Instant::now();
        let (first_uncoop, second_uncoop) = thread::scope(|scope| {
            let first_job = scope.spawn(|| {
                let started = Instant::now();
                let result = estimate(&items, &first.settings())
                    .unwrap_or_else(|err| panic!("{}: {err}", first.label()));
                (started.elapsed(), result.sampled)
            });
            thread::sleep(STAGGER);
            let second_job = scope.spawn(|| {
                let started = Instant::now();
                let result = estimate(&items, &second.settings())
                    .unwrap_or_else(|err| panic!("{}: {err}", second.label()));
                (started.elapsed(), result.sampled)
            });
            (
                first_job.join().expect("first job"),
                second_job.join().expect("second job"),
            )
        });
        let uncooperative_wall = uncooperative_started.elapsed();

        // Shipped behaviour: the second request takes generation 2; the first
        // sees its token go false and stops before its next sample encode. The
        // bump waits for the first job's first token check, so the measurement
        // never relies on a sleep being long enough.
        let generation = AtomicU64::new(1);
        let first_checked = AtomicBool::new(false);
        let cooperative_started = Instant::now();
        let (first_coop, second_coop) = thread::scope(|scope| {
            let first_job = scope.spawn(|| {
                let started = Instant::now();
                let result = estimate_with(&items, &first.settings(), || {
                    first_checked.store(true, Ordering::SeqCst);
                    generation.load(Ordering::SeqCst) == 1
                })
                .unwrap_or_else(|err| panic!("{}: {err}", first.label()));
                (started.elapsed(), result.sampled)
            });

            let deadline = Instant::now() + Duration::from_secs(10);
            while !first_checked.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "the first job never started");
                thread::sleep(Duration::from_millis(2));
            }
            generation.store(2, Ordering::SeqCst);

            let second_job = scope.spawn(|| {
                let started = Instant::now();
                let result = estimate_with(&items, &second.settings(), || {
                    generation.load(Ordering::SeqCst) == 2
                })
                .unwrap_or_else(|err| panic!("{}: {err}", second.label()));
                (started.elapsed(), result.sampled)
            });
            (
                first_job.join().expect("first job"),
                second_job.join().expect("second job"),
            )
        });
        let cooperative_wall = cooperative_started.elapsed();

        println!(
            "overlap cost: uncooperative wall {:.2}s — first {:.2}s samples={}, second {:.2}s samples={} (second alone {:.2}s, contention +{:.2}s)",
            uncooperative_wall.as_secs_f64(),
            first_uncoop.0.as_secs_f64(),
            first_uncoop.1,
            second_uncoop.0.as_secs_f64(),
            second_uncoop.1,
            second_alone.as_secs_f64(),
            (second_uncoop.0.as_secs_f64() - second_alone.as_secs_f64()).max(0.0),
        );
        println!(
            "overlap cost: cooperative wall {:.2}s — superseded first {:.2}s samples={}, second {:.2}s samples={} (second alone {:.2}s)",
            cooperative_wall.as_secs_f64(),
            first_coop.0.as_secs_f64(),
            first_coop.1,
            second_coop.0.as_secs_f64(),
            second_coop.1,
            second_alone.as_secs_f64(),
        );
        assert!(
            first_coop.1 < first_samples,
            "the superseded job must stop short of its full sample count: {} of {}",
            first_coop.1,
            first_samples
        );
    }

    #[test]
    fn an_all_failed_estimate_reports_the_underlying_cause() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut items = Vec::new();
        for name in ["one.heic", "two.heic", "three.heic"] {
            let path = dir.path().join(name);
            std::fs::write(&path, b"0123456789").expect("write non-image bytes");
            items.push(item(path.to_string_lossy().into_owned()));
        }

        let err =
            estimate(&items, &settings(OutputFormat::Jpeg)).expect_err("no sample can encode");

        assert!(
            err.starts_with("could not estimate from any selected image: "),
            "{err}"
        );
        // The seam's own name for the failure must survive, not a read-flavoured
        // substitute for it.
        assert!(err.contains("HEIC decode failed"), "{err}");
        assert!(err.contains("damaged or not a HEIC image"), "{err}");
        assert_ne!(err, "could not read any of the selected images");
    }

    #[test]
    fn a_partially_failing_set_still_estimates_from_the_working_samples() {
        // One png/Tiny stratum and one webp/Tiny stratum. The three PNGs are all
        // 40x30, so the stratum sorts by path to [alpha.png, garbage.png,
        // photo.png] and the median-first order is [garbage.png, photo.png,
        // alpha.png]. The corrupt garbage.png is the first candidate actually
        // attempted; it fails and the walk falls through to photo.png. alpha.png
        // is valid but never reached. A walk that started at the sorted front
        // would accept alpha.png instead, so this sample set proves the fallback.
        let items = [
            item(fixture("alpha.png")),
            item(fixture("garbage.png")),
            item(fixture("photo.png")),
            item(fixture("photo.webp")),
        ];

        let result = estimate(&items, &settings(OutputFormat::Jpeg))
            .expect("working samples should carry the estimate");

        assert_eq!(result.sampled, 2);
        // Order is stratified now, so the two working samples are asserted as a
        // set rather than positionally. alpha.png is absent because the corrupt
        // candidate fell through to photo.png before it could be reached.
        let names: BTreeSet<&str> = result.samples.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, BTreeSet::from(["photo.png", "photo.webp"]));
        assert!(result.estimated_total_bytes > 0);
    }

    #[test]
    fn dimension_only_items_keep_the_dimension_error() {
        let items = vec![EstimateItem {
            path: "/x/a.jpg".into(),
            width: None,
            height: None,
        }];

        let err = estimate(&items, &settings(OutputFormat::Jpeg)).expect_err("no eligible samples");

        assert_eq!(err, "could not read image dimensions");
    }

    #[test]
    fn an_empty_selection_keeps_the_nothing_to_estimate_error() {
        let err = estimate(&[], &settings(OutputFormat::Jpeg)).expect_err("nothing selected");

        assert_eq!(err, "nothing to estimate");
    }
}
