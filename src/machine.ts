import { estimateKey as inputKey } from "./format";
import { applyOutcome, toItem } from "./rows";
import { boundMaxDimension } from "./settings";
import type {
  ConversionOutcome,
  EstimateResult,
  FileItem,
  Notice,
  Phase,
  ProgressEvent,
  ScanResult,
  Settings,
  Summary,
} from "./types";

export interface EstimateSlot {
  requestId: number;
  key: string;
  result: EstimateResult | null;
  pending: boolean;
}

export interface MachineState {
  phase: Phase; // derived by settle(); never set by an action
  files: FileItem[];
  settings: Settings;
  estimateKey: string; // cached estimateKey(files, settings)
  reading: number; // concurrent scans in flight for the current scan epoch
  /**
   * Scan epoch. `clearAll` increments it and zeroes `reading`, invalidating
   * every scan already in flight; `addStarted`/`addSucceeded`/`addFailed` carry
   * the epoch captured when their scan began. An event from an older epoch is
   * dropped whole — no rows, estimate key, summary, notice, or reading change —
   * so a Clear cannot be undone by a scan that lands afterwards. A scan begun
   * after the Clear carries the new epoch and adds normally. Because the cleared
   * scans never touch `reading` again, the counter cannot go below zero or
   * steal the slot of a scan begun after the Clear.
   */
  scanEpoch: number;
  converting: boolean;
  converted: boolean; // a conversion finished and its result is current
  estimate: EstimateSlot | null;
  thumbs: Record<string, string>;
  thumbQueue: string[]; // requested, not started
  thumbInFlight: string[]; // started, not settled
  thumbSeen: ReadonlySet<string>; // requested since the last Clear all
  progress: { completed: number; total: number } | null;
  cancelling: boolean;
  summary: Summary | null;
  notice: Notice | null;
  dragging: boolean;
}

export type Action =
  // Scan events carry the epoch their scan began in (see `MachineState.scanEpoch`).
  | { type: "addStarted"; epoch: number }
  | { type: "addSucceeded"; epoch: number; result: ScanResult }
  | { type: "addFailed"; epoch: number; notice: Notice }
  | { type: "rowRemoved"; path: string }
  | { type: "clearAll" }
  | { type: "settingsChanged"; patch: Partial<Settings> }
  | { type: "estimateRequested"; requestId: number; key: string }
  | { type: "estimateSucceeded"; requestId: number; key: string; result: EstimateResult }
  | { type: "estimateFailed"; requestId: number }
  | { type: "thumbnailRequested"; path: string }
  | { type: "thumbnailsStarted"; paths: string[] }
  | { type: "thumbnailLoaded"; path: string; url: string }
  | { type: "thumbnailFailed"; path: string }
  | { type: "conversionStarted"; total: number }
  | { type: "conversionProgress"; event: ProgressEvent }
  | { type: "conversionFinished"; outcome: ConversionOutcome }
  | { type: "conversionFailed"; notice: Notice }
  | { type: "cancelRequested" }
  | { type: "cancelRejected" }
  | { type: "summaryDismissed" }
  | { type: "noticeShown"; notice: Notice }
  | { type: "noticeExpired" }
  | { type: "dragEntered" }
  | { type: "dragLeft" };

/**
 * Phase derivation: first match wins. `converted` outranks a stale estimate so a
 * finished batch keeps its finished phase; a queue with no settled estimate for
 * the current key is still estimating.
 */
function phaseOf(state: MachineState): Phase {
  if (state.converting) return "converting";
  if (state.reading > 0) return "reading";
  if (state.converted) return "finished";
  const estimateSettled =
    state.estimate?.key === state.estimateKey && !state.estimate.pending;
  if (state.files.length > 0 && !estimateSettled) return "estimating";
  return "idle";
}

function settle(state: MachineState): MachineState {
  const phase = phaseOf(state);
  return state.phase === phase ? state : { ...state, phase };
}

export function createInitialState(settings: Settings): MachineState {
  const files: FileItem[] = [];
  return settle({
    phase: "idle",
    files,
    settings,
    estimateKey: inputKey(files, settings),
    reading: 0,
    scanEpoch: 0,
    converting: false,
    converted: false,
    estimate: null,
    thumbs: {},
    thumbQueue: [],
    thumbInFlight: [],
    thumbSeen: new Set<string>(),
    progress: null,
    cancelling: false,
    summary: null,
    notice: null,
    dragging: false,
  });
}

/** Add-time notices, in the same precedence as the current handler. */
function addedNotice(result: ScanResult): Notice | null {
  if (result.truncated) {
    return {
      kind: "warn",
      text: "That is a lot of images — only the first 20,000 were added.",
    };
  }
  if (result.skipped.length > 0 && result.files.length === 0) {
    return { kind: "warn", text: `Nothing to add: ${result.skipped[0].reason}.` };
  }
  if (result.skipped.length > 0) {
    return {
      kind: "info",
      text: `${result.skipped.length} ${
        result.skipped.length === 1 ? "file was" : "files were"
      } skipped (unsupported or unreadable).`,
    };
  }
  return null;
}

/** The summary recipe from App.tsx's `handleConvert`, unchanged. */
function buildSummary(outcome: ConversionOutcome, files: FileItem[]): Summary {
  const succeeded = outcome.results.filter((result) => !result.error && !result.cancelled);
  return {
    converted: succeeded.length,
    failed: outcome.results.filter((result) => result.error).length,
    cancelled: outcome.cancelled,
    outputBytes: succeeded.reduce((sum, result) => sum + (result.outputBytes ?? 0), 0),
    inputBytes: files.reduce((sum, file) => sum + file.bytes, 0),
    firstOutput: succeeded.find((result) => result.outputPath)?.outputPath ?? null,
  };
}

export function reduce(state: MachineState, action: Action): MachineState {
  switch (action.type) {
    case "addStarted": {
      // A scan begun before the last Clear all has no counter to increment: its
      // result will be discarded too, so counting it would leave `reading` stuck.
      if (action.epoch !== state.scanEpoch) return state;
      if (state.converting) {
        return settle({
          ...state,
          notice: { kind: "warn", text: "Let the current conversion finish first." },
        });
      }
      return settle({ ...state, reading: state.reading + 1 });
    }

    case "addSucceeded": {
      // The queue was cleared after this scan began: drop the whole result.
      if (action.epoch !== state.scanEpoch) return state;

      const reading = Math.max(0, state.reading - 1);

      if (state.converting) {
        return settle({
          ...state,
          reading,
          notice: {
            kind: "info",
            text: "That scan finished during the conversion and was not added. Add it again afterwards.",
          },
        });
      }

      const queued = new Set(state.files.map((file) => file.path));
      const incoming: FileItem[] = [];
      for (const file of action.result.files) {
        if (queued.has(file.path)) continue;
        queued.add(file.path);
        incoming.push(toItem(file));
      }
      const files = [...state.files, ...incoming];
      const notice = addedNotice(action.result);

      return settle({
        ...state,
        reading,
        files,
        ...(incoming.length > 0 ? { estimateKey: inputKey(files, state.settings) } : {}),
        summary: null,
        converted: false,
        ...(notice ? { notice } : {}),
      });
    }

    case "addFailed": {
      if (action.epoch !== state.scanEpoch) return state;
      return settle({
        ...state,
        reading: Math.max(0, state.reading - 1),
        notice: action.notice,
      });
    }

    case "rowRemoved": {
      if (state.converting) return state;
      const files = state.files.filter((file) => file.path !== action.path);
      return settle({
        ...state,
        files,
        estimateKey: inputKey(files, state.settings),
        summary: null,
      });
    }

    case "clearAll": {
      if (state.converting) return state;
      const files: FileItem[] = [];
      return settle({
        ...state,
        files,
        // Every scan in flight belongs to the epoch being closed. Zeroing the
        // counter keeps the phase from staying `reading` for work that cannot
        // land, and the epoch rejects that work when it does.
        reading: 0,
        scanEpoch: state.scanEpoch + 1,
        estimateKey: inputKey(files, state.settings),
        summary: null,
        progress: null,
        estimate: null,
        converted: false,
        cancelling: false,
        thumbs: {},
        thumbQueue: [],
        thumbInFlight: [],
        thumbSeen: new Set<string>(),
      });
    }

    case "settingsChanged": {
      if (state.converting) return state;
      const merged = { ...state.settings, ...action.patch };
      // The patch path shares the contract bound with the file parser: a
      // longest edge the backend's `Option<u32>` cannot deserialize becomes
      // "keep the original size" instead of a value that bricks every invoke.
      const settings: Settings = {
        ...merged,
        maxDimension: boundMaxDimension(merged.maxDimension),
      };
      const files = state.files.map((file) => ({
        ...file,
        status: "pending" as const,
        result: null,
        error: null,
      }));
      return settle({
        ...state,
        settings,
        files,
        estimateKey: inputKey(files, settings),
        summary: null,
        converted: false,
      });
    }

    case "estimateRequested": {
      return settle({
        ...state,
        estimate: { requestId: action.requestId, key: action.key, result: null, pending: true },
      });
    }

    case "estimateSucceeded": {
      const estimate = state.estimate;
      if (!estimate || estimate.requestId !== action.requestId) return state;
      return settle({
        ...state,
        estimate: {
          requestId: action.requestId,
          key: action.key,
          result: action.result,
          pending: false,
        },
      });
    }

    case "estimateFailed": {
      const estimate = state.estimate;
      if (!estimate || estimate.requestId !== action.requestId) return state;
      return settle({
        ...state,
        estimate: { ...estimate, result: null, pending: false },
      });
    }

    case "thumbnailRequested": {
      if (state.thumbSeen.has(action.path)) return state;
      const thumbSeen = new Set(state.thumbSeen);
      thumbSeen.add(action.path);
      return settle({
        ...state,
        thumbSeen,
        thumbQueue: [...state.thumbQueue, action.path],
      });
    }

    case "thumbnailsStarted": {
      const queued = new Set(state.thumbQueue);
      const inFlight = new Set(state.thumbInFlight);
      const started: string[] = [];
      for (const path of action.paths) {
        if (!queued.has(path) || inFlight.has(path)) continue;
        queued.delete(path);
        inFlight.add(path);
        started.push(path);
      }
      if (started.length === 0) return state;
      return settle({
        ...state,
        thumbQueue: state.thumbQueue.filter((path) => queued.has(path)),
        thumbInFlight: [...state.thumbInFlight, ...started],
      });
    }

    case "thumbnailLoaded": {
      return settle({
        ...state,
        thumbs: { ...state.thumbs, [action.path]: action.url },
        thumbInFlight: state.thumbInFlight.filter((path) => path !== action.path),
      });
    }

    case "thumbnailFailed": {
      return settle({
        ...state,
        thumbInFlight: state.thumbInFlight.filter((path) => path !== action.path),
      });
    }

    case "conversionStarted": {
      return settle({
        ...state,
        converting: true,
        converted: false,
        summary: null,
        progress: { completed: 0, total: action.total },
        cancelling: false,
        files: state.files.map((file) => ({
          ...file,
          status: "pending" as const,
          result: null,
          error: null,
        })),
      });
    }

    case "conversionProgress": {
      const event = action.event;
      return settle({
        ...state,
        files: state.files.map((file) =>
          file.path === event.path ? applyOutcome(file, event.outcome) : file,
        ),
        progress: { completed: event.completed, total: event.total },
      });
    }

    case "conversionFinished": {
      const byPath = new Map(action.outcome.results.map((result) => [result.path, result]));
      const files = state.files.map((file) => {
        const result = byPath.get(file.path);
        return result ? applyOutcome(file, result) : file;
      });
      return settle({
        ...state,
        files,
        converting: false,
        converted: true,
        progress: null,
        cancelling: false,
        summary: buildSummary(action.outcome, state.files),
      });
    }

    case "conversionFailed": {
      return settle({
        ...state,
        converting: false,
        progress: null,
        cancelling: false,
        notice: action.notice,
      });
    }

    case "cancelRequested": {
      return settle({ ...state, cancelling: true });
    }

    case "cancelRejected": {
      return settle({ ...state, cancelling: false });
    }

    case "summaryDismissed": {
      return settle({ ...state, summary: null });
    }

    case "noticeShown": {
      return settle({ ...state, notice: action.notice });
    }

    case "noticeExpired": {
      return settle({ ...state, notice: null });
    }

    case "dragEntered": {
      return settle({ ...state, dragging: true });
    }

    case "dragLeft": {
      return settle({ ...state, dragging: false });
    }

    default: {
      const exhaustive: never = action;
      return exhaustive;
    }
  }
}
