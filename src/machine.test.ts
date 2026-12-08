import { describe, expect, it } from "vitest";

import { estimateKey } from "./format";
import { createInitialState, reduce, type Action, type MachineState } from "./machine";
import { DEFAULT_SETTINGS, MAX_MAX_DIMENSION } from "./settings";
import { toItem } from "./rows";
import type {
  EstimateResult,
  FileItem,
  FileOutcome,
  ScanResult,
  Settings,
  SourceFile,
} from "./types";

const SETTINGS: Settings = { ...DEFAULT_SETTINGS };

function source(name: string, bytes = 1024): SourceFile {
  return {
    id: name,
    path: `/in/${name}`,
    name,
    kind: "jpeg",
    bytes,
    width: 100,
    height: 100,
    root: "/in",
    relative: name,
  };
}

function scan(files: SourceFile[], patch: Partial<ScanResult> = {}): ScanResult {
  return { files, skipped: [], truncated: false, ...patch };
}

function estimate(estimatedTotalBytes = 512): EstimateResult {
  return {
    bytesPerPixel: 0.5,
    estimatedTotalBytes,
    totalPixels: 10_000,
    sampled: 1,
    samples: [
      { name: "a.jpg", inputBytes: 1024, outputBytes: estimatedTotalBytes, width: 100, height: 100 },
    ],
    items: [{ path: "/in/a.jpg", estimatedBytes: estimatedTotalBytes }],
  };
}

function outcome(overrides: Partial<FileOutcome> & { path: string }): FileOutcome {
  return {
    outputPath: null,
    outputBytes: null,
    inputBytes: 1024,
    width: 100,
    height: 100,
    error: null,
    cancelled: false,
    ...overrides,
  };
}

/**
 * Freezes the whole object graph. Under ESM strict mode any attempt to mutate a
 * frozen object throws, so a reducer that touches its input fails loudly.
 */
function deepFreeze<T>(value: T): T {
  if (value && typeof value === "object" && !Object.isFrozen(value)) {
    Object.freeze(value);
    for (const key of Object.keys(value)) {
      deepFreeze((value as Record<string, unknown>)[key]);
    }
  }
  return value;
}

function snapshot(state: MachineState): string {
  return JSON.stringify(state, (_key: string, value: unknown) =>
    value instanceof Set ? [...value] : value,
  );
}

describe("the machine", () => {
  it("a_scan_stays_reading_until_the_last_concurrent_scan_settles", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);

    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addStarted", epoch: 0 });
    expect(state.phase).toBe("reading");
    expect(state.reading).toBe(2);

    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    expect(state.phase).toBe("reading");
    expect(state.reading).toBe(1);

    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([b]) });
    expect(state.phase).toBe("estimating");
    expect(state.reading).toBe(0);
  });

  it("add_succeeded_merges_only_new_paths_and_keeps_existing_row_state", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });

    const doneRow: FileItem = {
      ...state.files[0],
      status: "done",
      result: { path: "/out/a.jpg", bytes: 500, width: 100, height: 100 },
      error: null,
    };
    const base: MachineState = {
      ...state,
      files: [doneRow],
      estimateKey: estimateKey([doneRow], SETTINGS),
      converted: true,
      summary: {
        converted: 1,
        failed: 0,
        cancelled: false,
        outputBytes: 500,
        inputBytes: 1024,
        firstOutput: "/out/a.jpg",
      },
    };

    const started = reduce(base, { type: "addStarted", epoch: 0 });
    const merged = reduce(started, { type: "addSucceeded", epoch: 0, result: scan([a, b]) });

    expect(merged.files).toHaveLength(2);
    expect(merged.files[0]).toEqual(doneRow);
    expect(merged.files[1]).toEqual(toItem(b));
    expect(merged.summary).toBeNull();
    expect(merged.converted).toBe(false);
  });

  it("the_reducer_never_mutates_the_state_it_is_given", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    const files = [toItem(a), toItem(b)];
    const key = estimateKey(files, SETTINGS);
    const actions: Action[] = [
      { type: "addStarted", epoch: 0 },
      { type: "addSucceeded", epoch: 0, result: scan([a, b]) },
      { type: "estimateRequested", requestId: 1, key },
      { type: "estimateSucceeded", requestId: 1, key, result: estimate() },
      { type: "thumbnailRequested", path: "/in/a.jpg" },
      { type: "thumbnailsStarted", paths: ["/in/a.jpg"] },
      { type: "thumbnailLoaded", path: "/in/a.jpg", url: "blob:a" },
      { type: "addStarted", epoch: 0 },
      { type: "addFailed", epoch: 0, notice: { kind: "error", text: "scan exploded" } },
      { type: "rowRemoved", path: "/in/a.jpg" },
      { type: "settingsChanged", patch: { quality: "maximum" } },
      { type: "noticeShown", notice: { kind: "info", text: "hello" } },
      { type: "noticeExpired" },
      { type: "dragEntered" },
      { type: "dragLeft" },
      { type: "conversionStarted", total: 2 },
      {
        type: "conversionProgress",
        event: {
          completed: 1,
          total: 2,
          path: "/in/b.jpg",
          outcome: outcome({ path: "/in/b.jpg", outputPath: "/out/b.jpg", outputBytes: 500 }),
        },
      },
      { type: "cancelRequested" },
      { type: "cancelRejected" },
      {
        type: "conversionFinished",
        outcome: {
          cancelled: false,
          results: [
            outcome({ path: "/in/b.jpg", outputPath: "/out/b.jpg", outputBytes: 500 }),
          ],
        },
      },
      { type: "summaryDismissed" },
      { type: "clearAll" },
    ];

    let state = deepFreeze(createInitialState(SETTINGS));
    for (const action of actions) {
      const before = snapshot(state);
      const next = deepFreeze(reduce(state, action));

      expect(snapshot(state)).toBe(before);
      state = next;
    }
  });

  it("add_failure_leaves_reading_and_shows_an_error_notice", () => {
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    expect(state.phase).toBe("reading");

    const next = reduce(state, {
      type: "addFailed", epoch: 0,
      notice: { kind: "error", text: "scan exploded" },
    });

    expect(next.reading).toBe(0);
    expect(next.phase).toBe("idle");
    expect(next.notice).toEqual({ kind: "error", text: "scan exploded" });
    expect(next.files).toEqual([]);
  });

  it("notices_can_be_shown_and_expired", () => {
    const shown = reduce(createInitialState(SETTINGS), {
      type: "noticeShown",
      notice: { kind: "warn", text: "Watch out." },
    });
    expect(shown.notice).toEqual({ kind: "warn", text: "Watch out." });

    const expired = reduce(shown, { type: "noticeExpired" });
    expect(expired.notice).toBeNull();
  });

  it("dragging_toggles_only_the_overlay", () => {
    const state = reduce(createInitialState(SETTINGS), {
      type: "noticeShown",
      notice: { kind: "info", text: "Ready." },
    });

    const entered = reduce(state, { type: "dragEntered" });
    expect(entered.dragging).toBe(true);
    expect({ ...entered, dragging: false }).toEqual({ ...state, dragging: false });

    const left = reduce(entered, { type: "dragLeft" });
    expect(left.dragging).toBe(false);
    expect({ ...left, dragging: true }).toEqual({ ...entered, dragging: true });
  });

  it("add_succeeded_reports_truncation_and_skipped_files", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");

    const truncated = reduce(reduce(createInitialState(SETTINGS), { type: "addStarted", epoch: 0 }), {
      type: "addSucceeded", epoch: 0,
      result: scan([a], { truncated: true }),
    });
    expect(truncated.notice).toEqual({
      kind: "warn",
      text: "That is a lot of images — only the first 20,000 were added.",
    });

    const nothing = reduce(reduce(createInitialState(SETTINGS), { type: "addStarted", epoch: 0 }), {
      type: "addSucceeded", epoch: 0,
      result: scan([], { skipped: [{ path: "/in/x.png", reason: "unsupported format" }] }),
    });
    expect(nothing.notice).toEqual({ kind: "warn", text: "Nothing to add: unsupported format." });

    const oneSkipped = reduce(reduce(createInitialState(SETTINGS), { type: "addStarted", epoch: 0 }), {
      type: "addSucceeded", epoch: 0,
      result: scan([a], { skipped: [{ path: "/in/x.png", reason: "unsupported format" }] }),
    });
    expect(oneSkipped.notice).toEqual({
      kind: "info",
      text: "1 file was skipped (unsupported or unreadable).",
    });

    const twoSkipped = reduce(reduce(createInitialState(SETTINGS), { type: "addStarted", epoch: 0 }), {
      type: "addSucceeded", epoch: 0,
      result: scan([a, b], {
        skipped: [
          { path: "/in/x.png", reason: "unsupported format" },
          { path: "/in/y.png", reason: "unreadable" },
        ],
      }),
    });
    expect(twoSkipped.notice).toEqual({
      kind: "info",
      text: "2 files were skipped (unsupported or unreadable).",
    });
  });

  it("an_add_moves_reading_to_estimating_to_idle", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    expect(state.phase).toBe("idle");

    state = reduce(state, { type: "addStarted", epoch: 0 });
    expect(state.phase).toBe("reading");

    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    expect(state.phase).toBe("estimating");
    const key = state.estimateKey;

    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    expect(state.estimate).toEqual({ requestId: 1, key, result: null, pending: true });
    expect(state.phase).toBe("estimating");

    const settled = estimate();
    state = reduce(state, {
      type: "estimateSucceeded",
      requestId: 1,
      key,
      result: settled,
    });
    expect(state.phase).toBe("idle");
    expect(state.estimate).toEqual({ requestId: 1, key, result: settled, pending: false });
  });

  it("adding_nothing_keeps_a_settled_estimate", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;
    const settled = estimate();
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    state = reduce(state, { type: "estimateSucceeded", requestId: 1, key, result: settled });
    expect(state.phase).toBe("idle");

    const base: MachineState = {
      ...state,
      converted: true,
      summary: {
        converted: 1,
        failed: 0,
        cancelled: false,
        outputBytes: 512,
        inputBytes: 1024,
        firstOutput: "/out/a.jpg",
      },
    };
    const started = reduce(base, { type: "addStarted", epoch: 0 });
    const after = reduce(started, { type: "addSucceeded", epoch: 0, result: scan([]) });

    expect(after.files).toEqual(base.files);
    expect(after.estimateKey).toBe(key);
    expect(after.estimate).toEqual(base.estimate);
    expect(after.summary).toBeNull();
    expect(after.converted).toBe(false);
    expect(after.phase).toBe("idle");
  });

  it("settings_change_resets_rows_and_supersedes_the_estimate", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;
    const settled = estimate();
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    state = reduce(state, { type: "estimateSucceeded", requestId: 1, key, result: settled });

    const doneRow: FileItem = {
      ...state.files[0],
      status: "done",
      result: { path: "/out/a.jpg", bytes: 512, width: 100, height: 100 },
      error: null,
    };
    const base: MachineState = {
      ...state,
      files: [doneRow],
      estimateKey: estimateKey([doneRow], SETTINGS),
      converted: true,
      summary: {
        converted: 1,
        failed: 0,
        cancelled: false,
        outputBytes: 512,
        inputBytes: 1024,
        firstOutput: "/out/a.jpg",
      },
    };

    const next = reduce(base, { type: "settingsChanged", patch: { quality: "maximum" } });

    expect(next.files).toHaveLength(1);
    expect(next.files[0]).toEqual({ ...doneRow, status: "pending", result: null, error: null });
    expect(next.settings.quality).toBe("maximum");
    expect(next.estimateKey).not.toBe(key);
    expect(next.estimateKey).toBe(estimateKey(next.files, next.settings));
    expect(next.estimate).toEqual(base.estimate);
    expect(next.summary).toBeNull();
    expect(next.converted).toBe(false);
    expect(next.phase).toBe("estimating");
  });

  it("settings_patches_stay_inside_the_backend_max_dimension_range", () => {
    const start = createInitialState(SETTINGS);

    const kept = reduce(start, {
      type: "settingsChanged",
      patch: { maxDimension: MAX_MAX_DIMENSION },
    });
    expect(kept.settings.maxDimension).toBe(MAX_MAX_DIMENSION);
    expect(kept.settings.maxDimension).toBe(4_294_967_295);

    for (const patch of [
      { maxDimension: 4_294_967_296 },
      { maxDimension: Number.MAX_SAFE_INTEGER },
      { maxDimension: 15 },
      { maxDimension: 16.5 },
    ]) {
      expect(reduce(start, { type: "settingsChanged", patch }).settings.maxDimension).toBe(null);
    }
  });

  it("a_stale_estimate_result_is_ignored", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    const second = reduce(state, { type: "estimateRequested", requestId: 2, key });
    expect(second.estimate).toEqual({ requestId: 2, key, result: null, pending: true });

    const stale = reduce(second, {
      type: "estimateSucceeded",
      requestId: 1,
      key,
      result: estimate(),
    });
    expect(stale.estimate).toEqual(second.estimate);
    expect(stale.phase).toBe("estimating");

    const staleFailure = reduce(second, { type: "estimateFailed", requestId: 1 });
    expect(staleFailure.estimate).toEqual(second.estimate);
    expect(staleFailure.phase).toBe("estimating");

    const fresh = estimate();
    const settled = reduce(second, {
      type: "estimateSucceeded",
      requestId: 2,
      key,
      result: fresh,
    });
    expect(settled.estimate).toEqual({ requestId: 2, key, result: fresh, pending: false });
    expect(settled.phase).toBe("idle");
  });

  it("estimate_failure_settles_without_a_result", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    expect(state.phase).toBe("estimating");

    const failed = reduce(state, { type: "estimateFailed", requestId: 1 });

    expect(failed.estimate).toEqual({ requestId: 1, key, result: null, pending: false });
    expect(failed.phase).toBe("idle");
    expect(failed.files).toEqual(state.files);
  });

  it("the_first_thumbnail_request_enqueues_a_path_and_later_requests_are_ignored", () => {
    const initial = createInitialState(SETTINGS);

    const first = reduce(initial, { type: "thumbnailRequested", path: "/in/a.jpg" });
    expect(first.thumbQueue).toEqual(["/in/a.jpg"]);
    expect(first.thumbSeen.has("/in/a.jpg")).toBe(true);
    expect(first.thumbSeen).not.toBe(initial.thumbSeen);
    expect(initial.thumbSeen.has("/in/a.jpg")).toBe(false);

    const again = reduce(first, { type: "thumbnailRequested", path: "/in/a.jpg" });
    expect(again.thumbQueue).toEqual(["/in/a.jpg"]);
    expect(again.thumbInFlight).toEqual([]);
    expect(again.thumbSeen.has("/in/a.jpg")).toBe(true);

    const second = reduce(again, { type: "thumbnailRequested", path: "/in/b.jpg" });
    expect(second.thumbQueue).toEqual(["/in/a.jpg", "/in/b.jpg"]);
    expect(second.thumbSeen.has("/in/b.jpg")).toBe(true);
  });

  it("thumbnails_start_and_load_through_the_queue", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;

    for (const path of ["/in/a.jpg", "/in/b.jpg", "/in/c.jpg"]) {
      state = reduce(state, { type: "thumbnailRequested", path });
    }
    expect(state.thumbQueue).toEqual(["/in/a.jpg", "/in/b.jpg", "/in/c.jpg"]);
    expect(state.estimateKey).toBe(key);

    state = reduce(state, { type: "thumbnailsStarted", paths: ["/in/a.jpg", "/in/b.jpg"] });
    expect(state.thumbQueue).toEqual(["/in/c.jpg"]);
    expect(state.thumbInFlight).toEqual(["/in/a.jpg", "/in/b.jpg"]);
    expect(state.estimateKey).toBe(key);

    // A path that is already in flight is not queued, so starting it again is a no-op.
    const duplicate = reduce(state, { type: "thumbnailsStarted", paths: ["/in/a.jpg"] });
    expect(duplicate.thumbQueue).toEqual(["/in/c.jpg"]);
    expect(duplicate.thumbInFlight).toEqual(["/in/a.jpg", "/in/b.jpg"]);

    state = reduce(duplicate, {
      type: "thumbnailLoaded",
      path: "/in/a.jpg",
      url: "blob:a",
    });
    expect(state.thumbs).toEqual({ "/in/a.jpg": "blob:a" });
    expect(state.thumbInFlight).toEqual(["/in/b.jpg"]);

    state = reduce(state, { type: "thumbnailsStarted", paths: ["/in/c.jpg"] });
    expect(state.thumbQueue).toEqual([]);
    expect(state.thumbInFlight).toEqual(["/in/b.jpg", "/in/c.jpg"]);

    state = reduce(state, { type: "thumbnailLoaded", path: "/in/b.jpg", url: "blob:b" });
    state = reduce(state, { type: "thumbnailLoaded", path: "/in/c.jpg", url: "blob:c" });
    expect(state.thumbs).toEqual({
      "/in/a.jpg": "blob:a",
      "/in/b.jpg": "blob:b",
      "/in/c.jpg": "blob:c",
    });
    expect(state.thumbInFlight).toEqual([]);
    expect(state.phase).toBe("estimating");
    expect(state.estimateKey).toBe(key);
  });

  it("a_failed_thumbnail_frees_the_in_flight_slot_and_leaves_no_image", () => {
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "thumbnailRequested", path: "/in/a.jpg" });
    state = reduce(state, { type: "thumbnailsStarted", paths: ["/in/a.jpg"] });
    expect(state.thumbInFlight).toEqual(["/in/a.jpg"]);

    const failed = reduce(state, { type: "thumbnailFailed", path: "/in/a.jpg" });

    expect(failed.thumbInFlight).toEqual([]);
    expect(failed.thumbs).toEqual({});
    expect(failed.thumbQueue).toEqual([]);
    // The path stays seen, so it is not retried until Clear all.
    expect(failed.thumbSeen.has("/in/a.jpg")).toBe(true);
    const retried = reduce(failed, { type: "thumbnailRequested", path: "/in/a.jpg" });
    expect(retried.thumbQueue).toEqual([]);
    expect(retried.thumbInFlight).toEqual([]);
  });

  it("clear_all_forgets_thumbnails_so_a_readded_file_is_requested_again", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });

    state = reduce(state, { type: "thumbnailRequested", path: "/in/a.jpg" });
    state = reduce(state, { type: "thumbnailsStarted", paths: ["/in/a.jpg"] });
    state = reduce(state, { type: "thumbnailLoaded", path: "/in/a.jpg", url: "blob:a" });
    state = reduce(state, { type: "thumbnailRequested", path: "/in/b.jpg" });
    expect(state.thumbs["/in/a.jpg"]).toBe("blob:a");
    expect(state.thumbSeen.has("/in/a.jpg")).toBe(true);

    const cleared = reduce(state, { type: "clearAll" });

    expect(cleared.files).toEqual([]);
    expect(cleared.thumbs).toEqual({});
    expect(cleared.thumbQueue).toEqual([]);
    expect(cleared.thumbInFlight).toEqual([]);
    expect(cleared.thumbSeen.size).toBe(0);

    // Re-adding the same path makes it requestable again; the scan carries the
    // epoch Clear all opened.
    let readded = reduce(cleared, { type: "addStarted", epoch: 1 });
    readded = reduce(readded, { type: "addSucceeded", epoch: 1, result: scan([a]) });
    expect(readded.files.map((file) => file.path)).toEqual(["/in/a.jpg"]);

    const requested = reduce(readded, { type: "thumbnailRequested", path: "/in/a.jpg" });
    expect(requested.thumbQueue).toEqual(["/in/a.jpg"]);
    expect(requested.thumbSeen.has("/in/a.jpg")).toBe(true);
  });

  it("settings_change_is_ignored_while_converting", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    state = reduce(state, { type: "conversionStarted", total: 1 });

    const next = reduce(state, { type: "settingsChanged", patch: { quality: "maximum" } });

    expect(next).toBe(state);
    expect(next.settings).toEqual(state.settings);
    expect(next.files).toEqual(state.files);
    expect(next.phase).toBe("converting");
  });

  it("conversion_start_resets_rows_and_rejects_destructive_actions", () => {
    const a = source("a.jpg");
    const b = source("b.jpg", 2048);
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a, b]) });
    const key = state.estimateKey;
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    state = reduce(state, { type: "estimateSucceeded", requestId: 1, key, result: estimate() });

    const base: MachineState = {
      ...state,
      converted: true,
      summary: {
        converted: 2,
        failed: 0,
        cancelled: false,
        outputBytes: 512,
        inputBytes: 3072,
        firstOutput: "/out/a.jpg",
      },
      files: state.files.map((file) => ({
        ...file,
        status: "done" as const,
        result: { path: `/out/${file.name}`, bytes: 256, width: 100, height: 100 },
        error: null,
      })),
    };

    const started = reduce(base, { type: "conversionStarted", total: 2 });

    expect(started.converting).toBe(true);
    expect(started.converted).toBe(false);
    expect(started.summary).toBeNull();
    expect(started.progress).toEqual({ completed: 0, total: 2 });
    expect(started.cancelling).toBe(false);
    expect(started.phase).toBe("converting");
    expect(started.files).toEqual([toItem(a), toItem(b)]);

    for (const action of [
      { type: "rowRemoved", path: "/in/a.jpg" },
      { type: "clearAll" },
      { type: "settingsChanged", patch: { quality: "maximum" } },
    ] as const) {
      expect(reduce(started, action)).toBe(started);
    }

    const warned = reduce(started, { type: "addStarted", epoch: 0 });
    expect(warned.notice).toEqual({
      kind: "warn",
      text: "Let the current conversion finish first.",
    });
    expect({ ...warned, notice: started.notice }).toEqual(started);
  });

  it("a_row_cannot_be_removed_while_converting", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a, b]) });
    state = reduce(state, { type: "conversionStarted", total: 2 });

    const removed = reduce(state, { type: "rowRemoved", path: "/in/a.jpg" });

    expect(removed).toBe(state);
    expect(removed.files).toHaveLength(2);
    expect(removed.files.map((file) => file.path)).toEqual(["/in/a.jpg", "/in/b.jpg"]);
    expect(removed.phase).toBe("converting");
  });

  it("conversion_progress_applies_one_outcome_and_moves_the_counter", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a, b]) });
    state = reduce(state, { type: "conversionStarted", total: 2 });

    const next = reduce(state, {
      type: "conversionProgress",
      event: {
        completed: 1,
        total: 2,
        path: "/in/a.jpg",
        outcome: outcome({ path: "/in/a.jpg", outputPath: "/out/a.jpg", outputBytes: 500 }),
      },
    });

    expect(next.progress).toEqual({ completed: 1, total: 2 });
    expect(next.files[0].status).toBe("done");
    expect(next.files[0].result).toEqual({
      path: "/out/a.jpg",
      bytes: 500,
      width: 100,
      height: 100,
    });
    expect(next.files[1]).toEqual(state.files[1]);
    // No other field moves: restore the two changed values and compare.
    expect({ ...next, files: state.files, progress: state.progress }).toEqual(state);
  });

  it("conversion_finished_builds_the_summary_and_dismissal_keeps_it_finished", () => {
    const a = source("a.jpg", 1024);
    const b = source("b.jpg", 2048);
    const c = source("c.jpg", 4096);
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a, b, c]) });
    state = reduce(state, { type: "conversionStarted", total: 3 });

    const finished = reduce(state, {
      type: "conversionFinished",
      outcome: {
        cancelled: true,
        results: [
          outcome({ path: "/in/a.jpg", outputPath: "/out/a.jpg", outputBytes: 500 }),
          outcome({ path: "/in/b.jpg", error: "boom" }),
          outcome({ path: "/in/c.jpg", cancelled: true }),
        ],
      },
    });

    expect(finished.converting).toBe(false);
    expect(finished.converted).toBe(true);
    expect(finished.progress).toBeNull();
    expect(finished.cancelling).toBe(false);
    expect(finished.phase).toBe("finished");
    expect(finished.summary).toEqual({
      converted: 1,
      failed: 1,
      cancelled: true,
      outputBytes: 500,
      inputBytes: 7168,
      firstOutput: "/out/a.jpg",
    });
    expect(finished.files[0].status).toBe("done");
    expect(finished.files[1].status).toBe("error");
    expect(finished.files[2].status).toBe("cancelled");

    const dismissed = reduce(finished, { type: "summaryDismissed" });

    expect(dismissed.summary).toBeNull();
    expect(dismissed.converted).toBe(true);
    expect(dismissed.phase).toBe("finished");
    expect({ ...dismissed, summary: finished.summary }).toEqual(finished);
  });

  it("conversion_failure_clears_the_finished_phase_and_shows_an_error_notice", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    state = reduce(state, { type: "conversionStarted", total: 1 });

    const failed = reduce(state, {
      type: "conversionFailed",
      notice: { kind: "error", text: "disk full" },
    });

    expect(failed.converting).toBe(false);
    expect(failed.progress).toBeNull();
    expect(failed.cancelling).toBe(false);
    expect(failed.converted).toBe(false);
    expect(failed.notice).toEqual({ kind: "error", text: "disk full" });
    expect(failed.phase).toBe("estimating");
    expect(failed.phase).not.toBe("finished");

    // With a settled estimate for the current key, the failure settles to idle.
    const key = state.estimateKey;
    let settled = reduce(state, { type: "estimateRequested", requestId: 1, key });
    settled = reduce(settled, {
      type: "estimateSucceeded",
      requestId: 1,
      key,
      result: estimate(),
    });
    expect(settled.phase).toBe("converting");
    const settledFailure = reduce(settled, {
      type: "conversionFailed",
      notice: { kind: "error", text: "disk full" },
    });
    expect(settledFailure.phase).toBe("idle");
    expect(settledFailure.phase).not.toBe("finished");
  });

  it("removing_a_row_outside_conversion_drops_it_and_clears_the_summary", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a, b]) });
    state = reduce(state, { type: "conversionStarted", total: 2 });
    const finished = reduce(state, {
      type: "conversionFinished",
      outcome: {
        cancelled: false,
        results: [
          outcome({ path: "/in/a.jpg", outputPath: "/out/a.jpg", outputBytes: 500 }),
          outcome({ path: "/in/b.jpg", outputPath: "/out/b.jpg", outputBytes: 600 }),
        ],
      },
    });
    expect(finished.phase).toBe("finished");
    expect(finished.summary).not.toBeNull();

    const removed = reduce(finished, { type: "rowRemoved", path: "/in/a.jpg" });

    expect(removed.files.map((file) => file.path)).toEqual(["/in/b.jpg"]);
    expect(removed.summary).toBeNull();
    expect(removed.converted).toBe(finished.converted);
    expect(removed.estimateKey).toBe(estimateKey(removed.files, removed.settings));
  });

  it("cancelling_marks_the_request_and_a_refused_cancel_clears_it", () => {
    const a = source("a.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    state = reduce(state, { type: "conversionStarted", total: 1 });

    const requested = reduce(state, { type: "cancelRequested" });
    expect(requested.cancelling).toBe(true);
    expect({ ...requested, cancelling: false }).toEqual(state);

    const rejected = reduce(requested, { type: "cancelRejected" });
    expect(rejected.cancelling).toBe(false);
    expect(rejected).toEqual(state);
  });

  it("an_error_notice_keeps_its_advice_and_detail", () => {
    const notice = {
      kind: "error" as const,
      text: "This file is damaged or isn't a valid image.",
      advice: "Open it to check it, or remove it from the list.",
      detail: "HEIC decode failed: bad header",
    };

    const shown = reduce(createInitialState(SETTINGS), { type: "noticeShown", notice });
    expect(shown.notice).toEqual(notice);

    const addFailure = reduce(
      reduce(createInitialState(SETTINGS), { type: "addStarted", epoch: 0 }),
      {
        type: "addFailed",
        epoch: 0,
        notice,
      },
    );
    expect(addFailure.notice).toEqual(notice);

    const conversionFailure = reduce(
      reduce(createInitialState(SETTINGS), { type: "conversionStarted", total: 1 }),
      { type: "conversionFailed", notice },
    );
    expect(conversionFailure.notice).toEqual(notice);
    expect(conversionFailure.notice?.advice).toBe(notice.advice);
    expect(conversionFailure.notice?.detail).toBe(notice.detail);
  });

  it("clear_all_during_a_scan_discards_the_scan_when_it_lands", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });

    // A second scan is in flight when the user presses Clear all.
    state = reduce(state, { type: "addStarted", epoch: 0 });
    expect(state.phase).toBe("reading");
    expect(state.reading).toBe(1);

    const cleared = reduce(state, { type: "clearAll" });
    expect(cleared.files).toEqual([]);
    // Clear closes the epoch and stops claiming to be reading: the in-flight
    // scan can no longer land into this queue.
    expect(cleared.reading).toBe(0);
    expect(cleared.scanEpoch).toBe(1);
    expect(cleared.phase).toBe("idle");

    const withNotice = reduce(cleared, {
      type: "noticeShown",
      notice: { kind: "info", text: "Queue cleared." },
    });
    const landed = reduce(withNotice, {
      type: "addSucceeded",
      epoch: 0,
      result: scan([b]),
    });

    // The stale result is dropped whole: identity, not a rebuilt state.
    expect(landed).toBe(withNotice);
    expect(landed.files).toEqual([]);
    expect(landed.reading).toBe(0);
    expect(landed.phase).toBe("idle");
    expect(landed.estimateKey).toBe(cleared.estimateKey);
    expect(landed.summary).toBe(cleared.summary);
    expect(landed.notice).toEqual({ kind: "info", text: "Queue cleared." });
  });

  it("clear_all_during_a_scan_discards_its_failure_and_keeps_a_newer_scans_slot", () => {
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    const cleared = reduce(state, { type: "clearAll" });

    // A new scan begins after Clear. The older scan's failure must not release
    // this scan's reading slot or replace the queue-cleared state.
    const restarted = reduce(cleared, { type: "addStarted", epoch: 1 });
    expect(restarted.reading).toBe(1);

    const landed = reduce(restarted, {
      type: "addFailed",
      epoch: 0,
      notice: { kind: "error", text: "scan exploded" },
    });

    expect(landed).toBe(restarted);
    expect(landed.reading).toBe(1);
    expect(landed.phase).toBe("reading");
    expect(landed.notice).toBeNull();
  });

  it("a_scan_started_after_clear_all_still_adds_its_files", () => {
    const a = source("a.jpg");
    let state = reduce(createInitialState(SETTINGS), { type: "clearAll" });
    expect(state.scanEpoch).toBe(1);
    expect(state.reading).toBe(0);

    state = reduce(state, { type: "addStarted", epoch: 1 });
    expect(state.phase).toBe("reading");
    expect(state.reading).toBe(1);

    const landed = reduce(state, { type: "addSucceeded", epoch: 1, result: scan([a]) });

    expect(landed.reading).toBe(0);
    expect(landed.files).toEqual([toItem(a)]);
    expect(landed.phase).toBe("estimating");
    expect(landed.estimateKey).toBe(estimateKey(landed.files, landed.settings));
  });

  it("a_scan_that_lands_mid_conversion_is_discarded", () => {
    const a = source("a.jpg");
    const b = source("b.jpg");
    let state = createInitialState(SETTINGS);
    state = reduce(state, { type: "addStarted", epoch: 0 });
    state = reduce(state, { type: "addSucceeded", epoch: 0, result: scan([a]) });
    const key = state.estimateKey;
    state = reduce(state, { type: "estimateRequested", requestId: 1, key });
    state = reduce(state, { type: "estimateSucceeded", requestId: 1, key, result: estimate() });

    // A second scan is mid-flight when the conversion begins.
    state = reduce(state, { type: "addStarted", epoch: 0 });
    const converting = reduce(state, { type: "conversionStarted", total: 1 });
    expect(converting.reading).toBe(1);

    const landed = reduce(converting, { type: "addSucceeded", epoch: 0, result: scan([b]) });

    expect(landed.phase).toBe("converting");
    expect(landed.reading).toBe(0);
    expect(landed.files).toEqual(converting.files);
    expect(landed.files.map((file) => file.path)).toEqual(["/in/a.jpg"]);
    expect(landed.summary).toBe(converting.summary);
    expect(landed.estimateKey).toBe(converting.estimateKey);
    expect(landed.notice).toEqual({
      kind: "info",
      text: "That scan finished during the conversion and was not added. Add it again afterwards.",
    });
  });
});
