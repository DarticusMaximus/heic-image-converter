//! The single adapter between this product and `heif-rs`. No other module
//! names the crate; every HEIC failure mode gets a name here.
//!
//! The header walks below (`has_container_transform`, `color_profile`) read box
//! headers and, for the transform probe, the one-byte `irot`/`imir` payload;
//! neither touches `mdat`. They are not equally exact:
//!
//! - `has_container_transform` parses `pitm` (primary item) and `ipma`
//!   (item-to-property associations), so a transform counts only when it is
//!   associated with the primary item and is not the identity. Anything it
//!   cannot parse answers "no transform", which hands the file back to EXIF.
//! - `color_profile` still over-approximates: it returns the first `colr`/`prof`
//!   in `ipco` without consulting `ipma`, so an auxiliary item's ICC profile can
//!   be preferred when the primary carries none. That direction cannot rotate
//!   or corrupt a picture; it only keeps a truthful profile.

use image::{DynamicImage, ImageDecoder, ImageError};
use std::fmt;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Our vocabulary for the codec's speed/size tradeoff, so callers never name
/// the crate's preset enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Fast,
    Medium,
    Slow,
}

/// What went wrong on the HEIC path.
#[derive(Debug)]
pub enum HeicError {
    /// The container cannot be read or has no primary image handle.
    CorruptContainer(String),
    /// The container parsed but pixel decoding failed.
    Decode(String),
    /// libheif could not initialise an HEVC encoder.
    EncoderUnavailable(String),
    /// Any other encode failure.
    Encode(String),
    /// A panic escaped the decoder or encoder.
    Panic { stage: &'static str },
    /// The file could not be read.
    Io(String),
}

impl fmt::Display for HeicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorruptContainer(detail) => write!(
                f,
                "HEIC decode failed: this file is damaged or not a HEIC image ({detail})"
            ),
            Self::Decode(detail) => write!(f, "HEIC decode failed: {detail}"),
            Self::EncoderUnavailable(detail) => {
                write!(
                    f,
                    "HEIC encode failed: no HEVC encoder is available ({detail})"
                )
            }
            Self::Encode(detail) => write!(f, "HEIC encode failed: {detail}"),
            Self::Panic { stage } => {
                write!(f, "the HEIC {stage} crashed while processing this file")
            }
            Self::Io(detail) => write!(f, "could not open file: {detail}"),
        }
    }
}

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
/// thread-local sink; everything else writes it to stderr.
#[cfg(test)]
fn emit_line(line: String) {
    PANIC_LOG.with(|log| log.borrow_mut().push(line));
}

#[cfg(not(test))]
fn emit_line(line: String) {
    eprintln!("{line}");
}

/// Report a contained panic once: the stage, the downcast cause and the seam
/// call site. The payload is still discarded afterwards — the seam's error
/// value and its `Display` text are unchanged.
fn emit_panic(stage: &str, payload: &(dyn std::any::Any + Send), at: &std::panic::Location<'_>) {
    emit_line(format!(
        "heic: the {stage} panicked: {} (at {at})",
        panic_cause(payload)
    ));
}

/// Run `f`, turning an escaped panic into a seam error so one bad file cannot
/// take the batch down.
///
/// Before the payload is dropped, [`emit_panic`] reports its message and the
/// seam call site (via `#[track_caller]`). The default panic hook still prints
/// the harness message to stderr in tests; the emitted line is what a windowed
/// release build can capture when a launcher keeps stderr.
#[track_caller]
fn guard<T>(stage: &'static str, f: impl FnOnce() -> T) -> Result<T, HeicError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => Ok(value),
        Err(payload) => {
            emit_panic(stage, payload.as_ref(), std::panic::Location::caller());
            Err(HeicError::Panic { stage })
        }
    }
}

fn classify_container_error(err: ImageError) -> HeicError {
    match err {
        ImageError::IoError(err) => HeicError::Io(err.to_string()),
        other => HeicError::CorruptContainer(other.to_string()),
    }
}

fn classify_decode_error(err: ImageError) -> HeicError {
    match err {
        ImageError::IoError(err) => HeicError::Io(err.to_string()),
        other => HeicError::Decode(other.to_string()),
    }
}

fn classify_encode_error(err: &ImageError) -> HeicError {
    let detail = err.to_string();
    if detail.contains("encoder initialization failed") {
        // heif-rs renders `HeifError::EncoderInit` with that prefix; the
        // coupling is deliberate and pinned by the encoder-init test.
        HeicError::EncoderUnavailable(detail)
    } else {
        HeicError::Encode(detail)
    }
}

/// Decode the primary image of the HEIC at `path`.
///
/// libheif applies the container transform (`irot`/`imir`) during decode and
/// returns the displayed geometry, so the container is authoritative: the
/// caller applies the EXIF orientation only when `has_container_transform`
/// answers false. `decode::load` owns that precedence for every input.
pub fn decode(path: &Path) -> Result<DynamicImage, HeicError> {
    let file = File::open(path).map_err(|err| HeicError::Io(err.to_string()))?;
    decode_from(BufReader::new(file))
}

fn decode_from<R: Read>(reader: R) -> Result<DynamicImage, HeicError> {
    guard("decoder", || -> Result<DynamicImage, HeicError> {
        let decoder = heif::HeifDecoder::new(reader).map_err(classify_container_error)?;
        DynamicImage::from_decoder(decoder).map_err(classify_decode_error)
    })?
}

/// Read only the dimensions of the HEIC at `path`, skipping the pixel decode.
/// The wrapper drains the reader for the header, so this costs one file read
/// but no pixel decode.
pub fn dimensions(path: &Path) -> Result<(u32, u32), HeicError> {
    let file = File::open(path).map_err(|err| HeicError::Io(err.to_string()))?;
    guard("decoder", || -> Result<(u32, u32), HeicError> {
        let decoder =
            heif::HeifDecoder::new(BufReader::new(file)).map_err(classify_container_error)?;
        Ok(decoder.dimensions())
    })?
}

/// Bytes of an ISO-BMFF box header: 32-bit size and 4-byte type.
const BOX_HEADER_BYTES: u64 = 8;

/// Bytes of the 64-bit `largesize` that follows a size of 1.
const LARGE_SIZE_BYTES: u64 = 8;

/// The four-byte version/flags prefix of a full box such as `meta`.
const FULL_BOX_PREFIX_BYTES: u64 = 4;

/// A `meta` box bigger than this is not the property directory we expect, so
/// both walks refuse it: the transform probe answers "no transform" and the
/// colour walk answers `None`, rather than trusting a bogus length. Real HEIC
/// headers are a few hundred bytes.
const MAX_META_BYTES: u64 = 1024 * 1024;

/// How many boxes deep the colour-profile walk may descend before it treats the
/// container as malformed. `meta` → `iprp` → `ipco` is three descents; the bound
/// exists so a hostile or damaged file cannot recurse without end.
const MAX_BOX_DEPTH: usize = 8;

/// Does the primary item carry a non-identity container transform?
///
/// libheif applies the primary item's `irot`/`imir` during decode, so the caller
/// must not apply the EXIF orientation on top of such a file — that would rotate
/// it twice. This reads only box headers, the `pitm`/`ipma` association tables,
/// and the one-byte `irot`/`imir` payload: no pixel decode, no `mdat` read.
///
/// The answer is bound to the primary item. `ipco` lists properties for every
/// item in the container, so the walk follows `pitm` to the primary's id and
/// `ipma` to that item's property indices; a transform associated only with an
/// auxiliary item (a thumbnail, an EXIF blob) says nothing about the primary's
/// geometry and does not count. The rotation payload is inspected too: `irot`
/// angle 0 is the identity, and `imir` always mirrors, so only a non-zero `irot`
/// or any `imir` on the primary counts.
///
/// When the primary is not positively transformed — no associated transform, an
/// identity `irot`, a missing `pitm`/`ipma`, an I/O error, a malformed box, or a
/// `meta` over [`MAX_META_BYTES`] — the answer is `false`. `decode::load` then
/// applies the EXIF orientation, which is the only rotation a file like that
/// carries. The walk never panics and never allocates the file.
pub fn has_container_transform(path: &Path) -> bool {
    walk_container_transform(path).unwrap_or(false)
}

/// One ISO-BMFF child box: its type and the byte range of its payload.
#[derive(Clone, Copy)]
struct ChildBox {
    kind: [u8; 4],
    payload: u64,
    end: u64,
}

/// A transform property as the primary item can carry it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transform {
    /// `irot`: a quarter-turn count counter-clockwise, in 90-degree units.
    Rotate { quarter_turns: u8 },
    /// `imir`: always a mirror, on the horizontal or vertical axis.
    Mirror,
}

impl Transform {
    /// An `irot` with a zero rotation count changes nothing. An `imir` always
    /// mirrors, so it is never the identity.
    fn is_identity(self) -> bool {
        matches!(self, Self::Rotate { quarter_turns: 0 })
    }
}

fn walk_container_transform(path: &Path) -> Result<bool, ()> {
    let mut file = File::open(path).map_err(|_| ())?;
    let len = file.metadata().map_err(|_| ())?.len();
    // Fewer bytes than one box header cannot describe a container; there is no
    // transform to trust, so defer to EXIF.
    if len < BOX_HEADER_BYTES {
        return Ok(false);
    }

    let Some(meta) = child_boxes(&mut file, 0, len)?
        .into_iter()
        .find(|child| child.kind == *b"meta")
    else {
        return Ok(false);
    };
    // A `meta` box bigger than the bound is not the property directory we
    // expect, so stop rather than trust a bogus length.
    if meta.end - meta.payload > MAX_META_BYTES {
        return Ok(false);
    }
    let children_start = meta.payload.saturating_add(FULL_BOX_PREFIX_BYTES);
    if children_start > meta.end {
        return Ok(false);
    }
    let meta_children = child_boxes(&mut file, children_start, meta.end)?;

    let Some(primary) = read_primary_item_id(&mut file, &meta_children)? else {
        // Without a primary item there is nothing to bind a transform to.
        return Ok(false);
    };
    let Some(iprp) = meta_children.iter().find(|child| child.kind == *b"iprp") else {
        return Ok(false);
    };
    let iprp_children = child_boxes(&mut file, iprp.payload, iprp.end)?;
    let Some(ipco) = iprp_children.iter().find(|child| child.kind == *b"ipco") else {
        return Ok(false);
    };
    let Some(ipma) = iprp_children.iter().find(|child| child.kind == *b"ipma") else {
        return Ok(false);
    };

    let properties = read_item_properties(&mut file, ipco)?;
    let associations = read_property_associations(&mut file, ipma)?;
    Ok(primary_is_transformed(&properties, &associations, primary))
}

/// Every direct child of `start..end`, in document order. `read_box_header`
/// proves each child fits inside its parent, so the loop always advances.
fn child_boxes(file: &mut File, start: u64, end: u64) -> Result<Vec<ChildBox>, ()> {
    let mut boxes = Vec::new();
    let mut cursor = start;
    while cursor < end {
        let (size, kind, header_len) = read_box_header(file, cursor, end)?;
        // `read_box_header` proved `size <= end - cursor`, so this cannot wrap.
        let box_end = cursor + size;
        boxes.push(ChildBox {
            kind,
            payload: cursor + header_len,
            end: box_end,
        });
        cursor = box_end;
    }
    Ok(boxes)
}

/// Read `len` bytes at `offset`.
fn read_bytes_at(file: &mut File, offset: u64, len: usize) -> Result<Vec<u8>, ()> {
    let mut buf = vec![0u8; len];
    file.seek(SeekFrom::Start(offset)).map_err(|_| ())?;
    file.read_exact(&mut buf).map_err(|_| ())?;
    Ok(buf)
}

/// The `pitm` primary item id, or `None` when the box is absent.
fn read_primary_item_id(file: &mut File, meta_children: &[ChildBox]) -> Result<Option<u32>, ()> {
    let Some(pitm) = meta_children.iter().find(|child| child.kind == *b"pitm") else {
        return Ok(None);
    };
    let payload_len = pitm.end - pitm.payload;
    if payload_len < FULL_BOX_PREFIX_BYTES + 2 {
        return Err(());
    }
    let preamble = read_bytes_at(file, pitm.payload, 6)?;
    match preamble[0] {
        0 => Ok(Some(u32::from(u16::from_be_bytes([
            preamble[4],
            preamble[5],
        ])))),
        1 => {
            if payload_len < FULL_BOX_PREFIX_BYTES + 4 {
                return Err(());
            }
            let bytes = read_bytes_at(file, pitm.payload, 8)?;
            Ok(Some(u32::from_be_bytes([
                bytes[4], bytes[5], bytes[6], bytes[7],
            ])))
        }
        _ => Err(()),
    }
}

/// The property list in `ipco`, indexed as `ipma` references it: entry `n` is
/// the `n + 1` property box in document order. A non-transform property is
/// `None`; the transform payload is read here so no later step needs the file.
fn read_item_properties(file: &mut File, ipco: &ChildBox) -> Result<Vec<Option<Transform>>, ()> {
    let mut properties = Vec::new();
    for child in child_boxes(file, ipco.payload, ipco.end)? {
        let transform = if child.kind == *b"irot" {
            // The low two bits are the quarter-turn count counter-clockwise;
            // the upper six are reserved. Angle 0 is the identity.
            Some(Transform::Rotate {
                quarter_turns: read_transform_byte(file, &child)? & 0b11,
            })
        } else if child.kind == *b"imir" {
            // Read the payload so a malformed box is caught here, then treat it
            // as a mirror: there is no `imir` identity.
            read_transform_byte(file, &child)?;
            Some(Transform::Mirror)
        } else {
            None
        };
        properties.push(transform);
    }
    Ok(properties)
}

/// The single payload byte of an `irot`/`imir` box.
fn read_transform_byte(file: &mut File, child: &ChildBox) -> Result<u8, ()> {
    if child.end - child.payload < 1 {
        return Err(());
    }
    Ok(read_bytes_at(file, child.payload, 1)?[0])
}

/// The `ipma` item-to-property associations: each item id with the 1-based
/// property indices associated with it. The essential bit is not needed — an
/// identity transform is irrelevant whether or not it is essential — so only
/// the index is kept.
fn read_property_associations(
    file: &mut File,
    ipma: &ChildBox,
) -> Result<Vec<(u32, Vec<u32>)>, ()> {
    let payload_len = ipma.end - ipma.payload;
    if payload_len < FULL_BOX_PREFIX_BYTES + 4 {
        return Err(());
    }
    // `ipma` is a child of the bounded `meta`, so reading it whole is bounded
    // by `MAX_META_BYTES`.
    let len = usize::try_from(payload_len).map_err(|_| ())?;
    let bytes = read_bytes_at(file, ipma.payload, len)?;

    let version = bytes[0];
    if version > 1 {
        return Err(());
    }
    let item_id_bytes = if version == 0 { 2 } else { 4 };
    let association_bytes = if bytes[3] & 1 == 1 { 2 } else { 1 };
    // `entry_count` is a 32-bit field, unlike `iinf`'s 16-bit one.
    let entry_count = usize::try_from(u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
        .map_err(|_| ())?;

    let mut cursor = 8;
    let mut entries = Vec::with_capacity(entry_count.min(bytes.len()));
    for _ in 0..entry_count {
        if cursor + item_id_bytes + 1 > bytes.len() {
            return Err(());
        }
        let item_id = if item_id_bytes == 2 {
            u32::from(u16::from_be_bytes([bytes[cursor], bytes[cursor + 1]]))
        } else {
            u32::from_be_bytes([
                bytes[cursor],
                bytes[cursor + 1],
                bytes[cursor + 2],
                bytes[cursor + 3],
            ])
        };
        cursor += item_id_bytes;

        let association_count = usize::from(bytes[cursor]);
        cursor += 1;
        if cursor + association_count * association_bytes > bytes.len() {
            return Err(());
        }
        let mut indices = Vec::with_capacity(association_count);
        for _ in 0..association_count {
            let index = if association_bytes == 2 {
                let value = u16::from_be_bytes([bytes[cursor], bytes[cursor + 1]]);
                cursor += 2;
                u32::from(value & 0x7fff)
            } else {
                let value = bytes[cursor];
                cursor += 1;
                u32::from(value & 0x7f)
            };
            indices.push(index);
        }
        entries.push((item_id, indices));
    }
    Ok(entries)
}

/// Whether any property associated with `primary` is a transform that changes
/// the geometry. An association to a property index that does not exist is
/// ignored: it cannot name a transform we failed to read.
fn primary_is_transformed(
    properties: &[Option<Transform>],
    associations: &[(u32, Vec<u32>)],
    primary: u32,
) -> bool {
    let Some((_, indices)) = associations.iter().find(|(item, _)| *item == primary) else {
        return false;
    };
    indices.iter().any(|index| {
        index
            .checked_sub(1)
            .and_then(|zero_based| properties.get(zero_based as usize))
            .is_some_and(|property| matches!(property, Some(transform) if !transform.is_identity()))
    })
}

/// One box in `start..end`: its total size, type, and header length. Errors
/// mean the bytes do not describe a box we can trust.
fn read_box_header(file: &mut File, offset: u64, limit: u64) -> Result<(u64, [u8; 4], u64), ()> {
    let available = limit.saturating_sub(offset);
    if available < BOX_HEADER_BYTES {
        return Err(());
    }
    let mut header = [0u8; BOX_HEADER_BYTES as usize];
    file.seek(SeekFrom::Start(offset)).map_err(|_| ())?;
    file.read_exact(&mut header).map_err(|_| ())?;

    let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let kind = [header[4], header[5], header[6], header[7]];
    let mut size = u64::from(size32);
    let mut header_len = BOX_HEADER_BYTES;

    if size32 == 1 {
        // "largesize" replaces the 32-bit size for boxes over 4 GiB.
        if available < BOX_HEADER_BYTES + LARGE_SIZE_BYTES {
            return Err(());
        }
        let mut large = [0u8; LARGE_SIZE_BYTES as usize];
        file.read_exact(&mut large).map_err(|_| ())?;
        size = u64::from_be_bytes(large);
        header_len += LARGE_SIZE_BYTES;
    } else if size32 == 0 {
        // Size 0 means "extends to the end of the parent" (or the file).
        size = available;
    }

    if size < header_len || size > available {
        return Err(());
    }
    Ok((size, kind, header_len))
}

/// The ICC colour profile embedded in the HEIC at `path`, or `None`.
///
/// Descends `meta` → `iprp` → `ipco` and returns the payload of the first
/// `colr` box whose four-byte colour type is `prof`. A `colr`/`nclx` box
/// describes the colour space but carries no ICC profile, so it is ignored.
///
/// The answer over-approximates differently from [`has_container_transform`]:
/// `ipco` holds properties for every item, and `ipma` is not parsed here, so an
/// auxiliary item's profile can be preferred when the primary has none. That
/// direction cannot rotate or corrupt a picture; it only keeps a truthful
/// profile.
///
/// Every failure — an I/O error, a malformed box, a missing `ipco`, or a
/// payload outside [`MAX_META_BYTES`] — answers `None`. The walk never errors,
/// never panics, and never reads `mdat`.
pub fn color_profile(path: &Path) -> Option<Vec<u8>> {
    walk_color_profile(path).ok().flatten()
}

fn walk_color_profile(path: &Path) -> Result<Option<Vec<u8>>, ()> {
    let mut file = File::open(path).map_err(|_| ())?;
    let len = file.metadata().map_err(|_| ())?.len();
    // Fewer bytes than one box header is not a container.
    if len < BOX_HEADER_BYTES {
        return Err(());
    }
    walk_color_profile_boxes(&mut file, 0, len, 0, false)
}

/// Walk the boxes in `start..end`, descending only into `meta`, `iprp` and
/// `ipco`, and return the ICC payload of the first `colr`/`prof` child of an
/// `ipco`. Every other box is skipped by seeking to its end, so `mdat`
/// payloads never reach a read.
fn walk_color_profile_boxes(
    file: &mut File,
    start: u64,
    end: u64,
    depth: usize,
    in_property_container: bool,
) -> Result<Option<Vec<u8>>, ()> {
    if depth > MAX_BOX_DEPTH {
        return Err(());
    }
    let mut cursor = start;
    while cursor < end {
        let (size, kind, header_len) = read_box_header(file, cursor, end)?;
        // `read_box_header` proved `size <= end - cursor`, so this cannot wrap.
        let box_end = cursor + size;
        let payload = cursor + header_len;

        if in_property_container && kind == *b"colr" {
            let payload_len = box_end - payload;
            // A `colr` needs at least the four-byte colour type and one ICC
            // byte, and never more than the meta bound.
            if payload_len <= 4 || payload_len > MAX_META_BYTES {
                return Err(());
            }
            let mut buf = vec![0u8; payload_len as usize];
            file.seek(SeekFrom::Start(payload)).map_err(|_| ())?;
            file.read_exact(&mut buf).map_err(|_| ())?;
            if buf[..4] == *b"prof" {
                return Ok(Some(buf.split_off(4)));
            }
            // `nclx` (or any other colour type) is not an ICC profile.
        }

        let descend = if kind == *b"meta" {
            // A full box: the first four payload bytes are version/flags.
            if size > MAX_META_BYTES {
                return Err(());
            }
            let children = payload.saturating_add(FULL_BOX_PREFIX_BYTES);
            if children > box_end {
                return Err(());
            }
            Some((children, false))
        } else if kind == *b"iprp" {
            Some((payload, false))
        } else if kind == *b"ipco" {
            Some((payload, true))
        } else {
            None
        };

        if let Some((children, ipco)) = descend {
            if let Some(profile) =
                walk_color_profile_boxes(file, children, box_end, depth + 1, ipco)?
            {
                return Ok(Some(profile));
            }
        }
        cursor = box_end;
    }
    Ok(None)
}

/// Encode `image` to HEIC bytes at `quality` with `preset`, 4:2:0 and 8-bit.
/// Callers composite alpha onto a background first: HEIC has no alpha channel.
pub fn encode(image: &DynamicImage, quality: u8, preset: Preset) -> Result<Vec<u8>, HeicError> {
    guard("encoder", || encode_inner(image, quality, preset))?
}

fn encode_inner(image: &DynamicImage, quality: u8, preset: Preset) -> Result<Vec<u8>, HeicError> {
    let config = heif::EncoderConfig {
        quality,
        preset: codec_preset(preset),
        chroma: heif::Chroma::Yuv420,
        bit_depth: heif::BitDepth::Eight,
        ..Default::default()
    };
    let mut buf: Vec<u8> = Vec::new();
    match image {
        // The common case: the caller already handed us RGB8, so write its
        // buffer straight through the encoder. `to_rgb8()` here would clone
        // the whole frame for nothing.
        DynamicImage::ImageRgb8(rgb) => {
            let encoder = heif::HeifEncoder::new_with_config(&mut buf, config);
            rgb.write_with_encoder(encoder)
                .map_err(|err| classify_encode_error(&err))?;
        }
        // Defensive: the seam still accepts any color type, the codec takes RGB8.
        other => {
            let encoder = heif::HeifEncoder::new_with_config(&mut buf, config);
            DynamicImage::ImageRgb8(other.to_rgb8())
                .write_with_encoder(encoder)
                .map_err(|err| classify_encode_error(&err))?;
        }
    }
    Ok(buf)
}

/// Our preset vocabulary mapped onto the crate's enum.
fn codec_preset(preset: Preset) -> heif::Preset {
    match preset {
        Preset::Fast => heif::Preset::Fast,
        Preset::Medium => heif::Preset::Medium,
        Preset::Slow => heif::Preset::Slow,
    }
}

/// Bits per channel of the source image. Test-only: the fixture corpus is the
/// only consumer, so a release build carries none of this.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitDepth {
    Eight,
    Ten,
    Twelve,
}

#[cfg(test)]
impl BitDepth {
    /// The per-channel depth as the fixture manifest records it.
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Eight => 8,
            Self::Ten => 10,
            Self::Twelve => 12,
        }
    }
}

/// What the container header says about the image, without decoding pixels.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct ProbeInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: BitDepth,
}

/// Read only the header facts of the HEIC at `path`, skipping the pixel decode.
/// Test-only: the fixture corpus is the only consumer.
#[cfg(test)]
pub fn probe(path: &Path) -> Result<ProbeInfo, HeicError> {
    let data = std::fs::read(path).map_err(|err| HeicError::Io(err.to_string()))?;
    guard("decoder", || -> Result<ProbeInfo, HeicError> {
        let info =
            heif::probe(&data).map_err(|err| HeicError::CorruptContainer(err.to_string()))?;
        Ok(ProbeInfo {
            width: info.width,
            height: info.height,
            // The wrapper collapses every depth it cannot express to `Eight`,
            // which is a wrapper limitation, not a seam failure.
            bit_depth: match info.bit_depth {
                heif::BitDepth::Ten => BitDepth::Ten,
                heif::BitDepth::Twelve => BitDepth::Twelve,
                _ => BitDepth::Eight,
            },
        })
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::error::{DecodingError, EncodingError, ImageFormatHint};
    use std::io;
    use std::io::Write;
    use std::path::PathBuf;

    fn decoding_error(err: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ImageError {
        ImageError::Decoding(DecodingError::new(
            ImageFormatHint::Name("HEIF".into()),
            err,
        ))
    }

    fn encoding_error(err: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ImageError {
        ImageError::Encoding(EncodingError::new(
            ImageFormatHint::Name("HEIF".into()),
            err,
        ))
    }

    #[test]
    fn classify_container_error_marks_bad_input() {
        let decoded = decoding_error(heif::HeifError::Decode("invalid box".into()));
        assert!(matches!(
            classify_container_error(decoded),
            HeicError::CorruptContainer(_)
        ));

        let io = ImageError::IoError(io::Error::new(io::ErrorKind::NotFound, "no such file"));
        assert!(matches!(classify_container_error(io), HeicError::Io(_)));
    }

    #[test]
    fn classify_decode_error_marks_pixel_failures() {
        let decoded = decoding_error(heif::HeifError::Decode("bad tile data".into()));
        assert!(matches!(
            classify_decode_error(decoded),
            HeicError::Decode(_)
        ));

        let io = ImageError::IoError(io::Error::new(io::ErrorKind::UnexpectedEof, "short read"));
        assert!(matches!(classify_decode_error(io), HeicError::Io(_)));
    }

    #[test]
    fn encoder_init_failure_is_encoder_unavailable() {
        let err = encoding_error(heif::HeifError::EncoderInit("no x265".into()));
        match classify_encode_error(&err) {
            HeicError::EncoderUnavailable(detail) => {
                assert!(detail.contains("encoder initialization failed"), "{detail}");
            }
            other => panic!("expected EncoderUnavailable, got {other:?}"),
        }
    }

    #[test]
    fn other_encode_failures_stay_encode() {
        let err = encoding_error(heif::HeifError::Encode("out of memory".into()));
        assert!(matches!(classify_encode_error(&err), HeicError::Encode(_)));
    }

    struct PanickingReader;

    impl Read for PanickingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            panic!("reader exploded");
        }
    }

    #[test]
    fn a_panicking_reader_is_a_decoder_panic() {
        let result = decode_from(PanickingReader);
        assert!(matches!(result, Err(HeicError::Panic { stage: "decoder" })));
    }

    #[test]
    fn an_encoder_panic_is_an_encoder_panic() {
        let result = guard("encoder", || -> () { panic!("encoder exploded") });
        assert!(matches!(result, Err(HeicError::Panic { stage: "encoder" })));
    }

    #[test]
    fn a_contained_panic_reports_its_cause() {
        take_panic_log();

        let result = guard("decoder", || -> () { panic!("sentinel-cause") });

        let err = result.expect_err("the panic must be contained");
        assert!(matches!(&err, HeicError::Panic { stage: "decoder" }));
        assert_eq!(
            err.to_string(),
            "the HEIC decoder crashed while processing this file",
            "the seam's Display text is frozen"
        );

        let lines = take_panic_log();
        assert_eq!(
            lines.len(),
            1,
            "exactly one line per contained panic: {lines:?}"
        );
        let line = &lines[0];
        assert!(line.contains("sentinel-cause"), "{line}");
        assert!(line.contains("decoder"), "{line}");
        assert!(
            line.contains("heic.rs:"),
            "the line must carry the seam call site: {line}"
        );

        // Show the captured line once when run with --nocapture.
        println!("captured panic line: {line}");
    }

    #[test]
    fn a_non_string_panic_payload_is_still_observable() {
        take_panic_log();

        let result = guard("encoder", || std::panic::panic_any(42u8));

        let err = result.expect_err("the non-string panic must be contained");
        assert!(matches!(&err, HeicError::Panic { stage: "encoder" }));
        assert_eq!(
            err.to_string(),
            "the HEIC encoder crashed while processing this file"
        );

        let lines = take_panic_log();
        assert_eq!(
            lines.len(),
            1,
            "exactly one line per contained panic: {lines:?}"
        );
        let line = &lines[0];
        assert!(line.contains("<non-string panic payload>"), "{line}");
        assert!(line.contains("encoder"), "{line}");
    }

    #[test]
    fn error_messages_are_readable() {
        let variants = [
            HeicError::CorruptContainer("detail".into()),
            HeicError::Decode("detail".into()),
            HeicError::EncoderUnavailable("detail".into()),
            HeicError::Encode("detail".into()),
            HeicError::Panic { stage: "decoder" },
            HeicError::Io("detail".into()),
        ];
        for err in &variants {
            assert!(!err.to_string().is_empty(), "{err:?}");
        }

        let naming_heic = [
            HeicError::CorruptContainer("detail".into()),
            HeicError::Decode("detail".into()),
            HeicError::EncoderUnavailable("detail".into()),
            HeicError::Encode("detail".into()),
            HeicError::Panic { stage: "encoder" },
        ];
        for err in &naming_heic {
            assert!(err.to_string().contains("HEIC"), "{err:?}");
        }
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// The only file allowed to name the crate.
    const SEAM_FILE: &str = "heic.rs";

    /// Files whose text names the crate, returned in input order. A module has
    /// leaked the seam when its text contains `heif::` or the `use heif`
    /// import form; anything else is our own type.
    fn scan_for_heif_references(files: &[(String, String)]) -> Vec<String> {
        files
            .iter()
            .filter(|(_, text)| text.contains("heif::") || text.contains("use heif"))
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// Every `.rs` file under `root`, recursively. Entries are sorted at each
    /// level so the walk order, and therefore any report built from it, is
    /// deterministic.
    fn rust_sources_under(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut entries: Vec<PathBuf> = std::fs::read_dir(root)
            .unwrap_or_else(|err| panic!("read {}: {err}", root.display()))
            .map(|entry| entry.expect("directory entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                found.extend(rust_sources_under(&path));
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                found.push(path);
            }
        }
        found
    }

    /// Offending modules under `src-tauri/src`, with the seam itself skipped.
    fn heif_references_in_src_tree() -> Vec<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let files: Vec<(String, String)> = rust_sources_under(&root)
            .into_iter()
            .filter(|path| path.file_name().and_then(|name| name.to_str()) != Some(SEAM_FILE))
            .map(|path| {
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (path.to_string_lossy().into_owned(), text)
            })
            .collect();
        scan_for_heif_references(&files)
    }

    #[test]
    fn scan_flags_an_offender() {
        let files = vec![
            (
                "src-tauri/src/leaky.rs".to_string(),
                "let decoder = heif::HeifDecoder::new(reader);".to_string(),
            ),
            (
                "src-tauri/src/clean.rs".to_string(),
                "use image::{DynamicImage, ImageReader};".to_string(),
            ),
            (
                "src-tauri/src/imports_the_crate.rs".to_string(),
                "use heif;".to_string(),
            ),
        ];

        assert_eq!(
            scan_for_heif_references(&files),
            vec![
                "src-tauri/src/leaky.rs".to_string(),
                "src-tauri/src/imports_the_crate.rs".to_string(),
            ]
        );
    }

    #[test]
    fn only_the_seam_module_names_the_heif_crate() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(
            rust_sources_under(&root).len() > 1,
            "the walker found no source tree under {}",
            root.display()
        );

        let offenders = heif_references_in_src_tree();
        assert!(
            offenders.is_empty(),
            "only {SEAM_FILE} may name the heif crate; these modules do: {}",
            offenders.join(", ")
        );
    }

    #[test]
    fn plain_heic_decodes_to_eight_bit_rgb() {
        let image = decode(&fixture("photo.heic")).expect("decode photo.heic");
        assert_eq!((image.width(), image.height()), (40, 30));
        assert_eq!(image.color(), image::ColorType::Rgb8);
    }

    #[test]
    fn twelve_bit_heic_decodes_to_sixteen_bit_pixels() {
        let image = decode(&fixture("deep12.heic")).expect("decode deep12.heic");
        assert_eq!((image.width(), image.height()), (40, 30));
        assert_eq!(image.color(), image::ColorType::Rgb16);
    }

    #[test]
    fn dimensions_match_the_decoded_image() {
        for name in ["photo.heic", "deep12.heic", "burst.heic", "rotated.heic"] {
            let path = fixture(name);
            let image = decode(&path).unwrap_or_else(|err| panic!("{name}: {err}"));
            let dims = dimensions(&path).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert_eq!(dims, (image.width(), image.height()), "{name}");
        }
    }

    #[test]
    fn a_truncated_container_is_a_readable_error() {
        let bytes = std::fs::read(fixture("photo.heic")).expect("read photo.heic");
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("truncated.heic");
        std::fs::write(&path, &bytes[..64]).expect("write truncated container");

        let err = decode(&path).expect_err("truncated container must fail");
        assert!(
            matches!(err, HeicError::CorruptContainer(_)),
            "expected CorruptContainer, got {err:?}"
        );
        assert!(err.to_string().starts_with("HEIC decode failed"), "{err}");
    }

    #[test]
    fn ascii_bytes_are_a_corrupt_container() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("not-an-image.heic");
        std::fs::write(&path, b"0123456789").expect("write ascii bytes");

        assert!(
            matches!(decode(&path), Err(HeicError::CorruptContainer(_))),
            "expected CorruptContainer for ascii bytes"
        );
    }

    #[test]
    fn probe_reports_the_source_depth() {
        let photo = probe(&fixture("photo.heic")).expect("probe photo.heic");
        assert_eq!((photo.width, photo.height), (40, 30));
        assert_eq!(photo.bit_depth, BitDepth::Eight);

        let deep = probe(&fixture("deep12.heic")).expect("probe deep12.heic");
        assert_eq!((deep.width, deep.height), (40, 30));
        assert_eq!(deep.bit_depth, BitDepth::Twelve);
    }

    #[test]
    fn bit_depth_maps_to_manifest_depths() {
        assert_eq!(BitDepth::Eight.as_u8(), 8);
        assert_eq!(BitDepth::Ten.as_u8(), 10);
        assert_eq!(BitDepth::Twelve.as_u8(), 12);
    }

    #[test]
    fn a_multi_image_file_decodes_its_primary_image() {
        let image = decode(&fixture("burst.heic")).expect("decode burst.heic");
        assert_eq!(
            (image.width(), image.height()),
            (40, 30),
            "primary image is 40x30; the 20x15 auxiliary must be ignored"
        );
    }

    #[test]
    fn container_transform_detection_is_exact_on_fixtures_and_conservative_on_garbage() {
        // The corpus is the exact case: four files whose primary carries a
        // transform, and the files that must not claim one. `burst.heic`'s
        // auxiliary has a `clap`, not a rotation; the two C6 fixtures carry a
        // transform on an auxiliary item or an identity rotation on the primary.
        for name in [
            "rotated.heic",
            "container-exif-rotate.heic",
            "container-exif-mirror.heic",
            "deep10-rotated.heic",
        ] {
            assert!(
                has_container_transform(&fixture(name)),
                "{name} carries a primary-item container transform"
            );
        }
        for name in [
            "photo.heic",
            "deep12.heic",
            "burst.heic",
            "exif-orientation.heic",
            "aux-transform-exif.heic",
            "identity-irot-exif.heic",
        ] {
            assert!(
                !has_container_transform(&fixture(name)),
                "{name} must not claim a primary-item transform"
            );
        }

        // Bytes that stop inside the meta box cannot be walked. C6 reversed the
        // old defensive `true`: an unparseable container is not evidence of a
        // transform, so the file is handed back to EXIF instead of losing its
        // rotation. The test name keeps its original slot; the contract is now
        // "never invent a transform we did not read".
        let bytes = std::fs::read(fixture("photo.heic")).expect("read photo.heic");
        let dir = tempfile::tempdir().expect("tempdir");
        let truncated = dir.path().join("truncated.heic");
        std::fs::write(&truncated, &bytes[..64]).expect("write truncated container");
        assert!(
            !has_container_transform(&truncated),
            "the first 64 bytes of photo.heic are an unparseable container, so EXIF decides"
        );

        // Not a container at all: the fake size overruns the file.
        let ascii = dir.path().join("ascii.heic");
        std::fs::write(&ascii, b"0123456789").expect("write ascii bytes");
        assert!(
            !has_container_transform(&ascii),
            "ASCII bytes named .heic carry no readable transform, so EXIF decides"
        );
    }

    /// A synthetic container carrying exactly what the transform walk reads:
    /// `pitm` (when `primary` is `Some`), `iprp` -> `ipco` with `properties`, and
    /// `ipma` with `(item id, association bytes)` entries. No `mdat` is needed
    /// because the walk never reads one.
    fn container_with_item_map(
        primary: Option<u32>,
        properties: &[Vec<u8>],
        entries: &[(u32, Vec<u8>)],
    ) -> Vec<u8> {
        let ipco = box_bytes(b"ipco", &properties.concat());

        let mut ipma_payload = vec![0u8; FULL_BOX_PREFIX_BYTES as usize];
        let count = u32::try_from(entries.len()).expect("entry count fits u32");
        ipma_payload.extend_from_slice(&count.to_be_bytes());
        for (item, associations) in entries {
            let item_id = u16::try_from(*item).expect("version-0 item id fits u16");
            ipma_payload.extend_from_slice(&item_id.to_be_bytes());
            ipma_payload.push(u8::try_from(associations.len()).expect("association count fits u8"));
            ipma_payload.extend_from_slice(associations);
        }
        let ipma = box_bytes(b"ipma", &ipma_payload);

        let iprp = box_bytes(b"iprp", &[ipco, ipma].concat());
        let mut meta_payload = vec![0u8; FULL_BOX_PREFIX_BYTES as usize];
        if let Some(primary) = primary {
            let item_id = u16::try_from(primary).expect("version-0 primary fits u16");
            let mut pitm_payload = vec![0u8; FULL_BOX_PREFIX_BYTES as usize];
            pitm_payload.extend_from_slice(&item_id.to_be_bytes());
            meta_payload.extend_from_slice(&box_bytes(b"pitm", &pitm_payload));
        }
        meta_payload.extend_from_slice(&iprp);
        box_bytes(b"meta", &meta_payload)
    }

    /// An `irot` box whose payload encodes `quarter_turns` counter-clockwise.
    fn rotation(quarter_turns: u8) -> Vec<u8> {
        box_bytes(b"irot", &[quarter_turns & 0b11])
    }

    fn horizontal_mirror() -> Vec<u8> {
        box_bytes(b"imir", &[1])
    }

    /// The essential bit (0x80 in the one-byte association) must not hide an
    /// association: the primary really does carry the rotation either way.
    const ESSENTIAL: u8 = 0x80;

    #[test]
    fn a_quarter_turn_associated_with_the_primary_counts() {
        let (_dir, path) = write_container(
            "primary-rotate.heic",
            &container_with_item_map(
                Some(1),
                &[rotation(1)],
                &[(1, vec![1]), (2, vec![1 | ESSENTIAL])],
            ),
        );
        assert!(
            has_container_transform(&path),
            "irot 90 on the primary is a transform"
        );
    }

    #[test]
    fn an_essential_association_is_still_read() {
        let (_dir, path) = write_container(
            "primary-rotate-essential.heic",
            &container_with_item_map(Some(1), &[rotation(3)], &[(1, vec![1 | ESSENTIAL])]),
        );
        assert!(
            has_container_transform(&path),
            "the essential bit must be stripped, not hide the rotation"
        );
    }

    #[test]
    fn a_mirror_associated_with_the_primary_counts() {
        let (_dir, path) = write_container(
            "primary-mirror.heic",
            &container_with_item_map(Some(1), &[horizontal_mirror()], &[(1, vec![1])]),
        );
        assert!(
            has_container_transform(&path),
            "imir always mirrors, so it is never the identity"
        );
    }

    #[test]
    fn an_identity_rotation_on_the_primary_does_not_count() {
        let (_dir, path) = write_container(
            "primary-identity.heic",
            &container_with_item_map(Some(1), &[rotation(0)], &[(1, vec![1])]),
        );
        assert!(
            !has_container_transform(&path),
            "irot angle 0 changes nothing; EXIF must still be applied"
        );
    }

    #[test]
    fn a_transform_on_an_auxiliary_item_does_not_count() {
        let (_dir, path) = write_container(
            "auxiliary-only.heic",
            &container_with_item_map(
                Some(1),
                &[rotation(3)],
                // The primary is item 1 and has no properties; the thumbnail is
                // item 2 and carries the rotation.
                &[(1, Vec::new()), (2, vec![1 | ESSENTIAL])],
            ),
        );
        assert!(
            !has_container_transform(&path),
            "a thumbnail's rotation says nothing about the primary's geometry"
        );
    }

    #[test]
    fn a_transform_on_a_later_item_does_not_count_when_the_primary_has_a_crop() {
        // The real `burst.heic` shape: the primary's associations come first and
        // each item's list is independent. Property 1 is a crop (not a
        // transform), property 2 is the auxiliary's rotation.
        let crop = box_bytes(b"clap", &[0u8; 32]);
        let (_dir, path) = write_container(
            "primary-crop-aux-rotate.heic",
            &container_with_item_map(
                Some(1),
                &[crop, rotation(1)],
                &[(1, vec![1]), (2, vec![1, 2 | ESSENTIAL])],
            ),
        );
        assert!(
            !has_container_transform(&path),
            "the primary only has a crop; the rotation belongs to item 2"
        );
    }

    #[test]
    fn a_primary_without_associations_defers_to_exif() {
        let (_dir, path) = write_container(
            "primary-unassociated.heic",
            &container_with_item_map(Some(1), &[rotation(1)], &[(2, vec![1])]),
        );
        assert!(!has_container_transform(&path));
    }

    #[test]
    fn a_container_without_pitm_defers_to_exif() {
        let (_dir, path) = write_container(
            "no-pitm.heic",
            &container_with_item_map(None, &[rotation(1)], &[(1, vec![1])]),
        );
        assert!(
            !has_container_transform(&path),
            "without a primary item there is nothing to bind the transform to"
        );
    }

    #[test]
    fn a_container_without_ipma_defers_to_exif() {
        // A well-formed ipco with a rotation, but no association table: the
        // property cannot be tied to any item.
        let ipco = box_bytes(b"ipco", &rotation(1));
        let iprp = box_bytes(b"iprp", &ipco);
        let mut meta_payload = vec![0u8; FULL_BOX_PREFIX_BYTES as usize];
        meta_payload.extend_from_slice(&box_bytes(b"pitm", &[0u8, 0, 0, 0, 0, 1]));
        meta_payload.extend_from_slice(&iprp);
        let (_dir, path) = write_container("no-ipma.heic", &box_bytes(b"meta", &meta_payload));
        assert!(!has_container_transform(&path));
    }

    #[test]
    fn an_association_to_a_missing_property_is_ignored() {
        let (_dir, path) = write_container(
            "missing-property.heic",
            &container_with_item_map(Some(1), &[], &[(1, vec![3])]),
        );
        assert!(
            !has_container_transform(&path),
            "an index past the property list cannot name a transform"
        );
    }

    #[test]
    fn a_transform_box_without_its_payload_defers_to_exif() {
        let (_dir, path) = write_container(
            "short-irot.heic",
            &container_with_item_map(Some(1), &[box_bytes(b"irot", &[])], &[(1, vec![1])]),
        );
        assert!(
            !has_container_transform(&path),
            "a malformed irot cannot be trusted, so EXIF decides"
        );
    }

    #[test]
    fn an_oversized_meta_box_defers_to_exif() {
        // The declared meta box is over MAX_META_BYTES and really that long, so
        // the bound — not a truncated read — is what stops the walk.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oversized-meta-transform.heic");
        let declared = u32::try_from(MAX_META_BYTES + 1).expect("bound fits in 32 bits");
        let mut file = File::create(&path).expect("create oversized meta");
        file.write_all(&declared.to_be_bytes()).expect("write size");
        file.write_all(b"meta").expect("write kind");
        file.set_len(u64::from(declared))
            .expect("extend to the declared size");
        drop(file);
        assert!(!has_container_transform(&path));
    }

    #[test]
    fn color_profile_returns_the_embedded_colr_prof_payload() {
        let expected = std::fs::read(fixture("icc/sP3-display-p3.icc"))
            .expect("read the committed sP3 profile");
        assert_eq!(expected.len(), 480, "the committed profile is 480 bytes");

        for name in ["wide-gamut.heic", "metadata.heic"] {
            assert_eq!(
                color_profile(&fixture(name)).as_deref(),
                Some(expected.as_slice()),
                "{name} must yield exactly the committed sP3 bytes"
            );
        }
    }

    #[test]
    fn color_profile_is_none_without_a_prof_box() {
        assert_eq!(
            color_profile(&fixture("photo.heic")),
            None,
            "photo.heic carries colr/nclx, not an ICC profile"
        );

        // A synthetic colr/nclx is the only colour box but is not a profile.
        let nclx = box_bytes(b"colr", b"nclx\x00\x01\x00\x01\x00\x01\x00");
        let (_dir, path) = write_container("nclx.heic", &container_with_properties(&[nclx]));
        assert_eq!(
            color_profile(&path),
            None,
            "colr/nclx is not an ICC profile"
        );

        // A well-formed colr/prof parked in mdat must never be read.
        let prof = box_bytes(b"colr", &[b"prof".as_slice(), &[7u8; 480]].concat());
        let mut bytes = container_with_properties(&[]);
        bytes.extend_from_slice(&box_bytes(b"mdat", &prof));
        let (_dir, path) = write_container("mdat.heic", &bytes);
        assert_eq!(color_profile(&path), None, "mdat is never walked");
    }

    #[test]
    fn color_profile_ignores_a_malformed_or_oversized_box() {
        // Fewer bytes than one box header is not a container.
        let (_dir, path) = write_container("truncated.heic", b"\x00\x00\x00");
        assert_eq!(color_profile(&path), None);

        // A top-level box smaller than its own header.
        let mut bogus = Vec::new();
        bogus.extend_from_slice(&4u32.to_be_bytes());
        bogus.extend_from_slice(b"meta");
        let (_dir, path) = write_container("bogus-size.heic", &bogus);
        assert_eq!(color_profile(&path), None);

        // meta -> iprp with no ipco at all.
        let iprp = box_bytes(b"iprp", &[]);
        let mut meta_payload = vec![0u8; 4];
        meta_payload.extend_from_slice(&iprp);
        let (_dir, path) = write_container("missing-ipco.heic", &box_bytes(b"meta", &meta_payload));
        assert_eq!(color_profile(&path), None);

        // An ipco property declaring more bytes than its parent holds.
        let mut oversized_colr = Vec::new();
        oversized_colr.extend_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        oversized_colr.extend_from_slice(b"colr");
        oversized_colr.extend_from_slice(b"prof");
        let (_dir, path) = write_container(
            "oversized-colr.heic",
            &container_with_properties(&[oversized_colr]),
        );
        assert_eq!(color_profile(&path), None);

        // A meta box over the 1 MiB bound. The file really is that long, so
        // the bound (not a truncated read) is what rejects it.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("oversized-meta.heic");
        let declared = u32::try_from(MAX_META_BYTES + 1).expect("bound fits in 32 bits");
        let mut file = File::create(&path).expect("create oversized meta");
        file.write_all(&declared.to_be_bytes()).expect("write size");
        file.write_all(b"meta").expect("write kind");
        file.set_len(u64::from(declared))
            .expect("extend to the declared size");
        drop(file);
        assert_eq!(color_profile(&path), None);
    }

    /// Serialize one ISO-BMFF box: 32-bit size, four-byte type, payload.
    fn box_bytes(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = u32::try_from(8 + payload.len()).expect("synthetic box fits in 32 bits");
        let mut out = Vec::with_capacity(size as usize);
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    /// `meta` -> `iprp` -> `ipco` holding exactly `properties`, with the `meta`
    /// full-box version/flags prefix the walk expects.
    fn container_with_properties(properties: &[Vec<u8>]) -> Vec<u8> {
        let ipco = box_bytes(b"ipco", &properties.concat());
        let iprp = box_bytes(b"iprp", &ipco);
        let mut meta_payload = vec![0u8; 4];
        meta_payload.extend_from_slice(&iprp);
        box_bytes(b"meta", &meta_payload)
    }

    fn write_container(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("write synthetic container");
        (dir, path)
    }

    fn sample_image() -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(320, 240, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
        }))
    }

    #[test]
    fn encoding_round_trips() {
        let image = sample_image();
        let bytes = encode(&image, 50, Preset::Fast).expect("encode sample");

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("round-trip.heic");
        std::fs::write(&path, &bytes).expect("write encoded heic");

        let decoded = decode(&path).expect("decode round-tripped heic");
        assert_eq!((decoded.width(), decoded.height()), (320, 240));
    }

    #[test]
    fn encode_settings_reach_the_codec() {
        let image = sample_image();

        let low = encode(&image, 30, Preset::Fast).expect("encode quality 30");
        let high = encode(&image, 90, Preset::Fast).expect("encode quality 90");
        assert_ne!(low, high, "quality must reach the codec");

        let fast = encode(&image, 50, Preset::Fast).expect("encode preset Fast");
        let slow = encode(&image, 50, Preset::Slow).expect("encode preset Slow");
        assert_ne!(fast, slow, "preset must reach the codec");
    }

    /// `rgb` re-expressed as an opaque RGBA image: a non-RGB8 variant whose
    /// `to_rgb8()` must reproduce the same pixels, so `encode` takes the
    /// conversion fallback with identical input.
    fn opaque_rgba_twin(rgb: &image::RgbImage) -> DynamicImage {
        let rgba = image::RgbaImage::from_fn(rgb.width(), rgb.height(), |x, y| {
            let [r, g, b] = rgb.get_pixel(x, y).0;
            image::Rgba([r, g, b, 255])
        });
        DynamicImage::ImageRgba8(rgba)
    }

    /// The borrowed-buffer arm and the `to_rgb8()` fallback arm must produce
    /// the same bytes. The first encode goes through
    /// `DynamicImage::ImageRgb8`; the second wraps the same pixels in RGBA so
    /// the encoder only sees them after `to_rgb8()`.
    #[test]
    fn rgb8_source_and_fallback_paths_emit_identical_bytes() {
        let photo = decode(&fixture("photo.heic")).expect("decode photo.heic");
        for (label, image) in [("photo.heic", photo), ("sample_image", sample_image())] {
            let DynamicImage::ImageRgb8(rgb) = &image else {
                panic!("{label}: expected an RGB8 image, got {:?}", image.color());
            };
            let twin = opaque_rgba_twin(rgb);
            assert_eq!(
                twin.to_rgb8().as_raw(),
                rgb.as_raw(),
                "{label}: the fallback twin must be pixel-identical"
            );

            for quality in [30, 90] {
                for preset in [Preset::Fast, Preset::Slow] {
                    let borrowed = encode(&image, quality, preset)
                        .unwrap_or_else(|err| panic!("{label} q{quality} {preset:?}: {err}"));
                    let fallback = encode(&twin, quality, preset).unwrap_or_else(|err| {
                        panic!("{label} q{quality} {preset:?} fallback: {err}")
                    });
                    assert_eq!(
                        borrowed, fallback,
                        "{label} q{quality} {preset:?}: borrowed RGB8 buffer must encode \
                         identically to the to_rgb8() fallback"
                    );
                }
            }
        }
    }

    /// Encode straight from an `RgbImage`, which is what the `ImageRgb8` arm
    /// of `encode_inner` does, and confirm the bytes round-trip.
    #[test]
    fn rgb_buffer_encodes_directly() {
        let rgb = image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x * 3 + y) % 256) as u8])
        });

        // The same settings `encode_inner` builds, so the two calls differ
        // only in how the borrowed buffer reaches the encoder.
        let config = heif::EncoderConfig {
            quality: 50,
            preset: codec_preset(Preset::Fast),
            chroma: heif::Chroma::Yuv420,
            bit_depth: heif::BitDepth::Eight,
            ..Default::default()
        };
        let mut direct = Vec::new();
        let encoder = heif::HeifEncoder::new_with_config(&mut direct, config);
        rgb.write_with_encoder(encoder)
            .expect("encode straight from an RgbImage");

        let seam = encode(&DynamicImage::ImageRgb8(rgb), 50, Preset::Fast)
            .expect("encode the Rgb8 variant through the seam");
        assert_eq!(
            direct, seam,
            "the Rgb8 variant must write the borrowed buffer through the seam"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("direct.heic");
        std::fs::write(&path, &seam).expect("write encoded heic");
        let decoded = decode(&path).expect("decode direct encode");
        assert_eq!((decoded.width(), decoded.height()), (64, 48));
    }
}
