import type {
  EstimateResult,
  FileItem,
  ItemEstimate,
  KeyedEstimate,
  OutputFormat,
  Quality,
  Settings,
} from "./types";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function formatBytes(bytes: number, digits = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const decimals = unit === 0 ? 0 : value >= 100 ? 0 : digits;
  return `${value.toFixed(decimals)} ${UNITS[unit]}`;
}

/** Mirrors `estimate::target_pixels` on the Rust side. */
export function targetPixels(
  width: number,
  height: number,
  maxDimension: number | null,
): number {
  if (!maxDimension) return width * height;
  const longest = Math.max(width, height);
  if (longest <= maxDimension) return width * height;
  const scale = maxDimension / longest;
  return Math.max(1, Math.round(width * scale)) * Math.max(1, Math.round(height * scale));
}

/**
 * Indexes the estimator's per-item predictions by path so a row can look up its
 * own bytes instead of re-deriving one from the batch average.
 *
 * Built in a single pass. A repeated path keeps the last entry, the same way a
 * `Map` insertion does: the later row is the one the total counted last.
 */
export function estimateIndex(items: ItemEstimate[]): Map<string, number> {
  const index = new Map<string, number>();
  for (const item of items) index.set(item.path, item.estimatedBytes);
  return index;
}

/**
 * The key an estimate is computed for: the queue's identity (path, dimensions,
 * input bytes) plus the three settings that change output size. The output
 * folder and the overwrite flag do not move the estimate, so they stay out.
 *
 * A string, so React's dependency check compares the value rather than the
 * identity of the file array or the settings object.
 */
export function estimateKey(
  files: readonly Pick<FileItem, "path" | "width" | "height" | "bytes">[],
  settings: Pick<Settings, "format" | "quality" | "maxDimension">,
): string {
  return JSON.stringify({
    files: files.map((file) => [file.path, file.width, file.height, file.bytes]),
    format: settings.format,
    quality: settings.quality,
    maxDimension: settings.maxDimension,
  });
}

/**
 * The estimate to render for `key`, or `null` when the stored result belongs to
 * another input set. A total computed for different settings is never shown as
 * current: the card falls back to its loading state until a result for this key
 * arrives.
 */
export function estimateFor(key: string, stored: KeyedEstimate | null): EstimateResult | null {
  if (!stored || stored.key !== key) return null;
  return stored.result;
}

/**
 * Bind a finished estimate job to the key it was requested for, unless a newer
 * request (or Clear all) has superseded it. `latest` is the sequence last
 * issued; only the newest job may store its result, so a job that was already
 * encoding when the queue emptied cannot repopulate the card.
 */
export function settleEstimate(
  key: string,
  result: EstimateResult,
  sequence: number,
  latest: number,
): KeyedEstimate | null {
  if (sequence !== latest) return null;
  return { key, result };
}

export const FORMAT_INFO: Record<
  OutputFormat,
  { label: string; extension: string; hint: string; metadata: string }
> = {
  png: {
    label: "PNG",
    extension: "png",
    hint: "Lossless and universal. Biggest files.",
    metadata: "Keeps the capture date and colour profile. Location is removed.",
  },
  jpeg: {
    label: "JPEG",
    extension: "jpg",
    hint: "Opens everywhere. Small files.",
    metadata: "Keeps the capture date and colour profile. Location is removed.",
  },
  heic: {
    label: "HEIC",
    extension: "heic",
    hint: "Tiny files. Apple devices and modern browsers.",
    metadata: "HEIC output keeps neither the capture date nor the colour profile.",
  },
};

export const QUALITY_INFO: Record<
  Quality,
  { label: string; hint: string; long: string }
> = {
  smallest: {
    label: "Smallest",
    hint: "Tiny files",
    long: "Softens fine detail. Fine for screenshots and quick sharing.",
  },
  balanced: {
    label: "Balanced",
    hint: "For sharing",
    long: "The sweet spot for most photos.",
  },
  high: {
    label: "High",
    hint: "Near-original",
    long: "Hard to tell apart from the original at normal size.",
  },
  maximum: {
    label: "Maximum",
    hint: "Archive",
    long: "Chases the last bit of detail. Bigger files, slower encode.",
  },
};

export function middleTruncate(value: string, max = 38): string {
  if (value.length <= max) return value;
  const head = Math.ceil((max - 1) / 2);
  const tail = Math.floor((max - 1) / 2);
  return `${value.slice(0, head)}…${value.slice(value.length - tail)}`;
}

export function dirName(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index > 0 ? path.slice(0, index) : path;
}
