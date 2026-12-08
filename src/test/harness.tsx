import { act, render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { vi, type MockInstance } from "vitest";
import App from "../App";
import * as api from "../api";
import { DEFAULT_SETTINGS } from "../settings";
import type { ConversionOutcome, ProgressEvent, Settings } from "../types";
import { estimateResult, scanResult } from "./fixtures";

export interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
}

export function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type RecordedHandler = (event: { event: string; id: number; payload: unknown }) => void;

/**
 * Renders the real `App` against the mocked boundary the test file declared.
 * Implementations are reinstalled on every call because `restoreMocks` resets
 * them between tests.
 */
export function renderStaffApp(
  settings?: Settings,
  settingsLoadFailed = false,
): {
  user: ReturnType<typeof userEvent.setup>;
  api: typeof api;
  open: MockInstance;
  convertDeferred: () => Deferred<ConversionOutcome>;
  emitProgress: (payload: ProgressEvent) => void;
  emitSecondInstance: () => void;
} {
  const user = userEvent.setup();

  let convert: Deferred<ConversionOutcome> | null = null;
  const convertDeferred = (): Deferred<ConversionOutcome> => {
    convert ??= deferred<ConversionOutcome>();
    return convert;
  };

  vi.mocked(api.startupPaths).mockResolvedValue([]);
  vi.mocked(api.takePendingPaths).mockResolvedValue([]);
  vi.mocked(api.scanPaths).mockImplementation(async (paths) => scanResult(paths));
  vi.mocked(api.loadThumbnail).mockResolvedValue("data:image/png;base64,iVBORw0KGgo=");
  vi.mocked(api.estimateSize).mockImplementation(async (items) => estimateResult(items));
  vi.mocked(api.convertFiles).mockImplementation(() => convertDeferred().promise);
  vi.mocked(api.cancelConversion).mockImplementation(async () => {});
  vi.mocked(api.revealPath).mockImplementation(async () => {});
  vi.mocked(api.loadSettingsFile).mockResolvedValue(null);
  vi.mocked(api.saveSettingsFile).mockImplementation(async () => {});

  const handlers = new Map<string, RecordedHandler>();
  vi.mocked(listen).mockImplementation(async (event, handler) => {
    handlers.set(event, handler as unknown as RecordedHandler);
    return () => {};
  });

  const emitProgress = (payload: ProgressEvent): void => {
    const handler = handlers.get("convert-progress");
    if (!handler) return;
    act(() => {
      handler({ event: "convert-progress", id: 1, payload });
    });
  };

  const emitSecondInstance = (): void => {
    const handler = handlers.get("single-instance");
    if (!handler) return;
    handler({ event: "single-instance", id: 1, payload: null });
  };

  vi.mocked(getCurrentWebview).mockReturnValue({
    onDragDropEvent: async () => () => {},
  } as unknown as ReturnType<typeof getCurrentWebview>);

  const openMock = vi.mocked(open);
  openMock.mockResolvedValue(null);

  render(
    <App initialSettings={settings ?? DEFAULT_SETTINGS} settingsLoadFailed={settingsLoadFailed} />,
  );

  return {
    user,
    api,
    open: openMock,
    convertDeferred,
    emitProgress,
    emitSecondInstance,
  };
}

export async function tabTo(
  user: ReturnType<typeof userEvent.setup>,
  element: HTMLElement,
  maxTabs = 25,
): Promise<void> {
  for (let pressed = 0; pressed < maxTabs; pressed += 1) {
    if (document.activeElement === element) return;
    await user.tab();
  }
  if (document.activeElement === element) return;
  throw new Error(`element was not focused after ${maxTabs} Tab presses`);
}
