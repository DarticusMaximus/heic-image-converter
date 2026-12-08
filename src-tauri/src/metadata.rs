//! The metadata policy: keep the capture date and the colour profile, drop
//! everything else.
//!
//! Staff expect the date a picture was taken and the colour it was shot in.
//! They never want the location, the camera body, or the modified time to ride
//! along. [`extract`] produces exactly the two blocks the encoder may attach.
//!
//! Selection rules (see `feature-02-metadata-policy.md` §1):
//!
//! - `DateTimeOriginal` + its own `OffsetTimeOriginal` win.
//! - `DateTimeDigitized` + its own `OffsetTimeDigitized` are the fallback when
//!   the original date is absent *or* malformed.
//! - `DateTime` (0x0132, the modified time) is never a fallback.
//! - A date must be exactly `YYYY:MM:DD HH:MM:SS`; an offset exactly `+HH:MM`
//!   or `-HH:MM`. Validation runs on the raw ASCII bytes, before anything is
//!   written.
//! - A malformed offset drops only the offset; the valid date is still kept.
//!   The offset is always read from the tag paired with the chosen date, so a
//!   digitized fallback never inherits the original's offset.
//! - An ICC profile larger than [`MAX_ICC_BYTES`] is dropped to `None`. A profile
//!   that big cannot be written into a JPEG (the APP2 ceiling is
//!   16,707,345 bytes) and would only spike per-worker memory, so dropping it
//!   keeps the file convertible.
//!
//! Everything here is best-effort: an unreadable file, absent EXIF, or a writer
//! failure yields the empty value for that component and never fails a
//! conversion.

use crate::formats::InputKind;
use exif::{Field, In, Tag, Value};
use image::ImageDecoder;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;

/// The largest ICC profile a conversion may carry into its output: 1 MiB.
///
/// This is the one ceiling for every input path (HEIC, JPEG, PNG, WebP, TIFF).
/// It covers every camera and display profile we have seen with room to spare,
/// matches the HEIC walk's 1 MiB whole-`meta` read bound, and sits far below
/// JPEG's own APP2 limit of 16,707,345 bytes, so the JPEG encoder can never
/// reject a profile this policy kept. A profile above it is dropped to `None`,
/// never turned into an error: metadata is best-effort, and a convertible image
/// must stay convertible.
pub(crate) const MAX_ICC_BYTES: usize = 1024 * 1024;

/// The allocation budget for the metadata probe's decoder: twice the ICC
/// ceiling.
///
/// A PNG `iCCP` chunk is compressed, so its size on disk says nothing about the
/// memory it needs. In `image` 0.25 the PNG decoder bounds that inflation with
/// the reader's `max_alloc` limit, so the probe sets it to this finite budget
/// before asking for the profile. Twice the ceiling leaves room for a cap-sized
/// profile plus the other header metadata the decoder may hold at once, while
/// still refusing to inflate towards hundreds of megabytes ahead of the length
/// check.
const ICC_PROBE_ALLOC_BYTES: u64 = (MAX_ICC_BYTES as u64) * 2;

/// The metadata a conversion is allowed to carry into its output.
#[derive(Debug, Default, Clone)]
pub(crate) struct KeptMetadata {
    /// A bare TIFF/EXIF block (starts `II*\0` or `MM\0*`), or `None`.
    pub exif: Option<Vec<u8>>,
    /// The source ICC profile bytes, or `None`.
    pub icc: Option<Vec<u8>>,
}

/// Extract the kept metadata from the source at `path`.
///
/// Every failure — unreadable file, absent EXIF, a rejected date, a writer
/// error, a missing profile — yields the empty value for that component. The
/// two components are attempted independently, so a bad EXIF block still
/// leaves the ICC profile available and vice versa.
pub(crate) fn extract(path: &Path, kind: InputKind) -> KeptMetadata {
    KeptMetadata {
        exif: kept_exif(path),
        icc: kept_icc(path, kind),
    }
}

/// The bare TIFF block holding only the kept date (and its offset), or `None`.
fn kept_exif(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let exif = exif::Reader::new()
        .read_from_container(&mut BufReader::new(file))
        .ok()?;
    let (date, offset) = select_date(&exif)?;
    write_block(date, offset)
}

/// Choose the date field and the offset that belongs to it.
///
/// `DateTimeOriginal` wins when present and valid. A missing or malformed
/// original falls through to `DateTimeDigitized`; `DateTime` (the modified
/// time) is never consulted. The offset is always read from the tag paired with
/// the chosen date, so a digitized fallback cannot inherit the original's
/// offset and an original date cannot inherit the digitized one.
fn select_date(exif: &exif::Exif) -> Option<(&Field, Option<&Field>)> {
    if let Some(date) = valid_date(exif.get_field(Tag::DateTimeOriginal, In::PRIMARY)) {
        let offset = valid_offset(exif.get_field(Tag::OffsetTimeOriginal, In::PRIMARY));
        return Some((date, offset));
    }

    let date = valid_date(exif.get_field(Tag::DateTimeDigitized, In::PRIMARY))?;
    let offset = valid_offset(exif.get_field(Tag::OffsetTimeDigitized, In::PRIMARY));
    Some((date, offset))
}

/// The field when its ASCII value is exactly `YYYY:MM:DD HH:MM:SS`.
fn valid_date(field: Option<&Field>) -> Option<&Field> {
    field.filter(|field| ascii_bytes(&field.value).is_some_and(is_valid_date))
}

/// The field when its ASCII value is exactly `+HH:MM` or `-HH:MM`.
///
/// An invalid offset drops only the offset: the caller keeps the valid date.
fn valid_offset(field: Option<&Field>) -> Option<&Field> {
    field.filter(|field| ascii_bytes(&field.value).is_some_and(is_valid_offset))
}

/// The single ASCII string a date/offset field must carry.
fn ascii_bytes(value: &Value) -> Option<&[u8]> {
    match value {
        Value::Ascii(strings) if strings.len() == 1 => Some(&strings[0]),
        _ => None,
    }
}

/// Exactly 19 bytes: `YYYY:MM:DD HH:MM:SS`.
fn is_valid_date(bytes: &[u8]) -> bool {
    bytes.len() == 19
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 | 13 | 16 => *byte == b':',
            10 => *byte == b' ',
            _ => byte.is_ascii_digit(),
        })
}

/// Exactly 6 bytes: `+HH:MM` or `-HH:MM`.
fn is_valid_offset(bytes: &[u8]) -> bool {
    bytes.len() == 6
        && matches!(bytes[0], b'+' | b'-')
        && bytes[3] == b':'
        && [1, 2, 4, 5]
            .iter()
            .all(|&index| bytes[index].is_ascii_digit())
}

/// Build the output block from clones of the selected fields only.
///
/// `Writer::push_field` borrows its field, so the local vector owns the clones
/// and outlives the writer's borrows. Nothing else is pushed: the writer
/// synthesizes the `ExifIFDPointer` and the Exif IFD, and with no GPS fields
/// there is no GPS IFD. The block is big-endian (`MM\0*`).
fn write_block(date: &Field, offset: Option<&Field>) -> Option<Vec<u8>> {
    let mut fields: Vec<Field> = vec![date.clone()];
    if let Some(offset) = offset {
        fields.push(offset.clone());
    }

    let mut writer = exif::experimental::Writer::new();
    for field in &fields {
        writer.push_field(field);
    }

    let mut cursor = Cursor::new(Vec::new());
    writer.write(&mut cursor, false).ok()?;
    Some(cursor.into_inner())
}

/// The source ICC profile, or `None`.
///
/// HEIC keeps the profile inside the container's `ipco`, so it goes through the
/// seam's box walk. Every other input goes through `image`'s decoder. Both
/// answer `None` on any failure, never an error.
///
/// Every answer then passes through [`bounded_icc`], so [`MAX_ICC_BYTES`] is the
/// single ceiling for all five input formats. HEIC's walk has a *tighter* read
/// bound of its own: `heic::MAX_META_BYTES` refuses a `meta` box (or a `colr`
/// payload) above 1 MiB because a real property directory is only a few hundred
/// bytes. A HEIC profile above that is therefore rejected before the shared
/// ceiling is consulted; the HEIC path is stricter, never looser.
fn kept_icc(path: &Path, kind: InputKind) -> Option<Vec<u8>> {
    bounded_icc(raw_icc(path, kind))
}

/// Apply the one ICC ceiling to a profile from any input path.
fn bounded_icc(profile: Option<Vec<u8>>) -> Option<Vec<u8>> {
    profile.filter(|icc| icc.len() <= MAX_ICC_BYTES)
}

/// The profile a decoder hands back before the ceiling is applied.
fn raw_icc(path: &Path, kind: InputKind) -> Option<Vec<u8>> {
    if kind.is_heic() {
        return crate::heic::color_profile(path);
    }

    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    // PNG is the only supported input whose profile can inflate without bound:
    // it stores the profile in a compressed `iCCP` chunk. The reader hands
    // these limits to the PNG decoder before any chunk is parsed. Every other
    // format stores the profile uncompressed (bounded by the file) or through a
    // crate-level tag bound, and `image` would translate a `max_alloc` sized for
    // ICC bytes into a pixel-buffer bound, so they keep the reader defaults.
    if kind == InputKind::Png {
        // Removing this line makes
        // `the_probe_refuses_an_iccp_that_would_inflate_past_its_budget` fail:
        // the decoder would hand back the whole over-budget profile instead.
        reader.limits(icc_probe_limits());
    }
    let mut decoder = reader.into_decoder().ok()?;
    decoder.icc_profile().ok().flatten()
}

/// The decoder limits for the metadata probe, bounded so a compressed `iCCP`
/// cannot inflate without bound before [`bounded_icc`] checks its length.
fn icc_probe_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(ICC_PROBE_ALLOC_BYTES);
    limits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{ConvertSettings, OutputFormat, Quality};
    use exif::{Context, Rational};
    use image::ImageEncoder;
    use std::path::PathBuf;

    fn ascii(text: &str) -> Value {
        Value::Ascii(vec![text.as_bytes().to_vec()])
    }

    fn field(tag: Tag, value: Value) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        }
    }

    /// Serialize a source EXIF block from `fields`. The writer groups fields by
    /// their tag context and synthesizes the Exif/GPS IFD pointers.
    fn build_tiff(fields: &[Field]) -> Vec<u8> {
        let mut writer = exif::experimental::Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut cursor = Cursor::new(Vec::new());
        writer
            .write(&mut cursor, false)
            .expect("write the synthetic source block");
        cursor.into_inner()
    }

    /// A small JPEG carrying exactly `fields` as EXIF and, when given, an ICC
    /// profile. The returned `TempDir` must stay alive for the path to exist.
    fn write_jpeg(fields: &[Field], icc: Option<&[u8]>) -> (tempfile::TempDir, PathBuf) {
        let block = build_tiff(fields);
        let rgb = image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([(x * 16) as u8, (y * 16) as u8, ((x + y) * 8) as u8])
        });

        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
        encoder
            .set_exif_metadata(block)
            .expect("attach synthetic EXIF");
        if let Some(icc) = icc {
            encoder
                .set_icc_profile(icc.to_vec())
                .expect("attach synthetic ICC");
        }
        encoder
            .write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
            .expect("encode the synthetic source JPEG");

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("source.jpg");
        std::fs::write(&path, bytes).expect("write the synthetic source JPEG");
        (dir, path)
    }

    fn source_exif(path: &Path) -> exif::Exif {
        let file = File::open(path).expect("open the synthetic source");
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(file))
            .expect("parse the synthetic source EXIF")
    }

    fn parse_kept(metadata: &KeptMetadata) -> exif::Exif {
        let block = metadata.exif.clone().expect("a kept EXIF block");
        exif::Reader::new()
            .read_raw(block)
            .expect("the kept block parses")
    }

    fn tag_list(out: &exif::Exif) -> Vec<Tag> {
        let mut tags: Vec<Tag> = out.fields().map(|field| field.tag).collect();
        tags.sort_by_key(|tag| tag.number());
        tags
    }

    fn ascii_value(out: &exif::Exif, tag: Tag) -> Option<Vec<u8>> {
        let field = out.get_field(tag, In::PRIMARY)?;
        match &field.value {
            Value::Ascii(strings) if strings.len() == 1 => Some(strings[0].clone()),
            _ => None,
        }
    }

    fn assert_ascii(out: &exif::Exif, tag: Tag, expected: &str) {
        assert_eq!(
            ascii_value(out, tag).as_deref(),
            Some(expected.as_bytes()),
            "{tag:?} must read back as {expected:?}"
        );
    }

    /// The marker every synthetic profile starts with, so a test can prove a
    /// source embeds the payload even when a decoder refuses to hand it back.
    const ICC_MARKER: &[u8] = b"oversized-icc";

    /// A deterministic ICC-shaped payload of exactly `len` bytes. The long run
    /// of zeroes keeps the PNG `iCCP` tiny, so an oversized source costs no
    /// committed fixture and the test never writes a multi-megabyte binary.
    fn synthetic_icc(len: usize) -> Vec<u8> {
        assert!(
            len >= ICC_MARKER.len(),
            "the payload must have room for its marker"
        );
        let mut profile = vec![0u8; len];
        profile[..ICC_MARKER.len()].copy_from_slice(ICC_MARKER);
        profile
    }

    /// Write an 8x8 RGB source of `kind` carrying `icc`.
    fn write_source(path: &Path, kind: InputKind, icc: &[u8]) {
        let rgb = image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([(x * 16) as u8, (y * 16) as u8, ((x + y) * 8) as u8])
        });
        let bytes = match kind {
            InputKind::Jpeg => {
                let mut bytes = Vec::new();
                let mut encoder =
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
                encoder
                    .set_icc_profile(icc.to_vec())
                    .expect("attach the synthetic JPEG profile");
                encoder
                    .write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
                    .expect("encode the synthetic JPEG");
                bytes
            }
            InputKind::Png => {
                let mut bytes = Vec::new();
                let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
                encoder
                    .set_icc_profile(icc.to_vec())
                    .expect("attach the synthetic PNG profile");
                encoder
                    .write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
                    .expect("encode the synthetic PNG");
                bytes
            }
            InputKind::Webp => {
                let mut bytes = Vec::new();
                let mut encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut bytes);
                encoder
                    .set_icc_profile(icc.to_vec())
                    .expect("attach the synthetic WebP profile");
                encoder
                    .write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
                    .expect("encode the synthetic WebP");
                bytes
            }
            InputKind::Tiff => {
                let mut cursor = Cursor::new(Vec::new());
                let mut encoder = image::codecs::tiff::TiffEncoder::new(&mut cursor);
                encoder
                    .set_icc_profile(icc.to_vec())
                    .expect("attach the synthetic TIFF profile");
                encoder
                    .write_image(rgb.as_raw(), 8, 8, image::ExtendedColorType::Rgb8)
                    .expect("encode the synthetic TIFF");
                cursor.into_inner()
            }
            other => panic!("{other:?} cannot carry a synthetic ICC profile"),
        };
        std::fs::write(path, bytes).expect("write the synthetic source");
    }

    #[test]
    fn kept_exif_has_only_the_capture_date_and_its_offset() {
        let (_dir, path) = write_jpeg(
            &[
                field(Tag::DateTimeOriginal, ascii("2024:03:15 14:30:45")),
                field(Tag::OffsetTimeOriginal, ascii("+02:30")),
                field(Tag::DateTimeDigitized, ascii("2024:03:16 09:00:00")),
                field(Tag::OffsetTimeDigitized, ascii("-05:00")),
                field(Tag::DateTime, ascii("2024:04:01 12:00:00")),
            ],
            Some(b"synthetic-icc"),
        );

        // Prove the source really carries all three dates and both offsets.
        let source = source_exif(&path);
        for tag in [
            Tag::DateTimeOriginal,
            Tag::OffsetTimeOriginal,
            Tag::DateTimeDigitized,
            Tag::OffsetTimeDigitized,
            Tag::DateTime,
        ] {
            assert!(
                source.get_field(tag, In::PRIMARY).is_some(),
                "the synthetic source must carry {tag:?}"
            );
        }

        let kept = extract(&path, InputKind::Jpeg);
        assert_eq!(
            kept.icc.as_deref(),
            Some(b"synthetic-icc".as_slice()),
            "the ICC profile is independent of the date selection"
        );

        let out = parse_kept(&kept);
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeOriginal, Tag::OffsetTimeOriginal],
            "only the original date and its own offset may survive"
        );
        assert_ascii(&out, Tag::DateTimeOriginal, "2024:03:15 14:30:45");
        assert_ascii(&out, Tag::OffsetTimeOriginal, "+02:30");
        for tag in [
            Tag::DateTimeDigitized,
            Tag::OffsetTimeDigitized,
            Tag::DateTime,
        ] {
            assert!(
                out.get_field(tag, In::PRIMARY).is_none(),
                "{tag:?} must never be written"
            );
        }
    }

    #[test]
    fn digitized_time_is_the_fallback_when_original_is_absent() {
        let (_dir, path) = write_jpeg(
            &[
                field(Tag::DateTimeDigitized, ascii("2024:03:16 09:00:00")),
                field(Tag::OffsetTimeDigitized, ascii("+03:00")),
                // A stray original offset with no original date must not be
                // carried: the offset must belong to the chosen date.
                field(Tag::OffsetTimeOriginal, ascii("-01:00")),
                field(Tag::DateTime, ascii("2024:04:01 12:00:00")),
            ],
            None,
        );

        let out = parse_kept(&extract(&path, InputKind::Jpeg));
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeDigitized, Tag::OffsetTimeDigitized],
            "the fallback keeps its own tag, not DateTimeOriginal"
        );
        assert_ascii(&out, Tag::DateTimeDigitized, "2024:03:16 09:00:00");
        assert_ascii(&out, Tag::OffsetTimeDigitized, "+03:00");
        assert!(
            out.get_field(Tag::OffsetTimeOriginal, In::PRIMARY)
                .is_none(),
            "the original's offset must not ride along with a digitized date"
        );
        assert!(
            out.get_field(Tag::DateTime, In::PRIMARY).is_none(),
            "DateTime (modified) is never used"
        );
    }

    #[test]
    fn a_malformed_date_or_offset_is_dropped() {
        // (a) A malformed original falls back to a valid digitized date and
        // the digitized date's own offset — never the original's offset.
        let (_dir, path) = write_jpeg(
            &[
                field(Tag::DateTimeOriginal, ascii("2024-03-15 14:30:45")),
                field(Tag::OffsetTimeOriginal, ascii("+02:00")),
                field(Tag::DateTimeDigitized, ascii("2024:03:16 09:00:00")),
                field(Tag::OffsetTimeDigitized, ascii("-07:00")),
            ],
            Some(b"icc-survives-a-bad-date"),
        );

        let kept = extract(&path, InputKind::Jpeg);
        assert_eq!(
            kept.icc.as_deref(),
            Some(b"icc-survives-a-bad-date".as_slice()),
            "a rejected date must not suppress the ICC profile"
        );
        let out = parse_kept(&kept);
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeDigitized, Tag::OffsetTimeDigitized],
            "a malformed original must yield the digitized pair, not partial original data"
        );
        assert_ascii(&out, Tag::DateTimeDigitized, "2024:03:16 09:00:00");
        assert_ascii(&out, Tag::OffsetTimeDigitized, "-07:00");
        assert!(
            out.get_field(Tag::DateTimeOriginal, In::PRIMARY).is_none(),
            "the malformed original date must not be kept"
        );
        assert!(
            out.get_field(Tag::OffsetTimeOriginal, In::PRIMARY)
                .is_none(),
            "the original's offset must not be borrowed by the digitized date"
        );

        // (b) An invalid offset drops only the offset; the valid date stays.
        let (_dir2, path2) = write_jpeg(
            &[
                field(Tag::DateTimeOriginal, ascii("2024:03:15 14:30:45")),
                field(Tag::OffsetTimeOriginal, ascii("14:30")),
                field(Tag::DateTimeDigitized, ascii("2024:03:16 09:00:00")),
                field(Tag::OffsetTimeDigitized, ascii("-07:00")),
            ],
            None,
        );
        let out = parse_kept(&extract(&path2, InputKind::Jpeg));
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeOriginal],
            "an invalid offset must drop only the offset"
        );
        assert_ascii(&out, Tag::DateTimeOriginal, "2024:03:15 14:30:45");
        assert!(
            out.get_field(Tag::OffsetTimeDigitized, In::PRIMARY)
                .is_none(),
            "the other tag's offset must never be substituted"
        );

        // (c) DateTime (modified) is never a fallback, even when the digitized
        // date is also malformed.
        let (_dir3, path3) = write_jpeg(
            &[
                field(Tag::DateTime, ascii("2024:04:01 12:00:00")),
                field(Tag::DateTimeDigitized, ascii("not a date")),
            ],
            None,
        );
        assert!(
            extract(&path3, InputKind::Jpeg).exif.is_none(),
            "with no valid capture date there is no block at all"
        );
    }

    #[test]
    fn gps_make_model_and_orientation_are_never_kept() {
        let rational = |num: u32, denom: u32| Rational { num, denom };
        let (_dir, path) = write_jpeg(
            &[
                field(Tag::DateTimeOriginal, ascii("2024:03:15 14:30:45")),
                field(Tag::OffsetTimeOriginal, ascii("-05:00")),
                field(Tag::Make, ascii("Apple")),
                field(Tag::Model, ascii("iPhone 15 Pro")),
                field(Tag::Software, ascii("17.0")),
                field(Tag::Orientation, Value::Short(vec![6])),
                field(Tag::DateTime, ascii("2024:04:01 12:00:00")),
                field(Tag::GPSLatitudeRef, ascii("N")),
                field(
                    Tag::GPSLatitude,
                    Value::Rational(vec![rational(40, 1), rational(30, 1), rational(0, 1)]),
                ),
                field(Tag::GPSLongitudeRef, ascii("W")),
                field(
                    Tag::GPSLongitude,
                    Value::Rational(vec![rational(74, 1), rational(0, 1), rational(0, 1)]),
                ),
            ],
            None,
        );

        // The source must really carry what the rule forbids, or this test
        // would pass for the wrong reason.
        let source = source_exif(&path);
        for tag in [
            Tag::Make,
            Tag::Model,
            Tag::Software,
            Tag::Orientation,
            Tag::DateTime,
            Tag::GPSLatitudeRef,
            Tag::GPSLatitude,
            Tag::GPSLongitudeRef,
            Tag::GPSLongitude,
        ] {
            assert!(
                source.get_field(tag, In::PRIMARY).is_some(),
                "the synthetic source must carry {tag:?}"
            );
        }
        assert!(
            source.fields().any(|f| f.tag.context() == Context::Gps),
            "the synthetic source must carry a GPS IFD"
        );

        let out = parse_kept(&extract(&path, InputKind::Jpeg));
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeOriginal, Tag::OffsetTimeOriginal],
            "only the capture date and offset may survive"
        );
        for tag in [
            Tag::Make,
            Tag::Model,
            Tag::Software,
            Tag::Orientation,
            Tag::DateTime,
        ] {
            assert!(
                out.get_field(tag, In::PRIMARY).is_none(),
                "{tag:?} must never be written"
            );
        }
        assert!(
            out.fields().all(|f| f.tag.context() != Context::Gps),
            "the written block must have no GPS IFD"
        );
        assert!(
            out.get_field(Tag::GPSInfoIFDPointer, In::PRIMARY).is_none(),
            "the written block must not point at a GPS IFD"
        );
    }

    #[test]
    fn the_written_block_reads_back_as_the_kept_fields() {
        let (_dir, path) = write_jpeg(
            &[
                field(Tag::DateTimeOriginal, ascii("2022:12:31 23:59:58")),
                field(Tag::OffsetTimeOriginal, ascii("+05:45")),
                field(Tag::DateTimeDigitized, ascii("2023:01:01 00:00:01")),
                field(Tag::OffsetTimeDigitized, ascii("-03:00")),
                field(Tag::DateTime, ascii("2023:02:02 02:02:02")),
                field(Tag::Make, ascii("Canon")),
            ],
            None,
        );

        let block = extract(&path, InputKind::Jpeg)
            .exif
            .expect("a written EXIF block");
        assert!(
            block.starts_with(b"MM\0*"),
            "the writer emits a big-endian TIFF block, got {block:?}"
        );

        let out = exif::Reader::new()
            .read_raw(block)
            .expect("the written block parses on its own");
        assert_eq!(
            tag_list(&out),
            vec![Tag::DateTimeOriginal, Tag::OffsetTimeOriginal],
            "the block is exactly the kept date and offset"
        );
        assert_ascii(&out, Tag::DateTimeOriginal, "2022:12:31 23:59:58");
        assert_ascii(&out, Tag::OffsetTimeOriginal, "+05:45");
        for tag in [
            Tag::DateTimeDigitized,
            Tag::OffsetTimeDigitized,
            Tag::DateTime,
            Tag::Make,
        ] {
            assert!(
                out.get_field(tag, In::PRIMARY).is_none(),
                "{tag:?} must not be in the written block"
            );
        }
    }

    #[test]
    fn an_unreadable_source_yields_no_metadata() {
        let dir = tempfile::tempdir().expect("tempdir");

        let missing = dir.path().join("missing.jpg");
        let kept = extract(&missing, InputKind::Jpeg);
        assert!(kept.exif.is_none(), "a missing file has no EXIF");
        assert!(kept.icc.is_none(), "a missing file has no ICC profile");

        let garbage = dir.path().join("garbage.jpg");
        std::fs::write(&garbage, b"this is not an image").expect("write garbage");
        let kept = extract(&garbage, InputKind::Jpeg);
        assert!(kept.exif.is_none(), "garbage has no EXIF");
        assert!(kept.icc.is_none(), "garbage has no ICC profile");

        // A directory opens but cannot be read as an image.
        let kept = extract(dir.path(), InputKind::Png);
        assert!(kept.exif.is_none(), "a directory has no EXIF");
        assert!(kept.icc.is_none(), "a directory has no ICC profile");
    }

    // ── ICC ceiling (feature 07, Task 2) ───────────────────────────────────

    #[test]
    fn the_icc_ceiling_is_within_the_documented_bounds() {
        assert!(
            MAX_ICC_BYTES <= 4 * 1024 * 1024,
            "MAX_ICC_BYTES must stay at or below the 4 MiB sane ceiling, found {MAX_ICC_BYTES}"
        );
        assert!(
            MAX_ICC_BYTES < 16_707_345,
            "MAX_ICC_BYTES must stay below JPEG's 16,707,345-byte APP2 limit, found {MAX_ICC_BYTES}"
        );
        assert_eq!(
            ICC_PROBE_ALLOC_BYTES,
            (MAX_ICC_BYTES as u64) * 2,
            "the probe budget is defined relative to the one ICC ceiling"
        );
    }

    #[test]
    fn profiles_above_the_ceiling_are_dropped_not_errored() {
        assert_eq!(
            bounded_icc(Some(vec![0u8; MAX_ICC_BYTES])).map(|icc| icc.len()),
            Some(MAX_ICC_BYTES),
            "a profile exactly at the ceiling must be kept"
        );
        assert!(
            bounded_icc(Some(vec![0u8; MAX_ICC_BYTES + 1])).is_none(),
            "one byte over the ceiling must be dropped to None"
        );
        assert!(bounded_icc(None).is_none(), "no profile stays no profile");
    }

    /// Pins the budget value and its relation to the ceiling. The end-to-end
    /// test below proves the probe actually applies it.
    #[test]
    fn the_probe_budget_is_finite_and_covers_the_icc_ceiling() {
        let limits = icc_probe_limits();
        assert_eq!(
            limits.max_alloc,
            Some(ICC_PROBE_ALLOC_BYTES),
            "the probe must carry an explicit, finite allocation bound"
        );
        assert!(
            limits.max_alloc.expect("a finite probe bound") >= MAX_ICC_BYTES as u64,
            "the probe budget must leave room for a profile exactly at the ceiling"
        );
    }

    /// The behavioural half of the bound: a compressed `iCCP` that inflates past
    /// the probe budget must come back as "no profile" because the decoder
    /// refused to produce the payload. Remove
    /// `reader.limits(icc_probe_limits())` from `raw_icc` and this test fails:
    /// the decoder would return the whole profile instead.
    #[test]
    fn the_probe_refuses_an_iccp_that_would_inflate_past_its_budget() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("inflated.png");
        let profile = synthetic_icc(MAX_ICC_BYTES * 3);
        assert!(
            profile.len() as u64 > ICC_PROBE_ALLOC_BYTES,
            "the payload must exceed the probe budget for this test to mean anything"
        );
        write_source(&path, InputKind::Png, &profile);

        assert!(
            raw_icc(&path, InputKind::Png).is_none(),
            "the probe must refuse an iCCP that inflates past ICC_PROBE_ALLOC_BYTES"
        );
        assert!(
            extract(&path, InputKind::Png).icc.is_none(),
            "extraction answers None, never an error, for an over-budget iCCP"
        );
    }

    #[test]
    fn an_oversized_icc_is_dropped_on_every_input_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let profile = synthetic_icc(MAX_ICC_BYTES + 1);

        for (kind, name) in [
            (InputKind::Jpeg, "oversized.jpg"),
            (InputKind::Png, "oversized.png"),
            (InputKind::Webp, "oversized.webp"),
            (InputKind::Tiff, "oversized.tiff"),
        ] {
            let path = dir.path().join(name);
            write_source(&path, kind, &profile);

            let raw = std::fs::read(&path).expect("read the synthetic source");
            let source_carries_it = if kind == InputKind::Tiff {
                // The `image` TIFF decoder translates the reader's allocation
                // bound into a tag-list bound of `pixel bytes / size_of::<Value>`,
                // so a small image can refuse a large ICC tag before the ceiling
                // ever sees it. Prove the source embeds the payload from its
                // bytes; the shared guard is pinned by its own test above.
                raw.windows(ICC_MARKER.len())
                    .any(|window| window == ICC_MARKER)
            } else {
                raw_icc(&path, kind).map(|icc| icc.len()) == Some(profile.len())
            };
            assert!(
                source_carries_it,
                "{kind:?}: the synthetic source must really carry the oversized profile"
            );
            assert!(
                extract(&path, kind).icc.is_none(),
                "{kind:?}: a profile above MAX_ICC_BYTES must be dropped to None, not errored"
            );
        }
    }

    #[test]
    fn the_heic_path_is_held_to_the_same_ceiling() {
        let path = crate::fixture_corpus::fixture_path("wide-gamut.heic");
        let kept = extract(&path, InputKind::Heic)
            .icc
            .expect("wide-gamut.heic carries the committed sP3 profile");
        assert!(!kept.is_empty(), "the kept HEIC profile must be real");
        assert!(
            kept.len() <= MAX_ICC_BYTES,
            "the HEIC path must answer within MAX_ICC_BYTES"
        );

        // HEIC's walk has a tighter read bound on the whole `meta` box, so an
        // over-cap payload never reaches the decoder; the same guard drops it
        // anyway, which is what makes the rule one ceiling rather than two.
        assert!(
            bounded_icc(Some(vec![0u8; MAX_ICC_BYTES + 1])).is_none(),
            "the guard shared with the HEIC path drops an over-cap profile"
        );
    }

    #[test]
    fn an_oversized_icc_source_still_converts_to_every_output_format() {
        let dir = tempfile::tempdir().expect("tempdir");
        let profile = synthetic_icc(MAX_ICC_BYTES + 1);

        for (source_kind, source_name) in [
            (InputKind::Png, "oversized.png"),
            (InputKind::Tiff, "oversized.tiff"),
        ] {
            let source = dir.path().join(source_name);
            write_source(&source, source_kind, &profile);

            assert!(
                profile.len() > MAX_ICC_BYTES,
                "the test profile must exceed MAX_ICC_BYTES"
            );
            let source_carries_it = match source_kind {
                InputKind::Tiff => {
                    // The `image` TIFF decoder can refuse a large ICC tag on a
                    // small image before the ceiling sees it, so prove the
                    // embedded bytes are there (same rationale as the drop test).
                    let raw = std::fs::read(&source).expect("read the synthetic TIFF");
                    raw.windows(ICC_MARKER.len())
                        .any(|window| window == ICC_MARKER)
                }
                _ => raw_icc(&source, source_kind).map(|icc| icc.len()) == Some(profile.len()),
            };
            assert!(
                source_carries_it,
                "{source_kind:?}: the conversion source must really carry the oversized profile"
            );

            for format in [OutputFormat::Jpeg, OutputFormat::Png, OutputFormat::Heic] {
                let settings = ConvertSettings {
                    format,
                    quality: Quality::High,
                    max_dimension: None,
                    output_dir: None,
                    overwrite: false,
                };
                let (bytes, width, height) = crate::convert::encode_bytes(&source, &settings)
                    .unwrap_or_else(|err| {
                        panic!(
                            "{source_kind:?} -> {format:?}: an oversized ICC must never fail the conversion: {err}"
                        )
                    });
                assert!(width > 0 && height > 0, "{format:?}: dimensions");
                assert!(!bytes.is_empty(), "{format:?}: output bytes");

                match format {
                    OutputFormat::Heic => {
                        let output = dir.path().join(format!("{source_name}.heic"));
                        std::fs::write(&output, &bytes).expect("write the HEIC output");
                        assert_eq!(
                            crate::heic::color_profile(&output),
                            None,
                            "HEIC output carries no ICC by policy"
                        );
                    }
                    _ => {
                        let mut decoder = image::ImageReader::new(Cursor::new(&bytes))
                            .with_guessed_format()
                            .expect("guess the output format")
                            .into_decoder()
                            .expect("decode the output");
                        assert!(
                            decoder
                                .icc_profile()
                                .expect("read the output ICC profile")
                                .is_none(),
                            "{source_kind:?} -> {format:?}: the oversized source profile must not reach the output"
                        );
                    }
                }
            }
        }
    }
}
