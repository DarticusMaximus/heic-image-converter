import { describe, expect, it } from "vitest";

import {
  LABELS,
  explainFailure,
  shouldAutoExpire,
  skipReasonFragment,
  summarizeFailures,
  toNotice,
} from "./errors";
import type { FailureContext, FailureKind } from "./errors";

const TECHNICAL_PREFIXES = [
  "could not",
  "cannot",
  "HEIC",
  "PNG",
  "JPEG",
  "internal",
  "invalid",
  "refusing",
  "unsupported",
];

describe("explainFailure", () => {
  it("a_damaged_heic_gets_a_plain_message_and_a_next_step", () => {
    const raw = "HEIC decode failed: bad header";

    expect(explainFailure(raw)).toEqual({
      kind: "damaged",
      message: "This file is damaged or isn't a valid image.",
      advice: "Open it to check it, or remove it from the list.",
      detail: raw,
    });
  });

  it("a_heic_encoder_failure_points_at_jpeg_or_png", () => {
    const raw = "HEIC encode failed: encoder unavailable";

    expect(explainFailure(raw)).toEqual({
      kind: "heic-encode",
      message: "This computer couldn't create a HEIC file.",
      advice: "Choose JPEG or PNG as the output format.",
      detail: raw,
    });
  });

  it("an_existing_output_name_points_at_overwrite", () => {
    const raw = "could not write file: /out/photo.jpg already exists";

    expect(explainFailure(raw)).toEqual({
      kind: "exists",
      message: "A file with this name already exists, so nothing was replaced.",
      advice: "Turn on Overwrite existing files, or choose another output folder.",
      detail: raw,
    });
  });

  it("a_failed_write_points_at_the_folder_and_disk_space", () => {
    const raw = "could not write file: no space left on device";

    expect(explainFailure(raw)).toEqual({
      kind: "save-failed",
      message: "The converted file couldn't be saved.",
      advice: "Check that you can write to the output folder and that the disk has space.",
      detail: raw,
    });
  });

  it("a_leftover_temp_file_is_reported_as_saved", () => {
    const raw =
      "could not write file: /out/photo.jpg was published but its temp file remains";

    expect(explainFailure(raw)).toEqual({
      kind: "leftover-temp",
      message: "The converted file was saved, but a temporary copy couldn't be removed.",
      advice: "Check the output folder; you can delete the leftover file.",
      detail: raw,
    });
  });

  it("an_output_folder_failure_says_which_setting_to_change", () => {
    const raw = "could not create output folder: /read-only/out";

    expect(explainFailure(raw)).toEqual({
      kind: "output-folder",
      message: "The output folder couldn't be created or used.",
      advice: "Choose another output folder, or check that you can write there.",
      detail: raw,
    });
  });

  it("a_source_guard_failure_points_at_another_folder", () => {
    const raw = "refusing to overwrite the source image";

    expect(explainFailure(raw)).toEqual({
      kind: "source-guard",
      message: "The output would have replaced one of your original photos, so it was skipped.",
      advice: "Choose a different output folder.",
      detail: raw,
    });
  });

  it("an_encode_failure_suggests_another_format_or_a_resize", () => {
    const raw = "PNG encode failed: out of memory";

    expect(explainFailure(raw)).toEqual({
      kind: "encode-failed",
      message: "This image couldn't be converted to the chosen format.",
      advice: "Try a different output format, or resize it first.",
      detail: raw,
    });
  });

  it("an_unreadable_file_says_to_check_that_it_exists", () => {
    const raw = "could not open file: /photos/denied.png";

    expect(explainFailure(raw)).toEqual({
      kind: "unreadable",
      message: "This file or folder couldn't be opened.",
      advice: "Check that it still exists and that you can read it.",
      detail: raw,
    });
  });

  it("a_crashed_file_suggests_retrying_that_file", () => {
    const internal = "internal error while converting this file";
    const panicked = "the HEIC worker crashed while processing this file";

    expect(explainFailure(internal)).toEqual({
      kind: "crashed",
      message: "Something unexpected went wrong while converting this file.",
      advice: "Try it again; if it keeps failing, remove it from the list.",
      detail: internal,
    });
    expect(explainFailure(panicked).kind).toBe("crashed");
  });

  it("a_running_conversion_and_an_empty_batch_have_actionable_copy", () => {
    expect(explainFailure("a conversion is already running")).toEqual({
      kind: "busy",
      message: "A conversion is already running.",
      advice: "Wait for it to finish, then try again.",
      detail: null,
    });

    expect(explainFailure("nothing to convert")).toEqual({
      kind: "nothing-to-convert",
      message: "There are no images to convert.",
      advice: "Add at least one image first.",
      detail: null,
    });
  });

  it("dialog_and_reveal_failures_use_their_own_context", () => {
    const backendLooking = "could not write file: /out/photo.jpg already exists";

    const contexts: Array<{ context: FailureContext; kind: FailureKind }> = [
      { context: "picker", kind: "picker" },
      { context: "reveal", kind: "reveal" },
      { context: "scan", kind: "add-failed" },
    ];

    for (const item of contexts) {
      const explained = explainFailure(backendLooking, item.context);
      expect(explained.kind).toBe(item.kind);
      expect(explained.detail).toBe(backendLooking);
      expect(explained.message).not.toBe("A file with this name already exists, so nothing was replaced.");
    }

    // A conversion context does not override a recognised backend pattern.
    expect(explainFailure(backendLooking, "conversion").kind).toBe("exists");
  });

  it("an_unrecognised_message_falls_back_to_generic_copy", () => {
    const raw = "quantum flux capacitor inverted";

    expect(explainFailure(raw)).toEqual({
      kind: "unknown",
      message: "Something went wrong.",
      advice: "Try again; if it keeps happening, show the details to IT.",
      detail: raw,
    });
  });

  it("every_kind_pins_its_exact_copy_and_no_technical_prefix_is_primary", () => {
    const expected: Record<FailureKind, { message: string; advice: string }> = {
      damaged: {
        message: "This file is damaged or isn't a valid image.",
        advice: "Open it to check it, or remove it from the list.",
      },
      unsupported: {
        message: "This file type isn't supported.",
        advice: "Use HEIC, JPEG, PNG, WebP, TIFF, BMP, or GIF.",
      },
      unreadable: {
        message: "This file or folder couldn't be opened.",
        advice: "Check that it still exists and that you can read it.",
      },
      "item-kind": {
        message: "This item isn't an image or a folder.",
        advice: "Add images or folders instead.",
      },
      exists: {
        message: "A file with this name already exists, so nothing was replaced.",
        advice: "Turn on Overwrite existing files, or choose another output folder.",
      },
      "leftover-temp": {
        message: "The converted file was saved, but a temporary copy couldn't be removed.",
        advice: "Check the output folder; you can delete the leftover file.",
      },
      "save-failed": {
        message: "The converted file couldn't be saved.",
        advice: "Check that you can write to the output folder and that the disk has space.",
      },
      "encode-failed": {
        message: "This image couldn't be converted to the chosen format.",
        advice: "Try a different output format, or resize it first.",
      },
      "output-folder": {
        message: "The output folder couldn't be created or used.",
        advice: "Choose another output folder, or check that you can write there.",
      },
      "source-guard": {
        message: "The output would have replaced one of your original photos, so it was skipped.",
        advice: "Choose a different output folder.",
      },
      "no-name": {
        message: "No free file name was available for this image.",
        advice: "Rename or delete the existing copies, or choose another output folder.",
      },
      "heic-encode": {
        message: "This computer couldn't create a HEIC file.",
        advice: "Choose JPEG or PNG as the output format.",
      },
      crashed: {
        message: "Something unexpected went wrong while converting this file.",
        advice: "Try it again; if it keeps failing, remove it from the list.",
      },
      busy: {
        message: "A conversion is already running.",
        advice: "Wait for it to finish, then try again.",
      },
      picker: {
        message: "The file chooser couldn't open.",
        advice: "Try again, or drag the files onto the window.",
      },
      reveal: {
        message: "The folder couldn't be opened.",
        advice: "Open it yourself from your file manager.",
      },
      "add-failed": {
        message: "The files couldn't be added.",
        advice: "Try again, or drag fewer files onto the window.",
      },
      estimate: {
        message: "The size estimate isn't available.",
        advice: "You can still convert.",
      },
      "nothing-to-convert": {
        message: "There are no images to convert.",
        advice: "Add at least one image first.",
      },
      unknown: {
        message: "Something went wrong.",
        advice: "Try again; if it keeps happening, show the details to IT.",
      },
    };

    const allKinds = Object.keys(expected) as FailureKind[];

    const cases: Array<{
      kind: FailureKind;
      raw: unknown;
      context?: FailureContext;
      detail: string | null;
    }> = [
      { kind: "damaged", raw: "HEIC decode failed: bad header", detail: "HEIC decode failed: bad header" },
      { kind: "damaged", raw: "could not decode image: bad data", detail: "could not decode image: bad data" },
      { kind: "unsupported", raw: "unsupported format", detail: "unsupported format" },
      { kind: "unsupported", raw: "not a supported image format", detail: "not a supported image format" },
      { kind: "unreadable", raw: "could not open file: /x.png", detail: "could not open file: /x.png" },
      { kind: "unreadable", raw: "cannot open: /x.png", detail: "cannot open: /x.png" },
      { kind: "item-kind", raw: "not a file or folder", detail: "not a file or folder" },
      { kind: "exists", raw: "could not write file: /x.jpg already exists", detail: "could not write file: /x.jpg already exists" },
      {
        kind: "leftover-temp",
        raw: "could not write file: /x.jpg was published but its temp file remains",
        detail: "could not write file: /x.jpg was published but its temp file remains",
      },
      { kind: "save-failed", raw: "could not write file: disk full", detail: "could not write file: disk full" },
      {
        kind: "encode-failed",
        raw: "could not attach image metadata: exif",
        detail: "could not attach image metadata: exif",
      },
      { kind: "encode-failed", raw: "JPEG encode failed: oom", detail: "JPEG encode failed: oom" },
      {
        kind: "output-folder",
        raw: "could not create output folder: /out",
        detail: "could not create output folder: /out",
      },
      {
        kind: "output-folder",
        raw: "invalid output path: /out",
        detail: "invalid output path: /out",
      },
      { kind: "source-guard", raw: "refusing to overwrite the source image", detail: "refusing to overwrite the source image" },
      { kind: "no-name", raw: "could not find a free output name", detail: "could not find a free output name" },
      { kind: "heic-encode", raw: "HEIC encode failed: x", detail: "HEIC encode failed: x" },
      { kind: "crashed", raw: "internal error while converting this file", detail: "internal error while converting this file" },
      {
        kind: "crashed",
        raw: "the HEIC worker crashed while processing this file",
        detail: "the HEIC worker crashed while processing this file",
      },
      { kind: "busy", raw: "a conversion is already running", detail: null },
      { kind: "picker", raw: "could not open file: /x.png", context: "picker", detail: "could not open file: /x.png" },
      { kind: "reveal", raw: "could not open file: /x.png", context: "reveal", detail: "could not open file: /x.png" },
      { kind: "add-failed", raw: "could not open file: /x.png", context: "scan", detail: "could not open file: /x.png" },
      { kind: "estimate", raw: "could not estimate output size", detail: null },
      { kind: "estimate", raw: "could not read image dimensions", detail: null },
      { kind: "estimate", raw: "could not read any of the selected images", detail: null },
      { kind: "nothing-to-convert", raw: "nothing to convert", detail: null },
      { kind: "unknown", raw: "totally unknown", detail: "totally unknown" },
      { kind: "unknown", raw: undefined, detail: null },
      { kind: "unknown", raw: 42, detail: "42" },
      { kind: "unknown", raw: "", detail: null },
    ];

    const seen = new Set<FailureKind>();

    for (const item of cases) {
      const explained = explainFailure(item.raw, item.context);
      seen.add(item.kind);

      expect(explained.kind).toBe(item.kind);
      expect(explained.message).toBe(expected[item.kind].message);
      expect(explained.advice).toBe(expected[item.kind].advice);
      expect(explained.detail).toBe(item.detail);

      for (const prefix of TECHNICAL_PREFIXES) {
        expect(explained.message.startsWith(prefix)).toBe(false);
      }
    }

    expect([...seen].sort()).toEqual([...allKinds].sort());
  });

  it("the_technical_detail_is_preserved_and_empty_detail_is_null", () => {
    const padded = "   could not open file: /photos/denied.png   ";

    const explained = explainFailure(padded);
    expect(explained.kind).toBe("unreadable");
    expect(explained.detail).toBe("could not open file: /photos/denied.png");

    expect(explainFailure("").detail).toBe(null);
    expect(explainFailure("   ").detail).toBe(null);
    expect(explainFailure("\n\t  ").detail).toBe(null);

    // These kinds never expose raw text even when it is present.
    expect(explainFailure("a conversion is already running").detail).toBe(null);
    expect(explainFailure("nothing to convert").detail).toBe(null);
    expect(explainFailure("could not estimate output size").detail).toBe(null);
  });
});

describe("toNotice", () => {
  it("to_notice_builds_an_error_notice_with_advice_and_detail", () => {
    const raw = "could not write file: /out/photo.jpg already exists";

    expect(toNotice(raw)).toEqual({
      kind: "error",
      text: "A file with this name already exists, so nothing was replaced.",
      advice: "Turn on Overwrite existing files, or choose another output folder.",
      detail: raw,
    });

    // A kind that never shows raw text leaves detail undefined, not null.
    expect(toNotice("a conversion is already running")).toEqual({
      kind: "error",
      text: "A conversion is already running.",
      advice: "Wait for it to finish, then try again.",
      detail: undefined,
    });
  });
});

describe("skipReasonFragment", () => {
  it("skip_reasons_become_a_friendly_fragment", () => {
    expect(skipReasonFragment("cannot open: /photos/denied.png")).toBe(
      "this item couldn't be opened",
    );
    expect(skipReasonFragment("not a supported image format")).toBe(
      "this file type isn't supported",
    );
    expect(skipReasonFragment("not a file or folder")).toBe("this item isn't an image or a folder");
    expect(skipReasonFragment("something else entirely")).toBe("this item couldn't be added");
    expect(skipReasonFragment("")).toBe("this item couldn't be added");
  });
});

describe("summarizeFailures", () => {
  it("the_failure_summary_counts_each_cause", () => {
    const summary = summarizeFailures([
      "could not write file: /out/a.jpg already exists",
      "could not write file: /out/b.jpg already exists",
      "HEIC decode failed: bad header",
    ]);

    expect(summary).toEqual({
      message: "3 images could not be converted (already existing: 2 · damaged or unreadable: 1).",
      advice: "Turn on Overwrite existing files, or choose another output folder.",
    });
  });

  it("the_failure_summary_uses_the_largest_cause_for_its_advice", () => {
    const summary = summarizeFailures([
      "HEIC decode failed: bad header",
      "HEIC decode failed: bad header again",
      "could not write file: /out/photo.jpg already exists",
    ]);

    expect(summary?.advice).toBe("Open it to check it, or remove it from the list.");
  });

  it("a_count_tie_follows_the_kind_order", () => {
    const summary = summarizeFailures([
      "could not write file: /out/photo.jpg already exists",
      "HEIC decode failed: bad header",
    ]);

    expect(summary).toEqual({
      message: "2 images could not be converted (damaged or unreadable: 1 · already existing: 1).",
      advice: "Open it to check it, or remove it from the list.",
    });
  });

  it("a_single_failure_reuses_its_own_explanation", () => {
    const explained = explainFailure("could not write file: /out/photo.jpg already exists");

    expect(summarizeFailures([null, "could not write file: /out/photo.jpg already exists"])).toEqual({
      message: explained.message,
      advice: explained.advice,
    });
  });

  it("the_failure_summary_is_null_without_failures", () => {
    expect(summarizeFailures([])).toBe(null);
    expect(summarizeFailures([null])).toBe(null);
    expect(summarizeFailures([null, null])).toBe(null);
  });
});

/**
 * The exact noun printed for each cause. Pinned here so a reworded, removed,
 * or mis-assigned label fails instead of shipping. `summarizeFailures` always
 * classifies in the conversion context, so `picker`, `reveal`, and `add-failed`
 * can never appear in a conversion summary — their rows are still pinned by the
 * table equality below (they belong to the notice paths).
 */
const SUMMARY_LABELS: Record<FailureKind, string> = {
  damaged: "damaged or unreadable",
  unsupported: "unsupported file type",
  unreadable: "couldn't be opened",
  "item-kind": "not an image or folder",
  exists: "already existing",
  "leftover-temp": "leftover temporary file",
  "save-failed": "couldn't be saved",
  "encode-failed": "couldn't be encoded",
  "output-folder": "couldn't use the output folder",
  "source-guard": "would have replaced an original",
  "no-name": "no free file name",
  "heic-encode": "couldn't be made into HEIC",
  crashed: "stopped unexpectedly",
  busy: "conversion already running",
  picker: "file chooser failed",
  reveal: "folder open failed",
  "add-failed": "couldn't be added",
  estimate: "couldn't be estimated",
  "nothing-to-convert": "nothing to convert",
  unknown: "unknown failure",
};

/** One backend string per kind that a conversion summary can classify. */
const CONVERSION_FAILURES: ReadonlyArray<{ kind: FailureKind; raw: string }> = [
  { kind: "damaged", raw: "HEIC decode failed: bad header" },
  { kind: "unsupported", raw: "unsupported format" },
  { kind: "unreadable", raw: "could not open file: /photos/a.png" },
  { kind: "item-kind", raw: "not a file or folder" },
  { kind: "exists", raw: "could not write file: /out/a.jpg already exists" },
  {
    kind: "leftover-temp",
    raw: "could not write file: /out/a.jpg was published but its temp file remains",
  },
  { kind: "save-failed", raw: "could not write file: disk full" },
  { kind: "encode-failed", raw: "PNG encode failed: out of memory" },
  { kind: "output-folder", raw: "could not create output folder: /out" },
  { kind: "source-guard", raw: "refusing to overwrite the source image" },
  { kind: "no-name", raw: "could not find a free output name" },
  { kind: "heic-encode", raw: "HEIC encode failed: encoder unavailable" },
  { kind: "crashed", raw: "internal error while converting this file" },
  { kind: "busy", raw: "a conversion is already running" },
  { kind: "estimate", raw: "could not estimate output size" },
  { kind: "nothing-to-convert", raw: "nothing to convert" },
  { kind: "unknown", raw: "quantum flux capacitor inverted" },
];

describe("summarizeFailures labels", () => {
  it("every_failure_kind_pins_its_exact_summary_label", () => {
    // All twenty kinds, with no extra or missing row.
    expect(Object.keys(SUMMARY_LABELS)).toHaveLength(20);
    expect(LABELS).toEqual(SUMMARY_LABELS);
  });

  it("every_summarizable_kind_prints_its_exact_label", () => {
    for (const { kind, raw } of CONVERSION_FAILURES) {
      // Guard the representative itself: the raw text really classifies as
      // this kind before the summary is trusted to print this kind's label.
      expect(explainFailure(raw, "conversion").kind).toBe(kind);

      expect(summarizeFailures([raw, raw])).toEqual({
        message: `2 images could not be converted (${SUMMARY_LABELS[kind]}: 2).`,
        advice: expect.any(String),
      });
    }
  });

  it("a_mixed_summary_pins_label_and_order_composition", () => {
    const summary = summarizeFailures([
      "could not write file: /out/a.jpg already exists",
      "could not write file: /out/b.jpg already exists",
      "could not write file: /out/c.jpg already exists",
      "HEIC decode failed: bad header",
      "HEIC decode failed: bad header again",
      "nothing to convert",
      "quantum flux capacitor inverted",
    ]);

    // Count first; a tie follows KIND_ORDER (nothing-to-convert precedes
    // unknown). Advice comes from the largest cause.
    expect(summary).toEqual({
      message:
        "7 images could not be converted (already existing: 3 · damaged or unreadable: 2 · nothing to convert: 1 · unknown failure: 1).",
      advice: "Turn on Overwrite existing files, or choose another output folder.",
    });
  });
});

describe("shouldAutoExpire", () => {
  it("only_info_and_warning_notices_expire", () => {
    expect(shouldAutoExpire("info")).toBe(true);
    expect(shouldAutoExpire("warn")).toBe(true);
    expect(shouldAutoExpire("error")).toBe(false);
  });
});
