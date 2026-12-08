import { useCallback, useEffect, useMemo, useReducer, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import * as api from "./api";
import { DropZone } from "./components/DropZone";
import { FileList } from "./components/FileList";
import { IconDrop, IconShield, IconX, LogoMark, Spinner } from "./components/Icons";
import { SettingsRail } from "./components/SettingsRail";
import { SummaryBanner } from "./components/SummaryBanner";
import { estimateFor, estimateIndex } from "./format";
import { shouldAutoExpire, skipReasonFragment, toNotice } from "./errors";
import { createInitialState, reduce } from "./machine";
import { saveSettings } from "./settings";
import type { FileItem, ProgressEvent, Settings } from "./types";

const IMAGE_EXTENSIONS = [
  "heic",
  "heif",
  "hif",
  "jpg",
  "jpeg",
  "jpe",
  "jfif",
  "png",
  "webp",
  "tif",
  "tiff",
  "bmp",
  "gif",
];

export default function App({
  initialSettings,
  settingsLoadFailed = false,
}: {
  initialSettings: Settings;
  /** The bootstrap read failed, so the mount save must not touch the file. */
  settingsLoadFailed?: boolean;
}) {
  const [state, dispatch] = useReducer(reduce, undefined, () =>
    createInitialState(initialSettings),
  );

  // The only two refs the machine needs: a monotonic estimate request id, and a
  // synchronous latch so a double Ctrl+Enter cannot start two conversions (the
  // Rust flag stays the second line).
  const estimateSeq = useRef(0);
  const convertingRef = useRef(false);

  // The reducer owns the scan epoch. This render-synced mirror lets `addPaths`
  // capture the epoch its scan began in at call time and carry it to the
  // landing event, so Clear all can reject a scan it happened during. Mirrored
  // from state (not a second counter) so a Clear the reducer refuses while
  // converting cannot desynchronise the two.
  const scanEpochRef = useRef(state.scanEpoch);
  scanEpochRef.current = state.scanEpoch;

  // One native dialog at a time. The latch is synchronous so a second click
  // (or Ctrl+O) lands while the first `open` is still awaiting and is ignored.
  // It covers only the dialog itself: the scan the dialog returns is awaited
  // outside the latch, so Escape and every enabled control stay live while a
  // long folder read is still in flight.
  const pickerBusy = useRef(false);

  // Focus targets for §5's transitions. The previous-state effect below moves
  // focus between them; a missing or disabled target makes `.focus()` a no-op.
  const chooseImagesRef = useRef<HTMLButtonElement | null>(null);
  const dropZoneRef = useRef<HTMLDivElement | null>(null);
  const convertRef = useRef<HTMLButtonElement | null>(null);
  const cancelRef = useRef<HTMLButtonElement | null>(null);
  const showResultsRef = useRef<HTMLButtonElement | null>(null);

  // The trigger is captured before the dialog opens because the native dialog
  // moves focus away (and jsdom's mock blurs it deliberately). Restoring in
  // `finally` covers cancel, error, an add into a non-empty queue, and the
  // output pick. On a first add the trigger unmounts once the caller adds the
  // files, so the `isConnected` check turns the restore into a no-op and the
  // queue `0 → >0` focus effect wins. Only `pick()` — the native `open()` call —
  // runs inside the latch; the scan it returns is awaited by the caller after
  // the latch has already been cleared.
  const openPicker = useCallback(
    async <T,>(pick: () => Promise<T>): Promise<T | undefined> => {
      if (pickerBusy.current) return undefined;
      pickerBusy.current = true;
      const trigger = document.activeElement;
      try {
        return await pick();
      } catch (error) {
        dispatch({ type: "noticeShown", notice: toNotice(error, "picker") });
        return undefined;
      } finally {
        pickerBusy.current = false;
        if (trigger instanceof HTMLElement && trigger.isConnected) {
          trigger.focus();
        }
      }
    },
    [],
  );

  const showBusyNotice = useCallback(() => {
    dispatch({
      type: "noticeShown",
      notice: { kind: "warn", text: "Let the current conversion finish first." },
    });
  }, []);

  /* ---------------------------------------------------------------- adding */

  const addPaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      // The epoch is captured before the await: if Clear all runs while this
      // scan is in flight, the landing event carries the old epoch and the
      // reducer discards it instead of repopulating the queue.
      const epoch = scanEpochRef.current;
      if (state.phase === "converting") {
        // The reducer turns this into the "let the current conversion finish"
        // warning; scanning now would only be discarded.
        dispatch({ type: "addStarted", epoch });
        return;
      }
      dispatch({ type: "addStarted", epoch });
      try {
        const result = await api.scanPaths(paths);
        // Translate skip reasons before the machine composes its "Nothing to
        // add" notice, so no raw backend string can reach the toast.
        dispatch({
          type: "addSucceeded",
          epoch,
          result: {
            ...result,
            skipped: result.skipped.map((skip) => ({
              ...skip,
              reason: skipReasonFragment(skip.reason),
            })),
          },
        });
      } catch (error) {
        dispatch({ type: "addFailed", epoch, notice: toNotice(error, "scan") });
      }
    },
    [state.phase],
  );

  // The mount-only adopt effect routes every path through the latest
  // `addPaths`, so its converting guard keeps reading the current phase without
  // re-running the effect (and re-draining) on every phase change.
  const addPathsRef = useRef(addPaths);
  addPathsRef.current = addPaths;

  const pickFiles = useCallback(async () => {
    if (state.phase === "converting") {
      showBusyNotice();
      return;
    }
    const picked = await openPicker(() =>
      open({
        multiple: true,
        title: "Choose images",
        filters: [{ name: "Images", extensions: IMAGE_EXTENSIONS }],
      }),
    );
    if (!picked) return;
    await addPaths(Array.isArray(picked) ? picked : [picked]);
  }, [addPaths, openPicker, showBusyNotice, state.phase]);

  const pickFolder = useCallback(async () => {
    if (state.phase === "converting") {
      showBusyNotice();
      return;
    }
    const picked = await openPicker(() =>
      open({
        directory: true,
        multiple: true,
        title: "Choose a folder of images",
      }),
    );
    if (!picked) return;
    await addPaths(Array.isArray(picked) ? picked : [picked]);
  }, [addPaths, openPicker, showBusyNotice, state.phase]);

  const pickOutput = useCallback(async () => {
    if (state.phase === "converting") {
      showBusyNotice();
      return;
    }
    const picked = await openPicker(() =>
      open({
        directory: true,
        multiple: false,
        title: "Choose where converted images go",
      }),
    );
    if (!picked || Array.isArray(picked)) return;
    dispatch({ type: "settingsChanged", patch: { outputDir: picked } });
  }, [openPicker, showBusyNotice, state.phase]);

  const removeFile = useCallback((path: string) => {
    dispatch({ type: "rowRemoved", path });
  }, []);

  const clearAll = useCallback(() => {
    dispatch({ type: "clearAll" });
  }, []);

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    dispatch({ type: "settingsChanged", patch });
  }, []);

  const clearOutput = useCallback(() => {
    dispatch({ type: "settingsChanged", patch: { outputDir: null } });
  }, []);

  /* --------------------------------------------------------------- convert */

  const handleConvert = useCallback(async () => {
    if (convertingRef.current || state.files.length === 0) return;
    convertingRef.current = true;
    dispatch({ type: "conversionStarted", total: state.files.length });

    const items = state.files.map((file) => ({
      path: file.path,
      root: file.root,
      relative: file.relative,
    }));

    try {
      const outcome = await api.convertFiles(items, state.settings);
      dispatch({ type: "conversionFinished", outcome });
    } catch (error) {
      dispatch({ type: "conversionFailed", notice: toNotice(error, "conversion") });
    } finally {
      convertingRef.current = false;
    }
  }, [state.files, state.settings]);

  const handleCancel = useCallback(async () => {
    dispatch({ type: "cancelRequested" });
    try {
      await api.cancelConversion();
    } catch {
      dispatch({ type: "cancelRejected" });
    }
  }, []);

  const reveal = useCallback(async (path: string) => {
    try {
      await api.revealPath(path);
    } catch (error) {
      dispatch({ type: "noticeShown", notice: toNotice(error, "reveal") });
    }
  }, []);

  const requestThumb = useCallback((path: string) => {
    dispatch({ type: "thumbnailRequested", path });
  }, []);

  /* ----------------------------------------------------------------- effects */

  // A failed bootstrap read means the file on disk may still hold the user's
  // profile (and the legacy key may still need importing). Writing the in-memory
  // defaults on mount would destroy both, so only that initial render skips its
  // save. Any user change replaces `state.settings` with a new object, which
  // arms saving again; the identity comparison also survives StrictMode's
  // double effect invocation.
  const mountedSettingsRef = useRef(state.settings);
  useEffect(() => {
    const mountRender = mountedSettingsRef.current === state.settings;
    mountedSettingsRef.current = state.settings;
    if (mountRender && settingsLoadFailed) return;
    saveSettings(state.settings);
  }, [state.settings, settingsLoadFailed]);

  useEffect(() => {
    const notice = state.notice;
    if (!notice || !shouldAutoExpire(notice.kind)) return;
    const timer = setTimeout(() => dispatch({ type: "noticeExpired" }), 8000);
    return () => clearTimeout(timer);
  }, [state.notice]);

  // Drag & drop: an external system, so it stays an effect and only dispatches.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          dispatch({ type: "dragEntered" });
        } else if (payload.type === "drop") {
          dispatch({ type: "dragLeft" });
          if (payload.paths.length > 0) void addPaths(payload.paths);
        } else {
          dispatch({ type: "dragLeft" });
        }
      })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [addPaths]);

  // Second-launch adoption: one mount-only listener, then the first process's
  // own startup paths, then a drain for anything pushed before the listener
  // existed. The listener is registered first, but `startupPaths` is invoked
  // alongside it so the mount read is not deferred behind the registration; its
  // result is awaited only after the listener is registered. Every rejection is
  // swallowed: a failed drain leaves the buffer for the next launch.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    const adopt = (paths: string[]) => {
      if (cancelled || paths.length === 0) return;
      void addPathsRef.current(paths);
    };

    const drain = async () => {
      try {
        adopt(await api.takePendingPaths());
      } catch {
        // Nothing to adopt; the paths stay buffered for the next signal.
      }
    };

    const registration = listen("single-instance", () => {
      void drain();
    }).catch(() => undefined);
    const startup = api.startupPaths().catch(() => [] as string[]);

    void (async () => {
      const stop = await registration;
      if (cancelled) {
        // Cleanup already ran: an unlisten arriving afterwards is called now.
        stop?.();
      } else {
        unlisten = stop;
      }
      const paths = await startup;
      if (cancelled) return;
      adopt(paths);
      await drain();
    })();

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // §6's primary predicate. It drives both the focus table's finished row and
  // the single `data-primary="true"` marker in the rail or the banner; it is
  // false while converting, for a cancelled batch, and when no output exists.
  const showResultsPrimary =
    state.phase === "finished" &&
    state.summary !== null &&
    !state.summary.cancelled &&
    state.summary.firstOutput !== null;

  // Focus follows the primary action (§5). One previous-state effect, ordered
  // so the first matching transition wins; every other render moves nothing.
  // The path snapshot lets a removal that leaves rows behind find the row that
  // slid into the removed slot, and the notice flag lets a toast dismissal
  // recover focus that would otherwise fall to <body>.
  const previousFocus = useRef({
    count: state.files.length,
    paths: state.files.map((file) => file.path),
    phase: state.phase,
    hadSummary: state.summary !== null,
    hadNotice: state.notice !== null,
  });
  useEffect(() => {
    const previous = previousFocus.current;
    const count = state.files.length;
    const paths = state.files.map((file) => file.path);
    const hadSummary = state.summary !== null;
    const hadNotice = state.notice !== null;

    const gainedFiles = previous.count === 0 && count > 0;
    const lostFiles = previous.count > 0 && count === 0;
    const removedPaths = previous.paths.filter((path) => !paths.includes(path));
    const removedIndex =
      removedPaths.length === 1 ? previous.paths.indexOf(removedPaths[0]) : -1;
    const removedRow =
      removedIndex >= 0 && count > 0 && count === previous.paths.length - 1;
    const startedConverting =
      previous.phase !== "converting" && state.phase === "converting";
    const finishedConverting =
      previous.phase === "converting" && state.phase === "finished";
    const failedConverting =
      previous.phase === "converting" &&
      (state.phase === "idle" || state.phase === "estimating");
    const dismissedSummary = previous.hadSummary && !hadSummary && state.phase === "finished";
    // A dismissed toast unmounts its Dismiss button; the browser parks focus on
    // <body>. Only recover in that case, so an auto-expired notice never steals
    // focus from wherever the user actually is.
    const active = document.activeElement;
    const focusWasLost =
      active === null ||
      active === document.body ||
      (active instanceof HTMLElement && !active.isConnected);
    const dismissedNotice = previous.hadNotice && !hadNotice && focusWasLost;

    previousFocus.current = {
      count,
      paths,
      phase: state.phase,
      hadSummary,
      hadNotice,
    };

    if (gainedFiles) {
      convertRef.current?.focus();
    } else if (lostFiles && state.phase === "reading") {
      dropZoneRef.current?.focus();
    } else if (lostFiles) {
      chooseImagesRef.current?.focus();
    } else if (removedRow) {
      // Focus the row that took the removed row's place (the next row, or the
      // previous one when the last-in-list row was removed) so the keyboard
      // stays in the list instead of restarting at the top of the document.
      const targetPath = paths[Math.min(removedIndex, paths.length - 1)];
      const target = Array.from(
        document.querySelectorAll<HTMLButtonElement>("[data-remove-for]"),
      ).find((button) => button.dataset.removeFor === targetPath);
      (target ?? convertRef.current)?.focus();
    } else if (startedConverting) {
      cancelRef.current?.focus();
    } else if (finishedConverting && showResultsPrimary) {
      showResultsRef.current?.focus();
    } else if (finishedConverting) {
      convertRef.current?.focus();
    } else if (failedConverting) {
      convertRef.current?.focus();
    } else if (dismissedSummary) {
      convertRef.current?.focus();
    } else if (dismissedNotice) {
      if (state.phase === "converting") {
        cancelRef.current?.focus();
      } else if (showResultsPrimary) {
        showResultsRef.current?.focus();
      } else if (count > 0) {
        convertRef.current?.focus();
      } else {
        const choose = chooseImagesRef.current;
        if (choose && !choose.disabled) choose.focus();
        else dropZoneRef.current?.focus();
      }
    }
  }, [state.files, state.phase, state.summary, state.notice]);

  // Thumbnail pump: four in flight, fed only from the reducer's queue. The
  // start action is idempotent, so a stale re-run cannot duplicate a fetch.
  useEffect(() => {
    const capacity = 4 - state.thumbInFlight.length;
    if (capacity <= 0 || state.thumbQueue.length === 0) return;
    const paths = state.thumbQueue.slice(0, capacity);
    dispatch({ type: "thumbnailsStarted", paths });
    for (const path of paths) {
      api
        .loadThumbnail(path)
        .then((url) => dispatch({ type: "thumbnailLoaded", path, url }))
        .catch(() => dispatch({ type: "thumbnailFailed", path }));
    }
  }, [state.thumbQueue, state.thumbInFlight]);

  // Estimate lifecycle: the 450 ms debounce is unchanged. The reducer owns
  // staleness (request id and key), so this effect only mints an id and reports.
  useEffect(() => {
    if (state.phase !== "estimating") return;
    const requestId = ++estimateSeq.current;
    const key = state.estimateKey;
    dispatch({ type: "estimateRequested", requestId, key });

    const timer = setTimeout(() => {
      api
        .estimateSize(
          state.files.map((file) => ({
            path: file.path,
            width: file.width,
            height: file.height,
          })),
          state.settings,
        )
        .then((result) => dispatch({ type: "estimateSucceeded", requestId, key, result }))
        .catch(() => dispatch({ type: "estimateFailed", requestId }));
    }, 450);

    return () => clearTimeout(timer);
  }, [state.phase, state.estimateKey]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<ProgressEvent>("convert-progress", ({ payload }) => {
      dispatch({ type: "conversionProgress", event: payload });
    })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // Rebound on phase and notice changes so the Escape ladder reads current
  // state. A picker owns the keyboard while it is open.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = event.ctrlKey || event.metaKey;
      if (modifier && event.key === "Enter") {
        event.preventDefault();
        void handleConvert();
      } else if (modifier && event.key.toLowerCase() === "o") {
        event.preventDefault();
        void pickFiles();
      } else if (event.key === "Escape") {
        if (pickerBusy.current) return;
        if (state.phase === "converting") {
          event.preventDefault();
          void handleCancel();
        } else if (state.notice) {
          event.preventDefault();
          dispatch({ type: "noticeExpired" });
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.phase, state.notice, handleConvert, handleCancel, pickFiles]);

  /* ------------------------------------------------------------------ derived */

  const totalInputBytes = useMemo(
    () => state.files.reduce((sum, file) => sum + file.bytes, 0),
    [state.files],
  );

  const estimateReady =
    state.estimate !== null && state.estimate.key === state.estimateKey && !state.estimate.pending;

  const shownEstimate = useMemo(() => {
    const slot = state.estimate;
    if (!slot?.result) return null;
    return estimateFor(state.estimateKey, { key: slot.key, result: slot.result });
  }, [state.estimate, state.estimateKey]);

  // No result has settled for the current input set yet, or one is being
  // recomputed: the card shows its loading state from the moment settings
  // change, not a frame later.
  const estimatePending =
    state.files.length > 0 &&
    state.phase !== "converting" &&
    state.phase !== "finished" &&
    !estimateReady;

  const estimateByPath = useMemo(
    () => estimateIndex(shownEstimate?.items ?? []),
    [shownEstimate],
  );

  const fileEstimate = useCallback(
    (file: FileItem): number | null => estimateByPath.get(file.path) ?? null,
    [estimateByPath],
  );

  const actualBytes =
    state.phase === "finished"
      ? state.files.reduce((sum, file) => sum + (file.result?.bytes ?? 0), 0)
      : null;
  const actualCount = state.files.filter((file) => file.status === "done").length;

  const percent =
    state.progress && state.progress.total > 0
      ? Math.min(100, Math.round((state.progress.completed / state.progress.total) * 100))
      : 0;

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <LogoMark size={28} />
          <span className="brand-name">HEIC Image Converter</span>
        </div>
        <div className="topbar-right">
          {state.phase === "reading" && (
            <span className="scanning">
              <Spinner size={13} /> Reading folder…
            </span>
          )}
          <span className="offline" title="No network access is used for conversion">
            <IconShield size={14} />
            Offline
          </span>
        </div>
      </header>

      {state.phase === "converting" && (
        <div className="top-progress">
          <div className="top-progress-bar" style={{ width: `${percent}%` }} />
        </div>
      )}

      {state.files.length === 0 ? (
        <main className="main empty">
          <DropZone
            onPickFiles={pickFiles}
            onPickFolder={pickFolder}
            busy={state.phase === "reading"}
            chooseRef={chooseImagesRef}
            containerRef={dropZoneRef}
          />
        </main>
      ) : (
        <main className="main">
          <div className="workspace">
            {state.summary && (
              <SummaryBanner
                summary={state.summary}
                failedFiles={state.files.filter((file) => file.status === "error")}
                onReveal={reveal}
                onDismiss={() => dispatch({ type: "summaryDismissed" })}
                showResultsPrimary={showResultsPrimary}
                showResultsRef={showResultsRef}
              />
            )}
            <FileList
              files={state.files}
              thumbs={state.thumbs}
              estimateFor={fileEstimate}
              totalBytes={totalInputBytes}
              scanning={state.phase === "reading"}
              busy={state.phase === "converting"}
              onPickFiles={pickFiles}
              onPickFolder={pickFolder}
              onClear={clearAll}
              onRemove={removeFile}
              onReveal={reveal}
              onVisible={requestThumb}
            />
          </div>
          <SettingsRail
            settings={state.settings}
            phase={state.phase}
            fileCount={state.files.length}
            inputBytes={totalInputBytes}
            estimate={shownEstimate}
            estimating={estimatePending}
            progress={state.progress}
            cancelling={state.cancelling}
            actualBytes={actualBytes}
            actualCount={actualCount}
            onChange={updateSettings}
            onPickOutput={pickOutput}
            onClearOutput={clearOutput}
            onConvert={handleConvert}
            onCancel={handleCancel}
            convertPrimary={!showResultsPrimary}
            convertRef={convertRef}
            cancelRef={cancelRef}
          />
        </main>
      )}

      {state.notice && (
        <div className={`toast ${state.notice.kind}`} role="status">
          <div>
            <div className="toast-body">{state.notice.text}</div>
            {state.notice.advice && (
              <div className="toast-advice">{state.notice.advice}</div>
            )}
            {state.notice.detail && (
              <div className="toast-detail">
                <details>
                  <summary>Details</summary>
                  <code>{state.notice.detail}</code>
                </details>
              </div>
            )}
          </div>
          <button
            className="icon-btn"
            onClick={() => dispatch({ type: "noticeExpired" })}
            title="Dismiss"
          >
            <IconX size={14} />
          </button>
        </div>
      )}

      <div className={`drop-overlay ${state.dragging ? "visible" : ""}`}>
        <div className="drop-overlay-inner">
          <IconDrop size={36} />
          <strong>Drop to add</strong>
          <span>Images or folders</span>
        </div>
      </div>
    </div>
  );
}
