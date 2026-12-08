//! Decoding for every supported input, including EXIF orientation.

use crate::formats::InputKind;
use image::{DynamicImage, Rgb, RgbImage};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Decode `path` into a `DynamicImage`, applying EXIF orientation where the
/// container does not already dictate the geometry.
///
/// For a HEIC input the primary item's container transform (`irot`/`imir`) is
/// authoritative: libheif applies it during decode, so the EXIF orientation is
/// applied only when the primary item carries no non-identity transform. The
/// association is exact — `heic::has_container_transform` follows `pitm`/`ipma`
/// to the primary item and inspects the rotation payload — so a transform on an
/// auxiliary item, an identity `irot`, or a container the walk cannot parse no
/// longer suppresses the tag. For every non-HEIC input the EXIF orientation is
/// applied unconditionally.
///
/// The precedence still matters for real encoder output: `heif-enc` — libheif's
/// own CLI — writes both the container transform and the source EXIF tag when it
/// encodes an EXIF-tagged JPEG (orientations 2, 3, 5, 6, 7, and 8), so the
/// container must win there.
pub fn load(path: &Path, kind: InputKind) -> Result<DynamicImage, String> {
    let mut img = if kind.is_heic() {
        crate::heic::decode(path).map_err(|err| err.to_string())?
    } else {
        let reader = image::ImageReader::open(path)
            .map_err(|e| format!("could not open file: {e}"))?
            .with_guessed_format()
            .map_err(|e| format!("could not read image: {e}"))?;
        reader
            .decode()
            .map_err(|e| format!("could not decode image: {e}"))?
    };

    // The container transform wins: only pay for the EXIF parse when the
    // primary item carries no non-identity `irot`/`imir` of its own.
    if !kind.is_heic() || !crate::heic::has_container_transform(path) {
        img = apply_orientation(img, read_orientation(path));
    }
    Ok(img)
}

/// Read only the dimensions, without decoding pixels where the format allows it.
pub fn dimensions(path: &Path, kind: InputKind) -> Option<(u32, u32)> {
    if kind.is_heic() {
        // The seam reads the header only; libheif's wrapper drains the reader,
        // so this costs a file read but skips the pixel decode. libheif reports
        // post-container-transform geometry, so swap only when the primary item
        // carries no non-identity transform and the EXIF tag says the stored
        // image is a quarter turn away. The short-circuit matters: a transformed
        // HEIC never pays for an EXIF parse.
        let (width, height) = crate::heic::dimensions(path).ok()?;
        if !crate::heic::has_container_transform(path) && matches!(read_orientation(path), 5..=8) {
            Some((height, width))
        } else {
            Some((width, height))
        }
    } else {
        let (width, height) = image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        // Report post-rotation dimensions so the list matches what a
        // conversion will actually produce.
        if matches!(read_orientation(path), 5..=8) {
            Some((height, width))
        } else {
            Some((width, height))
        }
    }
}

/// Apply the EXIF orientation transform, the pure half of orientation handling.
///
/// Split out from the read so the EXIF-spec matrix can be tested against a
/// synthetic image instead of a fixture, with no decoder in the loop. The tagged
/// values are the EXIF 2.32 orientation table; 0, 1, and anything out of range
/// mean "already upright" and pass through untouched, including the colour type.
pub(crate) fn apply_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn read_orientation(path: &Path) -> u32 {
    let Ok(file) = File::open(path) else {
        return 1;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .unwrap_or(1)
}

/// JPEG and HEIC carry no alpha channel, so transparent pixels are composited/// onto white instead of silently turning black.
pub fn flatten_to_rgb(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = pixel[3] as u32;
        let blend =
            |channel: u8| -> u8 { ((channel as u32 * alpha + 255 * (255 - alpha)) / 255) as u8 };
        rgb.put_pixel(
            x,
            y,
            Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]),
        );
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ColorType;
    use std::path::PathBuf;

    /// The EXIF orientation matrix, transcribed from the EXIF 2.32 orientation
    /// table rather than from this decoder — it is the independent oracle. The
    /// source image is the 3x2 `1 2 3 / 4 5 6`; each entry is the orientation
    /// and the rows of the upright result. Rows run top to bottom.
    const SPEC_MATRIX: [(u32, &[&[u8]]); 8] = [
        (1, &[&[1, 2, 3], &[4, 5, 6]]),
        (2, &[&[3, 2, 1], &[6, 5, 4]]),
        (3, &[&[6, 5, 4], &[3, 2, 1]]),
        (4, &[&[4, 5, 6], &[1, 2, 3]]),
        (5, &[&[1, 4], &[2, 5], &[3, 6]]),
        (6, &[&[4, 1], &[5, 2], &[6, 3]]),
        (7, &[&[6, 3], &[5, 2], &[4, 1]]),
        (8, &[&[3, 6], &[2, 5], &[1, 4]]),
    ];

    /// The untransformed 3x2 source, shared by the matrix test and its
    /// pass-through cases.
    const SOURCE_ROWS: &[&[u8]] = &[&[1, 2, 3], &[4, 5, 6]];

    fn rgb8_from_rows(rows: &[&[u8]]) -> DynamicImage {
        let mut img = RgbImage::new(rows[0].len() as u32, rows.len() as u32);
        for (y, row) in rows.iter().enumerate() {
            for (x, &value) in row.iter().enumerate() {
                img.put_pixel(x as u32, y as u32, Rgb([value; 3]));
            }
        }
        DynamicImage::ImageRgb8(img)
    }

    fn rows_of(img: &DynamicImage) -> Vec<Vec<u8>> {
        let rgb = img.to_rgb8();
        (0..rgb.height())
            .map(|y| (0..rgb.width()).map(|x| rgb.get_pixel(x, y)[0]).collect())
            .collect()
    }

    fn expected_rows(rows: &[&[u8]]) -> Vec<Vec<u8>> {
        rows.iter().map(|row| row.to_vec()).collect()
    }

    #[test]
    fn the_eight_exif_orientations_match_the_spec_matrix() {
        let source = rgb8_from_rows(SOURCE_ROWS);

        for (orientation, expected) in SPEC_MATRIX {
            let out = apply_orientation(source.clone(), orientation);
            assert_eq!(
                (out.width(), out.height()),
                (expected[0].len() as u32, expected.len() as u32),
                "orientation {orientation}: dimensions"
            );
            assert_eq!(
                rows_of(&out),
                expected_rows(expected),
                "orientation {orientation}: pixels"
            );
        }

        // 0, 1, and out-of-range values mean "no transform".
        for orientation in [0, 9, 255, u32::MAX] {
            let out = apply_orientation(source.clone(), orientation);
            assert_eq!(
                rows_of(&out),
                expected_rows(SOURCE_ROWS),
                "orientation {orientation}: should pass through unchanged"
            );
        }
    }

    #[test]
    fn orientation_preserves_a_sixteen_bit_image() {
        // Every channel exceeds 255 for every source value, so a collapse to
        // 8 bits changes a sample instead of rounding to something plausible.
        let value_of = |value: u8| {
            let wide = u16::from(value);
            Rgb([wide * 1000, wide * 700, wide * 300])
        };

        let mut source = DynamicImage::new_rgb16(3, 2);
        let buffer = source.as_mut_rgb16().expect("rgb16 buffer");
        for (index, value) in [1u8, 2, 3, 4, 5, 6].into_iter().enumerate() {
            let (x, y) = ((index % 3) as u32, (index / 3) as u32);
            buffer.put_pixel(x, y, value_of(value));
        }

        for (orientation, expected) in SPEC_MATRIX {
            let out = apply_orientation(source.clone(), orientation);
            assert_eq!(
                out.color(),
                ColorType::Rgb16,
                "orientation {orientation}: colour type"
            );
            let buffer = out
                .as_rgb16()
                .expect("orientation {orientation}: rgb16 buffer");
            assert_eq!(
                (buffer.width(), buffer.height()),
                (expected[0].len() as u32, expected.len() as u32),
                "orientation {orientation}: dimensions"
            );
            for (y, row) in expected.iter().enumerate() {
                for (x, &value) in row.iter().enumerate() {
                    assert_eq!(
                        buffer.get_pixel(x as u32, y as u32),
                        &value_of(value),
                        "orientation {orientation}: pixel ({x}, {y})"
                    );
                }
            }
        }
    }

    /// iPhone photos store rotation in the HEIC container (`irot`), not EXIF.
    /// libheif applies it during decode and reports post-rotation dimensions.
    #[test]
    fn applies_heic_container_rotation() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rotated.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");
        assert_eq!(dimensions(&path, kind), Some((120, 160)));

        let image = load(&path, kind).expect("decode rotated heic");
        assert_eq!((image.width(), image.height()), (120, 160));
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// The corpus palette: red, green, blue, white. HEIC is lossy at the block
    /// edges, so corners are compared with the corpus's few units of drift
    /// rather than exact equality.
    const PALETTE_BLUE: [u8; 3] = [32, 64, 224];
    const PALETTE_RED: [u8; 3] = [224, 32, 32];
    const PALETTE_WHITE: [u8; 3] = [240, 240, 240];
    const PALETTE_GREEN: [u8; 3] = [32, 192, 32];
    const CORNER_TOLERANCE: u8 = 8;
    const CORNER_NAMES: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

    /// Compare the four decoded corners (TL, TR, BL, BR) with palette values.
    fn assert_palette_corners(image: &DynamicImage, expected: [[u8; 3]; 4], label: &str) {
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let points = [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
        ];
        for (index, (x, y)) in points.into_iter().enumerate() {
            let pixel = rgba.get_pixel(x, y).0;
            for channel in 0..3 {
                let diff = pixel[channel].abs_diff(expected[index][channel]);
                assert!(
                    diff <= CORNER_TOLERANCE,
                    "{label}: {} corner channel {channel} is {} but the palette records {} (diff {diff} > tolerance {CORNER_TOLERANCE})",
                    CORNER_NAMES[index],
                    pixel[channel],
                    expected[index][channel]
                );
            }
            assert_eq!(
                pixel[3], 255,
                "{label}: {} corner must be opaque",
                CORNER_NAMES[index]
            );
        }
    }

    /// A HEIC that carries only an EXIF orientation tag — no `irot`/`imir` — must
    /// be rotated by that tag: the stored 40x30 layout comes out 30x40 and
    /// upright. Asserting the tag reads 6 proves the fixture exercises the path
    /// and that the applied tag was present, not merely that the geometry
    /// happened to match.
    #[test]
    fn an_exif_only_heic_decodes_upright() {
        let path = fixture("exif-orientation.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");

        assert!(
            !crate::heic::has_container_transform(&path),
            "exif-orientation.heic must stay EXIF-only; a container transform would bypass the tag"
        );
        assert_eq!(
            read_orientation(&path),
            6,
            "exif-orientation.heic must carry EXIF orientation 6"
        );

        let image = load(&path, kind).expect("decode exif-orientation.heic");
        assert_eq!(
            (image.width(), image.height()),
            (30, 40),
            "EXIF 6 must turn the stored 40x30 image upright"
        );
        assert_eq!(image.color(), ColorType::Rgb8, "the fixture is 8-bit");
        assert_palette_corners(
            &image,
            [PALETTE_BLUE, PALETTE_RED, PALETTE_WHITE, PALETTE_GREEN],
            "exif-orientation.heic",
        );
        assert_eq!(
            dimensions(&path, kind),
            Some((30, 40)),
            "the dimension probe must report the upright geometry"
        );
    }

    /// `heif-enc` writes both the container transform and the source EXIF tag,
    /// so a container-wins regression would double-rotate real files. This
    /// fixture carries `irot` 270° ccw, which already produces the 30x40 upright
    /// pixels, *and* EXIF 6; applying the tag would turn that into 40x30. The
    /// tag being present is asserted so the test proves precedence rather than
    /// geometry that happens to match either way.
    #[test]
    fn a_container_rotation_wins_over_exif() {
        let path = fixture("container-exif-rotate.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");

        assert!(
            crate::heic::has_container_transform(&path),
            "container-exif-rotate.heic must carry the container transform that has to win"
        );
        assert_eq!(
            read_orientation(&path),
            6,
            "container-exif-rotate.heic must carry EXIF orientation 6, otherwise applying the tag could not change the result"
        );

        let image = load(&path, kind).expect("decode container-exif-rotate.heic");
        assert_eq!(
            (image.width(), image.height()),
            (30, 40),
            "the container rotation must win: a second EXIF-6 turn would leave this 40x30"
        );
        assert_eq!(image.color(), ColorType::Rgb8, "the fixture is 8-bit");
        assert_palette_corners(
            &image,
            [PALETTE_BLUE, PALETTE_RED, PALETTE_WHITE, PALETTE_GREEN],
            "container-exif-rotate.heic",
        );
    }

    /// The mirror counterpart: `imir` horizontal already flips the stored
    /// 40x30 image, and the file also carries EXIF 2. A second flop would
    /// restore the source red/green/blue/white layout, so the mirrored corners
    /// are asserted explicitly and the tag proves the fixture exercises the
    /// precedence rule.
    #[test]
    fn a_container_mirror_wins_over_exif() {
        let path = fixture("container-exif-mirror.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");

        assert!(
            crate::heic::has_container_transform(&path),
            "container-exif-mirror.heic must carry the container transform that has to win"
        );
        assert_eq!(
            read_orientation(&path),
            2,
            "container-exif-mirror.heic must carry EXIF orientation 2, otherwise a double flip could not happen"
        );

        let image = load(&path, kind).expect("decode container-exif-mirror.heic");
        assert_eq!(
            (image.width(), image.height()),
            (40, 30),
            "a horizontal mirror keeps the stored geometry, so the result must stay 40x30"
        );
        assert_eq!(image.color(), ColorType::Rgb8, "the fixture is 8-bit");
        assert_palette_corners(
            &image,
            [PALETTE_GREEN, PALETTE_RED, PALETTE_WHITE, PALETTE_BLUE],
            "container-exif-mirror.heic (a double flip would restore red/green/blue/white)",
        );
    }

    /// C6: the primary relies on EXIF Orientation 6 while the 14x20 thumbnail
    /// carries the container `irot` 270°. Only the primary's geometry matters,
    /// so the detector must answer false and the tag must be applied. A
    /// primary-bound answer that still looked at `ipco` as a whole would decode
    /// the stored 40x30 and fail here.
    #[test]
    fn an_auxiliary_item_transform_does_not_suppress_exif_rotation() {
        let path = fixture("aux-transform-exif.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");

        assert!(
            !crate::heic::has_container_transform(&path),
            "aux-transform-exif.heic must not claim a primary-item transform"
        );
        assert_eq!(
            read_orientation(&path),
            6,
            "aux-transform-exif.heic must carry EXIF orientation 6"
        );

        let image = load(&path, kind).expect("decode aux-transform-exif.heic");
        assert_eq!(
            (image.width(), image.height()),
            (30, 40),
            "the primary's EXIF 6 must turn the stored 40x30 image upright"
        );
        assert_eq!(image.color(), ColorType::Rgb8, "the fixture is 8-bit");
        assert_palette_corners(
            &image,
            [PALETTE_BLUE, PALETTE_RED, PALETTE_WHITE, PALETTE_GREEN],
            "aux-transform-exif.heic",
        );
        assert_eq!(
            dimensions(&path, kind),
            Some((30, 40)),
            "the dimension probe must report the upright geometry"
        );
    }

    /// C6: an `irot` counter is an identity transform when its angle is 0. The
    /// primary carries one (and the thumbnail inherits it), alongside EXIF 6,
    /// so treating the property as a rotation would leave the image 40x30.
    #[test]
    fn an_identity_container_rotation_does_not_suppress_exif_rotation() {
        let path = fixture("identity-irot-exif.heic");
        let kind = InputKind::from_path(&path).expect("heic fixture");

        assert!(
            !crate::heic::has_container_transform(&path),
            "identity-irot-exif.heic carries an angle-0 irot, not a rotation"
        );
        assert_eq!(
            read_orientation(&path),
            6,
            "identity-irot-exif.heic must carry EXIF orientation 6"
        );

        let image = load(&path, kind).expect("decode identity-irot-exif.heic");
        assert_eq!(
            (image.width(), image.height()),
            (30, 40),
            "an identity irot must not suppress the primary's EXIF 6"
        );
        assert_eq!(image.color(), ColorType::Rgb8, "the fixture is 8-bit");
        assert_palette_corners(
            &image,
            [PALETTE_BLUE, PALETTE_RED, PALETTE_WHITE, PALETTE_GREEN],
            "identity-irot-exif.heic",
        );
        assert_eq!(
            dimensions(&path, kind),
            Some((30, 40)),
            "the dimension probe must report the upright geometry"
        );
    }

    /// A rotated 10-bit HEIC must keep the widened colour type. The corners are
    /// compared after the same 16-to-8-bit down-convert the palette helper uses
    /// everywhere, within the corpus tolerance, so the test proves the rotated
    /// geometry without pretending 10-bit samples are exact palette bytes.
    #[test]
    fn a_ten_bit_container_rotation_stays_sixteen_bit() {
        let rotated_path = fixture("deep10-rotated.heic");
        let rotated_kind = InputKind::from_path(&rotated_path).expect("heic fixture");
        assert!(
            crate::heic::has_container_transform(&rotated_path),
            "deep10-rotated.heic must carry the container transform that rotates it"
        );

        let rotated = load(&rotated_path, rotated_kind).expect("decode deep10-rotated.heic");
        assert_eq!(
            (rotated.width(), rotated.height()),
            (30, 40),
            "the container rotation must turn the stored 40x30 image upright"
        );
        assert_eq!(
            rotated.color(),
            ColorType::Rgb16,
            "rotating a 10-bit HEIC must not narrow it to 8 bits"
        );
        assert_palette_corners(
            &rotated,
            [PALETTE_BLUE, PALETTE_RED, PALETTE_WHITE, PALETTE_GREEN],
            "deep10-rotated.heic",
        );

        let source_path = fixture("deep10.heic");
        let source_kind = InputKind::from_path(&source_path).expect("heic fixture");
        let source = load(&source_path, source_kind).expect("decode deep10.heic");
        assert_eq!(
            (source.width(), source.height()),
            (40, 30),
            "the unrotated 10-bit fixture must keep its stored geometry"
        );
        assert_eq!(
            source.color(),
            ColorType::Rgb16,
            "the unrotated 10-bit fixture must keep its colour type"
        );
        assert_palette_corners(
            &source,
            [PALETTE_RED, PALETTE_GREEN, PALETTE_BLUE, PALETTE_WHITE],
            "deep10.heic",
        );
    }

    /// `decode::dimensions` is what the scan list shows before any conversion.
    /// For every HEIC in the corpus it must equal the dimensions a conversion
    /// will produce, including the EXIF-only file and the container transforms.
    #[test]
    fn heic_dimension_probe_matches_the_upright_decode() {
        for name in [
            "photo.heic",
            "rotated.heic",
            "deep12.heic",
            "burst.heic",
            "deep10.heic",
            "deep10-rotated.heic",
            "exif-orientation.heic",
            "container-exif-rotate.heic",
            "container-exif-mirror.heic",
            "aux-transform-exif.heic",
            "identity-irot-exif.heic",
        ] {
            let path = fixture(name);
            let kind = InputKind::from_path(&path)
                .unwrap_or_else(|| panic!("{name}: unsupported input kind"));
            let image = load(&path, kind)
                .unwrap_or_else(|err| panic!("{name}: decode::load failed: {err}"));
            let loaded = (image.width(), image.height());
            assert_eq!(
                dimensions(&path, kind),
                Some(loaded),
                "{name}: decode::dimensions disagrees with the decoded image"
            );
        }
    }
}
