import { beforeEach, describe, expect, it, vi } from "vitest";

import * as api from "./api";
import {
  DEFAULT_SETTINGS,
  LEGACY_SETTINGS_KEY,
  MAX_MAX_DIMENSION,
  MIN_MAX_DIMENSION,
  bootstrapSettings,
  createQueuedSaver,
  defaultSettingsIO,
  parseSettings,
  resolveInitialSettings,
  saveSettings,
  serializeSettings,
} from "./settings";
import type { SettingsIO } from "./settings";
import type { Settings } from "./types";

vi.mock("./api");

describe("settings", () => {
  let stored: string | null = null;

  beforeEach(() => {
    stored = null;
  });

  /** Seeds stored state with raw text, including values the app would never write. */
  function seedRaw(raw: string) {
    stored = raw;
  }

  function seedStored(settings: unknown) {
    stored = JSON.stringify(settings);
  }

  it("returns defaults when nothing is stored", () => {
    expect(parseSettings(stored)).toEqual(DEFAULT_SETTINGS);
  });

  it("returns defaults when the stored value is not JSON", () => {
    seedRaw("{not json");
    expect(parseSettings(stored)).toEqual(DEFAULT_SETTINGS);
  });

  it("returns defaults when the stored value parses to null", () => {
    seedRaw("null");
    expect(parseSettings(stored)).toEqual(DEFAULT_SETTINGS);
  });

  it("replaces an unknown format with the default", () => {
    seedStored({ format: "gif" });
    expect(parseSettings(stored).format).toBe("jpeg");
  });

  it("replaces an unknown quality with the default", () => {
    seedStored({ quality: "ultra" });
    expect(parseSettings(stored).quality).toBe("high");
  });

  it("rejects a maxDimension below the minimum", () => {
    seedStored({ maxDimension: 15 });
    expect(parseSettings(stored).maxDimension).toBe(null);
  });

  it("keeps a maxDimension at or above the minimum", () => {
    seedStored({ maxDimension: 16 });
    expect(parseSettings(stored).maxDimension).toBe(16);
  });

  it("rejects a non-numeric maxDimension", () => {
    seedStored({ maxDimension: "16" });
    expect(parseSettings(stored).maxDimension).toBe(null);
  });

  it("keeps an unset maxDimension unset", () => {
    seedStored({ maxDimension: null });
    expect(parseSettings(stored).maxDimension).toBe(null);
  });

  it("rejects an empty output directory", () => {
    seedStored({ outputDir: "" });
    expect(parseSettings(stored).outputDir).toBe(null);
  });

  it("rejects a non-string output directory", () => {
    seedStored({ outputDir: 42 });
    expect(parseSettings(stored).outputDir).toBe(null);
  });

  it("keeps a valid output directory", () => {
    seedStored({ outputDir: "/tmp/out" });
    expect(parseSettings(stored).outputDir).toBe("/tmp/out");
  });

  it("rejects a string overwrite flag", () => {
    seedStored({ overwrite: "true" });
    expect(parseSettings(stored).overwrite).toBe(false);
  });

  it("keeps a boolean overwrite flag", () => {
    seedStored({ overwrite: true });
    expect(parseSettings(stored).overwrite).toBe(true);
  });

  it("round-trips a fully populated settings object", () => {
    const settings: Settings = {
      format: "heic",
      quality: "maximum",
      maxDimension: 4096,
      outputDir: "/home/user/out",
      overwrite: true,
    };
    expect(parseSettings(serializeSettings(settings))).toEqual(settings);
  });

  it("parse_settings_returns_defaults_for_non_object_json", () => {
    for (const raw of ["true", "42", '"jpeg"', "[]", "[1, 2, 3]", "null"]) {
      expect(parseSettings(raw)).toEqual(DEFAULT_SETTINGS);
    }
  });

  it("parse_settings_keeps_valid_fields_beside_an_invalid_one", () => {
    const parsed = parseSettings(
      JSON.stringify({
        format: "png",
        quality: "ultra",
        maxDimension: 1920,
        outputDir: 42,
        overwrite: "yes",
      }),
    );

    expect(parsed).toEqual({
      format: "png",
      quality: "high",
      maxDimension: 1920,
      outputDir: null,
      overwrite: false,
    });
  });

  it("parse_settings_accepts_a_safe_integer_max_dimension_and_rejects_the_rest", () => {
    expect(parseSettings('{"maxDimension": 16}').maxDimension).toBe(16);
    expect(parseSettings('{"maxDimension": 4096}').maxDimension).toBe(4096);

    for (const value of ["16.5", "NaN", "Infinity", '"16"', "15"]) {
      expect(parseSettings(`{"maxDimension": ${value}}`).maxDimension).toBe(null);
    }
  });

  it("parse_settings_rejects_a_max_dimension_above_the_backend_range", () => {
    // The Rust contract is `Option<u32>` (`formats.rs`): 4294967295 is the last
    // value it can deserialize, and 4294967296 is one past it.
    expect(parseSettings('{"maxDimension": 4294967295}').maxDimension).toBe(4294967295);
    expect(parseSettings('{"maxDimension": 4294967296}').maxDimension).toBe(null);

    for (const value of ["4294967296", "9007199254740991", "1e12"]) {
      expect(parseSettings(`{"maxDimension": ${value}}`).maxDimension).toBe(null);
    }
  });

  it("the_max_dimension_bounds_mirror_the_backend_contract", () => {
    expect(MIN_MAX_DIMENSION).toBe(16);
    expect(MAX_MAX_DIMENSION).toBe(4_294_967_295);
    expect(MAX_MAX_DIMENSION).toBe(2 ** 32 - 1);
  });

  it("parse_settings_ignores_unknown_keys", () => {
    const parsed = parseSettings(
      JSON.stringify({
        format: "png",
        quality: "balanced",
        maxDimension: 1024,
        outputDir: "/tmp/out",
        overwrite: true,
        theme: "dark",
        schemaVersion: 9,
      }),
    );

    expect(parsed).toEqual({
      format: "png",
      quality: "balanced",
      maxDimension: 1024,
      outputDir: "/tmp/out",
      overwrite: true,
    });
    expect(Object.keys(parsed).sort()).toEqual([
      "format",
      "maxDimension",
      "outputDir",
      "overwrite",
      "quality",
    ]);
  });

  it("serialize_settings_matches_the_documented_file_exactly", () => {
    const expected = `{
  "format": "jpeg",
  "quality": "high",
  "maxDimension": null,
  "outputDir": null,
  "overwrite": false
}
`;

    expect(serializeSettings(DEFAULT_SETTINGS)).toBe(expected);
  });

  it("serialize_settings_round_trips_through_parse_settings", () => {
    const settings: Settings = {
      format: "heic",
      quality: "smallest",
      maxDimension: 3200,
      outputDir: "/home/user/out",
      overwrite: true,
    };

    expect(parseSettings(serializeSettings(settings))).toEqual(settings);
  });

  it("the_default_profile_is_jpeg_high_original_size_next_to_the_originals", () => {
    const settings = parseSettings(null);

    expect(settings).toEqual(DEFAULT_SETTINGS);
    expect(settings.format).toBe("jpeg");
    expect(settings.quality).toBe("high");
    expect(settings.maxDimension).toBe(null);
    expect(settings.outputDir).toBe(null);
    expect(settings.overwrite).toBe(false);
    expect(LEGACY_SETTINGS_KEY).toBe("heic-converter.settings.v1");
  });
});

describe("bootstrap and migration", () => {
  interface FakeOptions {
    fileText?: string | null;
    legacyText?: string | null;
    loadError?: boolean;
    saveError?: boolean;
  }

  /**
   * An in-memory `SettingsIO`. No IPC, no browser storage: every effect the
   * bootstrap can have is observable through `saveCalls` and `state`.
   */
  function fakeIO(options: FakeOptions = {}) {
    const { fileText = null, legacyText = null, loadError = false, saveError = false } = options;
    const saveCalls: string[] = [];
    const state: { legacy: string | null; removed: number; reads: number } = {
      legacy: legacyText,
      removed: 0,
      reads: 0,
    };

    const io: SettingsIO = {
      load: async () => {
        if (loadError) throw new Error("the settings file is unreadable");
        return fileText;
      },
      save: async (contents) => {
        if (saveError) throw new Error("the settings file is unwritable");
        saveCalls.push(contents);
      },
      readLegacy: () => {
        state.reads += 1;
        return state.legacy;
      },
      removeLegacy: () => {
        state.removed += 1;
        state.legacy = null;
      },
    };

    return { io, saveCalls, state };
  }

  const MIGRATED: Settings = {
    format: "png",
    quality: "balanced",
    maxDimension: 1024,
    outputDir: "/tmp/out",
    overwrite: true,
  };

  it("an_existing_file_wins_over_the_legacy_key", async () => {
    const fileText = serializeSettings(MIGRATED);
    const legacyText = JSON.stringify({ format: "heic", quality: "smallest" });

    const resolved = resolveInitialSettings(fileText, legacyText);
    expect(resolved).toEqual({ settings: MIGRATED, writeFile: false, removeLegacy: true });

    const { io, saveCalls, state } = fakeIO({ fileText, legacyText });
    expect((await bootstrapSettings(io)).settings).toEqual(MIGRATED);
    expect(saveCalls).toEqual([]);
    expect(state.removed).toBe(1);
    expect(state.legacy).toBe(null);
  });

  it("a_missing_file_migrates_the_legacy_key", async () => {
    const legacyText = JSON.stringify(MIGRATED);

    const resolved = resolveInitialSettings(null, legacyText);
    expect(resolved).toEqual({ settings: MIGRATED, writeFile: true, removeLegacy: true });

    const { io, saveCalls, state } = fakeIO({ legacyText });
    expect((await bootstrapSettings(io)).settings).toEqual(MIGRATED);
    expect(saveCalls).toEqual([serializeSettings(MIGRATED)]);
    expect(state.removed).toBe(1);
    expect(state.legacy).toBe(null);
  });

  it("a_missing_file_without_legacy_settings_writes_the_defaults", async () => {
    const resolved = resolveInitialSettings(null, null);
    expect(resolved).toEqual({
      settings: DEFAULT_SETTINGS,
      writeFile: true,
      removeLegacy: false,
    });

    const { io, saveCalls, state } = fakeIO();
    expect((await bootstrapSettings(io)).settings).toEqual(DEFAULT_SETTINGS);
    expect(saveCalls).toEqual([serializeSettings(DEFAULT_SETTINGS)]);
    expect(state.removed).toBe(0);
    expect(state.reads).toBe(1);
  });

  it("a_corrupt_file_falls_back_without_reading_the_legacy_key", async () => {
    const legacyText = JSON.stringify({ format: "heic", quality: "smallest" });

    expect(resolveInitialSettings("{not json", legacyText)).toEqual({
      settings: DEFAULT_SETTINGS,
      writeFile: false,
      removeLegacy: true,
    });

    const { io, saveCalls, state } = fakeIO({ fileText: "{not json", legacyText });
    expect((await bootstrapSettings(io)).settings).toEqual(DEFAULT_SETTINGS);
    expect(state.reads).toBe(0);
    expect(saveCalls).toEqual([]);
    expect(state.removed).toBe(1);
  });

  it("a_corrupt_legacy_key_still_writes_defaults", async () => {
    const legacyText = "{not json";

    expect(resolveInitialSettings(null, legacyText)).toEqual({
      settings: DEFAULT_SETTINGS,
      writeFile: true,
      removeLegacy: true,
    });

    const { io, saveCalls, state } = fakeIO({ legacyText });
    expect((await bootstrapSettings(io)).settings).toEqual(DEFAULT_SETTINGS);
    expect(saveCalls).toEqual([serializeSettings(DEFAULT_SETTINGS)]);
    expect(state.removed).toBe(1);
    expect(state.legacy).toBe(null);
  });

  it("bootstrap_returns_defaults_when_the_file_cannot_be_read", async () => {
    const legacyText = JSON.stringify(MIGRATED);
    const { io, saveCalls, state } = fakeIO({ loadError: true, legacyText });

    expect(await bootstrapSettings(io)).toEqual({
      settings: DEFAULT_SETTINGS,
      loadFailed: true,
    });
    expect(saveCalls).toEqual([]);
    expect(state.reads).toBe(0);
    expect(state.removed).toBe(0);
    expect(state.legacy).toBe(legacyText);
  });

  it("a_successful_load_is_reported_as_not_failed", async () => {
    const fileText = serializeSettings(MIGRATED);
    const { io } = fakeIO({ fileText });

    expect(await bootstrapSettings(io)).toEqual({ settings: MIGRATED, loadFailed: false });
  });

  it("bootstrap_keeps_the_legacy_key_when_the_migration_write_fails", async () => {
    const legacyText = JSON.stringify(MIGRATED);
    const { io, saveCalls, state } = fakeIO({ legacyText, saveError: true });

    expect((await bootstrapSettings(io)).settings).toEqual(MIGRATED);
    expect(saveCalls).toEqual([]);
    expect(state.removed).toBe(0);
    expect(state.legacy).toBe(legacyText);
  });

  it("bootstrap_removes_the_legacy_key_once_the_file_exists", async () => {
    const fileText = serializeSettings(MIGRATED);
    const legacyText = JSON.stringify({ format: "heic", quality: "smallest" });
    const { io, saveCalls, state } = fakeIO({ fileText, legacyText });

    expect((await bootstrapSettings(io)).settings).toEqual(MIGRATED);
    expect(saveCalls).toEqual([]);
    expect(state.removed).toBe(1);
    expect(state.legacy).toBe(null);
  });

  it("queued_saves_run_in_call_order", async () => {
    const first: Settings = { ...DEFAULT_SETTINGS, format: "png" };
    const second: Settings = { ...DEFAULT_SETTINGS, quality: "maximum" };
    const calls: string[] = [];

    let releaseFirst = () => {};
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    let noteFirstStarted = () => {};
    const firstStarted = new Promise<void>((resolve) => {
      noteFirstStarted = resolve;
    });

    const save = createQueuedSaver(async (contents) => {
      calls.push(contents);
      if (calls.length === 1) {
        noteFirstStarted();
        await firstGate;
      }
    });

    const firstWrite = save(first);
    const secondWrite = save(second);

    await firstStarted;
    expect(calls).toEqual([serializeSettings(first)]);

    releaseFirst();
    await Promise.all([firstWrite, secondWrite]);
    expect(calls).toEqual([serializeSettings(first), serializeSettings(second)]);
  });

  it("a_failed_save_does_not_block_the_next_one", async () => {
    const first: Settings = { ...DEFAULT_SETTINGS, format: "png" };
    const second: Settings = { ...DEFAULT_SETTINGS, quality: "maximum" };
    const calls: string[] = [];

    const save = createQueuedSaver(async (contents) => {
      calls.push(contents);
      if (calls.length === 1) throw new Error("disk full");
    });

    await expect(save(first)).resolves.toBeUndefined();
    await expect(save(second)).resolves.toBeUndefined();
    expect(calls).toEqual([serializeSettings(first), serializeSettings(second)]);
  });
});

describe("settings storage", () => {
  it("stays_silent_when_storage_rejects_writes", async () => {
    vi.mocked(api.saveSettingsFile).mockRejectedValueOnce(new Error("disk full"));

    await expect(saveSettings({ ...DEFAULT_SETTINGS, format: "png" })).resolves.toBeUndefined();
  });

  it("default_settings_io_tolerates_a_throwing_local_storage", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("local storage is unavailable");
    });
    vi.spyOn(Storage.prototype, "removeItem").mockImplementation(() => {
      throw new Error("local storage is unavailable");
    });

    expect(defaultSettingsIO.readLegacy()).toBe(null);
    expect(() => defaultSettingsIO.removeLegacy()).not.toThrow();
  });
});
