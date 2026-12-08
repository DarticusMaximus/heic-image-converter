import type { Notice } from "./types";

export type FailureKind =
  | "damaged"
  | "unsupported"
  | "unreadable"
  | "item-kind"
  | "exists"
  | "leftover-temp"
  | "save-failed"
  | "encode-failed"
  | "output-folder"
  | "source-guard"
  | "no-name"
  | "heic-encode"
  | "crashed"
  | "busy"
  | "picker"
  | "reveal"
  | "add-failed"
  | "estimate"
  | "nothing-to-convert"
  | "unknown";

export type FailureContext = "conversion" | "picker" | "reveal" | "scan";

export interface FailureSummary {
  message: string;
  advice: string;
}

export interface ExplainedFailure {
  kind: FailureKind;
  message: string;
  advice: string;
  detail: string | null;
}

interface FailureCopy {
  message: string;
  advice: string;
}

/** Pinned staff-facing copy. Every message and advice string is tested. */
const COPY: Record<FailureKind, FailureCopy> = {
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

/** Kinds whose raw text is never useful enough to keep as detail. */
const NO_DETAIL: ReadonlySet<FailureKind> = new Set(["busy", "nothing-to-convert", "estimate"]);

/**
 * Classify a trimmed backend string. Context is checked first, so a picker,
 * reveal, or scan failure wins over any pattern the raw text happens to match.
 * A `conversion` context does not override patterns.
 */
function classify(raw: string, context: FailureContext | undefined): FailureKind {
  if (context === "picker") return "picker";
  if (context === "reveal") return "reveal";
  if (context === "scan") return "add-failed";

  if (raw === "a conversion is already running") return "busy";
  if (raw === "nothing to convert") return "nothing-to-convert";

  if (raw.startsWith("HEIC decode failed:")) return "damaged";
  if (raw.startsWith("HEIC encode failed:")) return "heic-encode";
  if (raw.startsWith("the HEIC ") && raw.includes("crashed while processing this file")) {
    return "crashed";
  }
  if (raw === "internal error while converting this file") return "crashed";

  if (raw.startsWith("could not open file:")) return "unreadable";
  if (raw.startsWith("could not read image:") || raw.startsWith("could not decode image:")) {
    return "damaged";
  }
  if (
    raw.startsWith("PNG encode failed:") ||
    raw.startsWith("JPEG encode failed:") ||
    raw.startsWith("could not attach image metadata:")
  ) {
    return "encode-failed";
  }
  if (raw === "unsupported format") return "unsupported";

  if (raw.startsWith("could not create output folder:") || raw.startsWith("invalid output path:")) {
    return "output-folder";
  }
  if (raw.startsWith("could not write file:") && raw.includes("already exists")) {
    return "exists";
  }
  if (
    raw.startsWith("could not write file:") &&
    raw.includes("was published but its temp file remains")
  ) {
    return "leftover-temp";
  }
  if (raw.startsWith("could not write file:")) return "save-failed";

  if (raw === "refusing to overwrite the source image") return "source-guard";
  if (raw === "could not find a free output name") return "no-name";
  if (
    raw.startsWith("could not estimate") ||
    raw === "could not read image dimensions" ||
    raw === "could not read any of the selected images"
  ) {
    return "estimate";
  }

  if (raw.startsWith("cannot open:")) return "unreadable";
  if (raw === "not a supported image format") return "unsupported";
  if (raw === "not a file or folder") return "item-kind";

  return "unknown";
}

/**
 * Translate any backend failure text into plain language, a next step, and the
 * trimmed raw text for a Details disclosure. Pure: no I/O, timers, or Tauri.
 */
export function explainFailure(raw: unknown, context?: FailureContext): ExplainedFailure {
  const text = String(raw ?? "").trim();
  const kind = classify(text, context);
  const copy = COPY[kind];

  return {
    kind,
    message: copy.message,
    advice: copy.advice,
    detail: NO_DETAIL.has(kind) || text.length === 0 ? null : text,
  };
}

/** Declaration order in §1, used only to break count ties deterministically. */
const KIND_ORDER: readonly FailureKind[] = [
  "damaged",
  "unsupported",
  "unreadable",
  "item-kind",
  "exists",
  "leftover-temp",
  "save-failed",
  "encode-failed",
  "output-folder",
  "source-guard",
  "no-name",
  "heic-encode",
  "crashed",
  "busy",
  "picker",
  "reveal",
  "add-failed",
  "estimate",
  "nothing-to-convert",
  "unknown",
];

/**
 * Count-agnostic noun labels for the summary sentence. Exported so tests can
 * pin every entry: `summarizeFailures` always classifies in the conversion
 * context, so the picker/reveal/add-failed rows are reachable only by notice
 * paths, never through a conversion summary.
 */
export const LABELS: Record<FailureKind, string> = {
  exists: "already existing",
  "leftover-temp": "leftover temporary file",
  damaged: "damaged or unreadable",
  unsupported: "unsupported file type",
  unreadable: "couldn't be opened",
  "item-kind": "not an image or folder",
  "save-failed": "couldn't be saved",
  "encode-failed": "couldn't be encoded",
  "output-folder": "couldn't use the output folder",
  "source-guard": "would have replaced an original",
  "no-name": "no free file name",
  "heic-encode": "couldn't be made into HEIC",
  crashed: "stopped unexpectedly",
  estimate: "couldn't be estimated",
  busy: "conversion already running",
  picker: "file chooser failed",
  reveal: "folder open failed",
  "add-failed": "couldn't be added",
  "nothing-to-convert": "nothing to convert",
  unknown: "unknown failure",
};

/**
 * Turn any backend failure into the error notice shape the machine and toast
 * render. `detail` is omitted, not null, when there is no raw text to show.
 */
export function toNotice(raw: unknown, context?: FailureContext): Notice {
  const explained = explainFailure(raw, context);

  return {
    kind: "error",
    text: explained.message,
    advice: explained.advice,
    detail: explained.detail ?? undefined,
  };
}

/** Translate a scan skip reason into a phrase for the "Nothing to add" notice. */
export function skipReasonFragment(reason: string): string {
  if (reason.startsWith("cannot open:")) return "this item couldn't be opened";
  if (reason === "not a supported image format") return "this file type isn't supported";
  if (reason === "not a file or folder") return "this item isn't an image or a folder";
  return "this item couldn't be added";
}

/**
 * Group a partly failed batch by cause. One failure reuses its own explanation;
 * several name each cause count and carry the largest cause's advice.
 */
export function summarizeFailures(errors: readonly (string | null)[]): FailureSummary | null {
  const present = errors.filter((error): error is string => error !== null);
  if (present.length === 0) return null;

  if (present.length === 1) {
    const explained = explainFailure(present[0], "conversion");
    return { message: explained.message, advice: explained.advice };
  }

  const counts = new Map<FailureKind, number>();
  for (const error of present) {
    const kind = explainFailure(error, "conversion").kind;
    counts.set(kind, (counts.get(kind) ?? 0) + 1);
  }

  const groups = [...counts.entries()]
    .map(([kind, count]) => ({ kind, count }))
    .sort(
      (a, b) =>
        b.count - a.count || KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind),
    );

  const parts = groups.map((group) => `${LABELS[group.kind]}: ${group.count}`);

  return {
    message: `${present.length} images could not be converted (${parts.join(" · ")}).`,
    advice: COPY[groups[0].kind].advice,
  };
}

/** Error notices stay until dismissed so their Details stay readable. */
export function shouldAutoExpire(kind: Notice["kind"]): boolean {
  return kind !== "error";
}
