import { loadSettingsFile, saveSettingsFile } from "./api";
import type { OutputFormat, Quality, Settings } from "./types";

export const DEFAULT_SETTINGS: Settings = {
  format: "jpeg",
  quality: "high",
  maxDimension: null,
  outputDir: null,
  overwrite: false,
};

export const LEGACY_SETTINGS_KEY = "heic-converter.settings.v1";

const FORMATS: readonly OutputFormat[] = ["png", "jpeg", "heic"];
const QUALITIES: readonly Quality[] = ["smallest", "balanced", "high", "maximum"];

/**
 * The longest-edge bounds shared with the Rust conversion contract
 * (`src-tauri/src/formats.rs`: `MIN_MAX_DIMENSION` / `MAX_MAX_DIMENSION`).
 *
 * `maxDimension` crosses the IPC boundary as `Option<u32>`, so 4294967295
 * (`u32::MAX`) is the last value the backend can deserialize. Anything above it
 * fails serde before `ConvertSettings::sanitized()` can clamp it, which would
 * make every `estimate_size`/`convert_files` invoke fail while the bad value is
 * already persisted. The frontend must therefore refuse it here, and the same
 * bound is applied to settings patches in the reducer.
 */
export const MIN_MAX_DIMENSION = 16;
export const MAX_MAX_DIMENSION = 4_294_967_295;

/**
 * Returns `value` when it is an integer the backend contract can carry, or
 * `null` ("keep the original size") for anything outside the range.
 */
export function boundMaxDimension(value: unknown): number | null {
  return typeof value === "number" &&
    Number.isInteger(value) &&
    value >= MIN_MAX_DIMENSION &&
    value <= MAX_MAX_DIMENSION
    ? value
    : null;
}

/**
 * Reads settings from the raw text of the settings file. Every field is
 * validated on its own, so one corrupt value never discards its neighbours.
 * Missing, empty, unparsable, and non-object input yield the defaults.
 */
export function parseSettings(raw: string | null): Settings {
  if (raw === null || raw.trim() === "") return DEFAULT_SETTINGS;

  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return DEFAULT_SETTINGS;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return DEFAULT_SETTINGS;
  }

  const value = parsed as Record<string, unknown>;
  const format = value.format as OutputFormat;
  const quality = value.quality as Quality;
  const maxDimension = value.maxDimension;

  return {
    format: FORMATS.includes(format) ? format : DEFAULT_SETTINGS.format,
    quality: QUALITIES.includes(quality) ? quality : DEFAULT_SETTINGS.quality,
    maxDimension: boundMaxDimension(maxDimension),
    outputDir: typeof value.outputDir === "string" && value.outputDir ? value.outputDir : null,
    overwrite: value.overwrite === true,
  };
}

/**
 * Renders the file exactly as support reads it: pretty-printed, two-space
 * indent, the documented key order, and one trailing newline. The order is
 * rebuilt here so it never depends on how the input object was built.
 */
export function serializeSettings(settings: Settings): string {
  const ordered: Settings = {
    format: settings.format,
    quality: settings.quality,
    maxDimension: settings.maxDimension,
    outputDir: settings.outputDir,
    overwrite: settings.overwrite,
  };
  return JSON.stringify(ordered, null, 2) + "\n";
}

export interface InitialSettings {
  settings: Settings;
  /** The file is missing and must be created. */
  writeFile: boolean;
  /** The legacy key must be consumed. */
  removeLegacy: boolean;
}

/**
 * Decides what a launch starts with, from the two raw texts and nothing else.
 *
 * An existing file always wins, even when it is corrupt: the legacy key is
 * never resurrected once the file exists. The legacy key is only read while
 * the file is missing, and is then migrated into a freshly written file.
 */
export function resolveInitialSettings(
  fileText: string | null,
  legacyText: string | null,
): InitialSettings {
  if (fileText !== null) {
    return { settings: parseSettings(fileText), writeFile: false, removeLegacy: true };
  }
  if (legacyText !== null) {
    return { settings: parseSettings(legacyText), writeFile: true, removeLegacy: true };
  }
  return { settings: DEFAULT_SETTINGS, writeFile: true, removeLegacy: false };
}

export interface SettingsIO {
  load: () => Promise<string | null>;
  save: (contents: string) => Promise<void>;
  readLegacy: () => string | null;
  removeLegacy: () => void;
}

/** The real ports: the Rust file commands plus the legacy webview key. */
export const defaultSettingsIO: SettingsIO = {
  load: () => loadSettingsFile(),
  save: (contents) => saveSettingsFile(contents),
  readLegacy: () => {
    try {
      return localStorage.getItem(LEGACY_SETTINGS_KEY);
    } catch {
      return null;
    }
  },
  removeLegacy: () => {
    try {
      localStorage.removeItem(LEGACY_SETTINGS_KEY);
    } catch {
      /* a key that cannot be removed only retries the one-time import */
    }
  },
};

export interface BootstrapResult {
  settings: Settings;
  /**
   * The settings file could not be read. The defaults are in memory for this
   * session, but nothing was written and the legacy key was left untouched, so
   * the next launch gets another chance at the real profile.
   */
  loadFailed: boolean;
}

/**
 * Produces the settings the first render should use, plus whether the read
 * failed. A read failure leaves the file (and the legacy key) untouched for the
 * next launch; a write failure returns the resolved settings but keeps the
 * legacy key, so the migration is retried. This never rejects.
 */
export async function bootstrapSettings(
  io: SettingsIO = defaultSettingsIO,
): Promise<BootstrapResult> {
  let fileText: string | null;
  try {
    fileText = await io.load();
  } catch {
    return { settings: DEFAULT_SETTINGS, loadFailed: true };
  }

  const initial = resolveInitialSettings(fileText, fileText === null ? io.readLegacy() : null);

  if (initial.writeFile) {
    try {
      await io.save(serializeSettings(initial.settings));
    } catch {
      return { settings: initial.settings, loadFailed: false };
    }
  }

  if (initial.removeLegacy) io.removeLegacy();

  return { settings: initial.settings, loadFailed: false };
}

/**
 * Wraps a write so calls land in call order: each serializes eagerly and chains
 * after the previous write. A failed write resolves instead of rejecting, so it
 * can never block the writes queued behind it.
 */
export function createQueuedSaver(
  write: (contents: string) => Promise<void>,
): (settings: Settings) => Promise<void> {
  let tail: Promise<void> = Promise.resolve();
  return (settings: Settings) => {
    const contents = serializeSettings(settings);
    const next = tail.then(() => write(contents)).catch(() => {});
    tail = next;
    return next;
  };
}

export const saveSettings: (settings: Settings) => Promise<void> = createQueuedSaver(
  defaultSettingsIO.save,
);
