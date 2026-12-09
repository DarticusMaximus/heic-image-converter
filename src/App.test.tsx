import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { DEFAULT_SETTINGS, bootstrapSettings } from "./settings";
import type { SettingsIO } from "./settings";
import { cancelled, conversion, converted, failed, scanResult } from "./test/fixtures";
import { deferred, renderStaffApp, tabTo } from "./test/harness";
import type { ScanResult } from "./types";

const THUMBNAIL = "data:image/png;base64,iVBORw0KGgo=";
const FIRST = "/photos/a.heic";
const SECOND = "/photos/b.heic";
const THIRD = "/photos/c.heic";
const FIRST_OUTPUT = "/photos/a.jpg";
const SECOND_OUTPUT = "/photos/b.jpg";

vi.mock("./api");
vi.mock("@tauri-apps/api/event");
vi.mock("@tauri-apps/api/webview");
vi.mock("@tauri-apps/plugin-dialog");

describe("staff path", () => {
  it("the_empty_window_offers_the_two_pickers", () => {
    const { api } = renderStaffApp();

    expect(
      screen.getByRole("heading", { name: "Drop your images here" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose images" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose folder" })).toBeInTheDocument();
    expect(api.startupPaths).toHaveBeenCalledTimes(1);
  });

  it("the_staff_path_adds_estimates_converts_finishes_and_reveals", async () => {
    const { user, api, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));

    const firstRow = (await screen.findByText("a.heic")).closest<HTMLElement>("[data-path]");
    const secondRow = (await screen.findByText("b.heic")).closest<HTMLElement>("[data-path]");
    expect(firstRow).not.toBeNull();
    expect(secondRow).not.toBeNull();

    await waitFor(
      () => {
        expect(firstRow!.querySelector(".thumb img")).toHaveAttribute("src", THUMBNAIL);
        expect(secondRow!.querySelector(".thumb img")).toHaveAttribute("src", THUMBNAIL);
      },
      { timeout: 3000 },
    );

    await screen.findByText("1.2 MB", {}, { timeout: 3000 });
    expect(screen.getByText("for 2 images · sampled 2 of 2")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    expect(api.convertFiles).toHaveBeenCalledWith(
      [
        { path: FIRST, root: null, relative: null },
        { path: SECOND, root: null, relative: null },
      ],
      DEFAULT_SETTINGS,
    );

    await act(async () => {
      convertDeferred().resolve(
        conversion([
          converted(FIRST, FIRST_OUTPUT),
          converted(SECOND, SECOND_OUTPUT),
        ]),
      );
    });

    expect(
      within(screen.getByText("a.heic").closest<HTMLElement>("[data-path]")!).getByText(
        "1.0 MB",
      ),
    ).toBeInTheDocument();
    expect(
      within(screen.getByText("b.heic").closest<HTMLElement>("[data-path]")!).getByText(
        "1.0 MB",
      ),
    ).toBeInTheDocument();

    const banner = screen.getByRole("status");
    expect(banner.querySelector("strong")).toHaveTextContent("2 images converted");
    expect(banner).toHaveTextContent(/2\.0 MB written · from 488 KB/);

    await user.click(screen.getByRole("button", { name: "Show results" }));
    expect(api.revealPath).toHaveBeenCalledWith(FIRST_OUTPUT);
  });

  it("progress_events_move_the_counter_and_complete_rows_before_the_batch_ends", async () => {
    const { user, api, open, convertDeferred, emitProgress } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));
    expect(api.convertFiles).toHaveBeenCalledTimes(1);

    emitProgress({
      completed: 1,
      total: 2,
      path: FIRST,
      outcome: converted(FIRST, FIRST_OUTPUT),
    });

    expect(screen.getByText("1 / 2")).toBeInTheDocument();
    const firstRow = document.querySelector<HTMLElement>(`[data-path="${FIRST}"]`);
    expect(firstRow).not.toBeNull();
    expect(within(firstRow!).getByText("1.0 MB")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Convert 2 images" }),
    ).not.toBeInTheDocument();

    await act(async () => {
      convertDeferred().resolve(
        conversion([
          converted(FIRST, FIRST_OUTPUT),
          converted(SECOND, SECOND_OUTPUT),
        ]),
      );
    });

    expect(screen.getByText("2 images converted")).toBeInTheDocument();
  });

  it("a_bad_file_is_explained_while_the_good_files_finish", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    await act(async () => {
      convertDeferred().resolve(
        conversion([
          converted(FIRST, FIRST_OUTPUT),
          failed(SECOND, "could not read image: bad header"),
        ]),
      );
    });

    const banner = screen.getByRole("status");
    expect(banner).toHaveTextContent("1 converted, 1 failed");
    expect(banner).toHaveTextContent("This file is damaged or isn't a valid image.");
    expect(banner).toHaveTextContent("Open it to check it, or remove it from the list.");

    const goodRow = document.querySelector<HTMLElement>(`[data-path="${FIRST}"]`);
    const badRow = document.querySelector<HTMLElement>(`[data-path="${SECOND}"]`);
    expect(goodRow).not.toBeNull();
    expect(badRow).not.toBeNull();

    expect(badRow!).toHaveTextContent("This file is damaged or isn't a valid image.");
    expect(badRow!).toHaveTextContent("Open it to check it, or remove it from the list.");

    const message = within(badRow!).getByText(
      "This file is damaged or isn't a valid image.",
    );
    const advice = within(badRow!).getByText(
      "Open it to check it, or remove it from the list.",
    );
    expect(message).not.toHaveTextContent("could not read image: bad header");
    expect(advice).not.toHaveTextContent("could not read image: bad header");

    const raw = within(badRow!).getAllByText("could not read image: bad header");
    expect(raw).toHaveLength(1);
    expect(raw[0].closest("details")).not.toBeNull();

    expect(
      within(goodRow!).getByRole("button", { name: "Show in folder" }),
    ).toBeInTheDocument();
    expect(within(goodRow!).getByText("1.0 MB")).toBeInTheDocument();
  });

  it("a_rejected_conversion_shows_the_plain_language_notice", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    await act(async () => {
      convertDeferred().reject("a conversion is already running");
    });

    const toast = screen.getByRole("status");
    expect(toast).toHaveTextContent("A conversion is already running.");
    expect(toast).toHaveTextContent("Wait for it to finish, then try again.");
    expect(within(toast).queryByText("Details")).not.toBeInTheDocument();
    expect(toast.querySelector("details")).toBeNull();
    expect(toast.querySelector("code")).toBeNull();
  });

  it("a_failed_scan_shows_the_add_notice", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);
    vi.mocked(api.scanPaths).mockRejectedValue(new Error("cannot open: /gone"));

    await user.click(screen.getByRole("button", { name: "Choose images" }));

    const toast = await screen.findByRole("status", {}, { timeout: 3000 });
    expect(toast).toHaveTextContent("The files couldn't be added.");
    expect(toast).toHaveTextContent("Try again, or drag fewer files onto the window.");

    const details = toast.querySelector("details");
    expect(details).not.toBeNull();
    expect(details).toHaveTextContent("cannot open: /gone");

    expect(
      screen.getByRole("heading", { name: "Drop your images here" }),
    ).toBeInTheDocument();
  });

  it("escape_cancels_a_running_batch_and_keeps_what_was_written", async () => {
    const { user, api, open, convertDeferred, emitProgress } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    emitProgress({
      completed: 1,
      total: 2,
      path: FIRST,
      outcome: converted(FIRST, FIRST_OUTPUT),
    });

    await user.keyboard("{Escape}");

    expect(api.cancelConversion).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Cancelling…")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );

    await act(async () => {
      convertDeferred().resolve(
        conversion([converted(FIRST, FIRST_OUTPUT), cancelled(SECOND)], true),
      );
    });

    const banner = screen.getByRole("status");
    expect(banner).toHaveTextContent("Cancelled after 1 image");
    expect(banner).toHaveTextContent("The images already written are safe.");

    const secondRow = document.querySelector<HTMLElement>(`[data-path="${SECOND}"]`);
    expect(secondRow).not.toBeNull();
    expect(within(secondRow!).getByText("Skipped")).toBeInTheDocument();
  });

  it("cancelling_keeps_focus_on_cancel_and_a_rejected_cancel_restores_it", async () => {
    const { user, api, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    const stopping = deferred<void>();
    vi.mocked(api.cancelConversion).mockImplementation(() => stopping.promise);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    await user.click(screen.getByRole("button", { name: "Convert 1 image" }));

    const cancelButton = await screen.findByRole("button", { name: "Cancel" });
    await user.click(cancelButton);

    expect(screen.getByText("Cancelling…")).toBeInTheDocument();
    expect(cancelButton).not.toBeDisabled();
    expect(cancelButton).toHaveAttribute("aria-disabled", "true");
    expect(cancelButton).toHaveFocus();

    await act(async () => {
      stopping.reject(new Error("the conversion could not be stopped"));
    });

    expect(cancelButton).not.toHaveAttribute("aria-disabled");
    expect(cancelButton).toHaveFocus();
    expect(document.activeElement).not.toBe(document.body);

    await act(async () => {
      convertDeferred().resolve(conversion([converted(FIRST, FIRST_OUTPUT)]));
    });
  });

  it("a_row_cannot_be_removed_and_the_queue_controls_are_disabled_while_converting", async () => {
    const { user, api, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    const removes = screen.getAllByRole("button", {
      name: "Wait for the conversion to finish",
    });
    expect(removes).toHaveLength(2);
    for (const button of removes) expect(button).toBeDisabled();

    for (const name of ["Clear", "Add images", "Add folder"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    for (const name of ["PNG", "JPEG", "HEIC", "Smallest", "Balanced", "High", "Maximum"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    expect(screen.getByLabelText("Resize")).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Next to the originals" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("checkbox", { name: "Overwrite existing files" }),
    ).toBeDisabled();

    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Convert 2 images" }),
    ).not.toBeInTheDocument();
    expect(api.scanPaths).toHaveBeenCalledTimes(1);

    await act(async () => {
      convertDeferred().resolve(
        conversion([converted(FIRST, FIRST_OUTPUT), converted(SECOND, SECOND_OUTPUT)]),
      );
    });
  });

  it("clear_all_then_re_adding_the_same_file_shows_its_thumbnail_again", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    const firstRow = (await screen.findByText("a.heic")).closest<HTMLElement>("[data-path]");
    expect(firstRow).not.toBeNull();

    await waitFor(
      () => {
        expect(firstRow!.querySelector(".thumb img")).toHaveAttribute("src", THUMBNAIL);
      },
      { timeout: 3000 },
    );

    await user.click(screen.getByRole("button", { name: "Clear" }));

    expect(
      screen.getByRole("heading", { name: "Drop your images here" }),
    ).toBeInTheDocument();
    expect(screen.queryByText("a.heic")).not.toBeInTheDocument();

    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    const readdedRow = (await screen.findByText("a.heic")).closest<HTMLElement>("[data-path]");
    expect(readdedRow).not.toBeNull();

    await waitFor(
      () => {
        expect(readdedRow!.querySelector(".thumb img")).toHaveAttribute("src", THUMBNAIL);
      },
      { timeout: 3000 },
    );

    expect(api.loadThumbnail).toHaveBeenCalledTimes(2);
    for (const call of vi.mocked(api.loadThumbnail).mock.calls) {
      expect(call[0]).toBe(FIRST);
    }
  });

  it("a_keyboard_only_run_adds_converts_and_reveals", async () => {
    const { user, api, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.keyboard("{Control>}o{/Control}");
    await screen.findByText("a.heic");

    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(api.convertFiles).toHaveBeenCalledTimes(1);

    await act(async () => {
      convertDeferred().resolve(conversion([converted(FIRST, FIRST_OUTPUT)]));
    });

    const showResults = await screen.findByRole("button", { name: "Show results" });

    // The finish transition already focuses Show results, and tabTo returns
    // early for an already-focused element. Blur first so the walk below really
    // proves Tab reachability from a non-focused start (T5).
    (document.activeElement as HTMLElement | null)?.blur();
    expect(showResults).not.toHaveFocus();

    await tabTo(user, showResults);
    await user.keyboard("{Enter}");

    expect(api.revealPath).toHaveBeenCalledWith(FIRST_OUTPUT);
  });

  it("a_second_launch_adds_its_files_to_the_running_window", async () => {
    const harness = renderStaffApp();

    // Let the mount-only startup/drain settle before arming the second launch.
    await act(async () => {});
    vi.mocked(harness.api.takePendingPaths).mockResolvedValue([SECOND]);

    await act(async () => {
      harness.emitSecondInstance();
    });

    await screen.findByText("b.heic");
    expect(harness.api.scanPaths).toHaveBeenCalledWith([SECOND]);
    expect(screen.getByRole("button", { name: "Convert 1 image" })).toHaveFocus();
    expect(harness.api.startupPaths).toHaveBeenCalledTimes(1);
  });

  it("a_second_launch_during_a_conversion_is_refused_with_the_busy_notice", async () => {
    const harness = renderStaffApp();
    const { user, api, open } = harness;
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    await user.click(screen.getByRole("button", { name: "Convert 1 image" }));
    expect(api.convertFiles).toHaveBeenCalledTimes(1);

    vi.mocked(api.takePendingPaths).mockResolvedValue([SECOND]);

    await act(async () => {
      harness.emitSecondInstance();
    });

    expect(api.scanPaths).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("b.heic")).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(
      "Let the current conversion finish first.",
    );
  });

  it("escape_dismisses_a_visible_notice_without_starting_a_conversion", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);
    vi.mocked(api.scanPaths).mockRejectedValue(new Error("cannot open: /gone"));

    await user.click(screen.getByRole("button", { name: "Choose images" }));

    const toast = await screen.findByRole("status", {}, { timeout: 3000 });
    expect(toast).toHaveTextContent("The files couldn't be added.");

    await user.keyboard("{Escape}");

    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(api.convertFiles).not.toHaveBeenCalled();
  });

  it("escape_dismisses_a_notice_during_a_scan", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    // A notice is on screen before the slow scan begins.
    vi.mocked(api.scanPaths).mockRejectedValueOnce(new Error("cannot open: /gone"));
    open.mockResolvedValue([SECOND]);
    await user.click(screen.getByRole("button", { name: "Add images" }));
    expect(await screen.findByRole("status", {}, { timeout: 3000 })).toHaveTextContent(
      "The files couldn't be added.",
    );

    // Now a scan that stays in flight: the app is in its `reading` phase.
    const scan = deferred<ScanResult>();
    vi.mocked(api.scanPaths).mockReturnValue(scan.promise);
    open.mockResolvedValue([THIRD]);
    await user.click(screen.getByRole("button", { name: "Add images" }));
    await screen.findByText(/Reading folder/);
    expect(screen.getByRole("status")).toBeInTheDocument();

    // The latch covers only the dialog, so Escape follows the ladder during the
    // scan and dismisses the notice instead of silently doing nothing (U1).
    await user.keyboard("{Escape}");

    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(api.cancelConversion).not.toHaveBeenCalled();
    expect(screen.getByText(/Reading folder/)).toBeInTheDocument();

    await act(async () => {
      scan.resolve(scanResult([THIRD]));
    });
  });

  it("dismissing_the_toast_does_not_drop_focus_to_the_body", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    vi.mocked(api.scanPaths).mockRejectedValueOnce(new Error("cannot open: /gone"));
    open.mockResolvedValue([SECOND]);
    await user.click(screen.getByRole("button", { name: "Add images" }));

    const toast = await screen.findByRole("status", {}, { timeout: 3000 });
    await user.click(within(toast).getByTitle("Dismiss"));

    // The Dismiss button unmounted with the toast; focus is recovered onto a
    // real control instead of being left on <body> (U2).
    expect(document.body).not.toHaveFocus();
    expect(screen.getByRole("button", { name: "Convert 1 image" })).toHaveFocus();
  });

  it("a_second_picker_is_ignored_while_one_is_open", async () => {
    const { user, open } = renderStaffApp();
    const dialog = deferred<string | string[] | null>();
    open.mockReturnValue(dialog.promise);

    const choose = screen.getByRole("button", { name: "Choose images" });
    await user.click(choose);
    await user.click(choose);

    expect(open).toHaveBeenCalledTimes(1);

    await act(async () => {
      dialog.resolve(null);
    });

    await user.click(choose);
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("a_cancelled_picker_returns_focus_to_the_button_that_opened_it", async () => {
    const { user, open } = renderStaffApp();
    open.mockImplementation(async () => {
      (document.activeElement as HTMLElement | null)?.blur();
      return null;
    });

    const choose = screen.getByRole("button", { name: "Choose images" });
    await user.click(choose);

    expect(open).toHaveBeenCalledTimes(1);
    expect(choose).toHaveFocus();
  });

  it("a_second_add_leaves_focus_on_add_images", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    const addImages = screen.getByRole("button", { name: "Add images" });
    open.mockImplementation(async () => {
      (document.activeElement as HTMLElement | null)?.blur();
      return [SECOND];
    });

    await user.click(addImages);
    await screen.findByText("b.heic");

    expect(addImages).toHaveFocus();
  });

  it("a_successful_output_pick_keeps_focus_on_the_output_button", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    const output = screen.getByRole("button", { name: "Next to the originals" });
    open.mockImplementation(async () => {
      (document.activeElement as HTMLElement | null)?.blur();
      return "/photos/out";
    });

    await user.click(output);
    await screen.findByText("/photos/out");

    expect(output).toHaveFocus();
  });

  it("tabbing_visits_controls_in_document_order", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");

    (document.activeElement as HTMLElement | null)?.blur();
    if (document.activeElement !== document.body) document.body.focus();

    const visited: HTMLElement[] = [];
    for (let pressed = 0; pressed < 8; pressed += 1) {
      const before = document.activeElement as HTMLElement;
      await user.tab();
      const after = document.activeElement as HTMLElement;
      expect(after).not.toBe(before);
      expect(
        before.compareDocumentPosition(after) & Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
      visited.push(after);
    }
    expect(new Set(visited).size).toBe(8);

    for (const element of document.querySelectorAll<HTMLElement>("[tabindex]")) {
      expect(Number(element.getAttribute("tabindex"))).toBeLessThanOrEqual(0);
    }
  });

  it("the_rail_renders_the_per_format_metadata_hint_and_the_full_footnote", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    const rail = screen.getByRole("complementary", { name: "Conversion settings" });

    // Default output is JPEG: the rail must show its metadata promise, not
    // merely carry it in the FORMAT_INFO constant.
    expect(
      within(rail).getByText(
        "Keeps the capture date and colour profile. Location is removed.",
      ),
    ).toBeInTheDocument();

    // The full CTA footnote, both promises included.
    expect(
      within(rail).getByText(
        "Originals are never modified · GPS location is always removed",
      ),
    ).toBeInTheDocument();

    // The metadata line is per-format: HEIC honestly says it keeps neither.
    await user.click(within(rail).getByRole("button", { name: "HEIC" }));
    expect(
      within(rail).getByText(
        "HEIC output keeps neither the capture date nor the colour profile.",
      ),
    ).toBeInTheDocument();
    expect(
      within(rail).queryByText(
        "Keeps the capture date and colour profile. Location is removed.",
      ),
    ).not.toBeInTheDocument();

    await user.click(within(rail).getByRole("button", { name: "PNG" }));
    expect(
      within(rail).getByText(
        "Keeps the capture date and colour profile. Location is removed.",
      ),
    ).toBeInTheDocument();
  });

  it("changing_a_setting_re_estimates_and_persists", async () => {
    const { user, api, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    await act(async () => {
      convertDeferred().resolve(
        conversion([converted(FIRST, FIRST_OUTPUT), converted(SECOND, SECOND_OUTPUT)]),
      );
    });

    await screen.findByText("2 images converted");
    expect(screen.getByText("2.0 MB")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "PNG" }));

    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(
      screen.queryAllByRole("button", { name: "Show in folder" }),
    ).toHaveLength(0);
    expect(screen.queryByText("2.0 MB")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Estimating")).toBeInTheDocument();

    await screen.findByText("1.2 MB", {}, { timeout: 3000 });

    expect(api.estimateSize).toHaveBeenCalledTimes(2);
    const pngSettings = vi.mocked(api.estimateSize).mock.calls[1][1];
    expect(pngSettings.format).toBe("png");

    await waitFor(
      () => {
        const calls = vi.mocked(api.saveSettingsFile).mock.calls;
        expect(calls.length).toBeGreaterThan(0);
        expect(JSON.parse(calls[calls.length - 1][0])).toMatchObject({
          format: "png",
        });
      },
      { timeout: 3000 },
    );
  });

  it("adding_the_first_file_moves_focus_to_convert", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    expect(screen.getByRole("button", { name: "Convert 1 image" })).toHaveFocus();
  });

  it("clear_all_returns_focus_to_choose_images", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    await user.click(screen.getByRole("button", { name: "Clear" }));

    const choose = await screen.findByRole("button", { name: "Choose images" });
    expect(choose).toHaveFocus();
  });

  it("clear_all_during_a_scan_is_not_undone_when_the_scan_lands", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    // A second scan is slow enough that Clear lands while it is in flight.
    const scan = deferred<ScanResult>();
    vi.mocked(api.scanPaths).mockReturnValue(scan.promise);
    open.mockResolvedValue([SECOND]);

    await user.click(screen.getByRole("button", { name: "Add images" }));
    await screen.findByText(/Reading folder/);

    await user.click(screen.getByRole("button", { name: "Clear" }));
    expect(screen.queryByText("a.heic")).not.toBeInTheDocument();

    await act(async () => {
      scan.resolve(scanResult([SECOND]));
    });

    // The cleared scan's result is discarded: the queue stays empty instead of
    // being repopulated with the file the user removed.
    expect(screen.queryByText("b.heic")).not.toBeInTheDocument();
    expect(screen.queryByText(/Reading folder/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose images" })).toBeInTheDocument();
  });

  it("removing_the_last_row_while_reading_focuses_the_drop_zone", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    const scan = deferred<ScanResult>();
    vi.mocked(api.scanPaths).mockReturnValue(scan.promise);
    open.mockResolvedValue([SECOND]);

    await user.click(screen.getByRole("button", { name: "Add images" }));
    await screen.findByText(/Reading folder/);

    await user.click(screen.getByRole("button", { name: "Remove from list" }));

    const heading = await screen.findByRole("heading", { name: "Drop your images here" });
    expect(heading.parentElement).toHaveFocus();
    expect(screen.getByRole("button", { name: "Choose images" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Choose folder" })).toBeDisabled();

    await act(async () => {
      scan.resolve(scanResult([SECOND]));
    });
  });

  it("removing_a_middle_row_keeps_focus_in_the_list", async () => {
    const { user, open } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND, THIRD]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");
    await screen.findByText("c.heic");

    const middleRow = screen.getByText("b.heic").closest<HTMLElement>("[data-path]");
    expect(middleRow).not.toBeNull();
    await user.click(
      within(middleRow!).getByRole("button", { name: "Remove from list" }),
    );

    expect(screen.queryByText("b.heic")).not.toBeInTheDocument();
    expect(document.activeElement).not.toBe(document.body);

    // The next row slid into the removed slot, so its Remove keeps the keyboard
    // in the list instead of bouncing to the top of the document (U2).
    const nextRow = screen.getByText("c.heic").closest<HTMLElement>("[data-path]");
    expect(nextRow).not.toBeNull();
    expect(
      within(nextRow!).getByRole("button", { name: "Remove from list" }),
    ).toHaveFocus();
  });

  it("a_conversion_moves_focus_to_cancel_then_to_show_results_and_back_to_convert", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    await user.keyboard("{Control>}{Enter}{/Control}");

    await screen.findByRole("button", { name: "Cancel" });
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();

    await act(async () => {
      convertDeferred().resolve(conversion([converted(FIRST, FIRST_OUTPUT)]));
    });

    const showResults = await screen.findByRole("button", { name: "Show results" });
    expect(showResults).toHaveFocus();

    await user.click(screen.getByRole("button", { name: "Dismiss" }));

    expect(screen.getByRole("button", { name: "Convert 1 image" })).toHaveFocus();
    expect(screen.queryByRole("button", { name: "Show results" })).not.toBeInTheDocument();
  });

  it("a_failed_conversion_returns_focus_to_convert", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    await user.keyboard("{Control>}{Enter}{/Control}");
    await screen.findByRole("button", { name: "Cancel" });

    await act(async () => {
      convertDeferred().reject(new Error("could not write output"));
    });

    await screen.findByRole("status", {}, { timeout: 3000 });
    expect(screen.getByRole("button", { name: "Convert 1 image" })).toHaveFocus();
    expect(screen.queryByText("Result")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Show results" })).not.toBeInTheDocument();
  });

  const primaries = () =>
    Array.from(document.querySelectorAll<HTMLElement>('[data-primary="true"]'));

  it("every_state_has_at_most_one_primary_action", async () => {
    const { user, open, convertDeferred } = renderStaffApp();

    expect(primaries()).toHaveLength(1);
    expect(primaries()[0]).toHaveTextContent("Choose images");

    open.mockResolvedValue([FIRST]);
    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    expect(primaries()).toHaveLength(1);
    expect(primaries()[0]).toHaveTextContent("Convert 1 image");

    await user.click(screen.getByRole("button", { name: "Convert 1 image" }));
    expect(primaries()).toHaveLength(0);

    await act(async () => {
      convertDeferred().resolve(conversion([converted(FIRST, FIRST_OUTPUT)]));
    });

    const showResults = await screen.findByRole("button", { name: "Show results" });
    expect(primaries()).toHaveLength(1);
    expect(primaries()[0]).toBe(showResults);

    await user.click(screen.getByRole("button", { name: "Dismiss" }));

    const convert = screen.getByRole("button", { name: "Convert 1 image" });
    expect(primaries()).toHaveLength(1);
    expect(primaries()[0]).toBe(convert);
  });

  it("a_cancelled_batch_keeps_convert_as_the_primary_action", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    await act(async () => {
      convertDeferred().resolve(
        conversion([converted(FIRST, FIRST_OUTPUT), cancelled(SECOND)], true),
      );
    });

    const banner = await screen.findByRole("status");
    expect(banner).toHaveTextContent("Cancelled after 1 image");

    const showResults = screen.getByRole("button", { name: "Show results" });
    expect(showResults).not.toHaveAttribute("data-primary", "true");

    const convert = screen.getByRole("button", { name: "Convert 2 images" });
    expect(primaries()).toHaveLength(1);
    expect(primaries()[0]).toBe(convert);
    expect(convert).toHaveFocus();
  });

  it("every_locked_control_explains_why_while_converting", async () => {
    const { user, open, convertDeferred } = renderStaffApp();
    open.mockResolvedValue([FIRST, SECOND]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");
    await screen.findByText("b.heic");

    await user.click(screen.getByRole("button", { name: "Convert 2 images" }));

    expect(screen.getByRole("note")).toHaveTextContent(
      "Settings are locked while converting.",
    );
    for (const name of ["Add images", "Add folder", "Clear"]) {
      expect(screen.getByRole("button", { name })).toHaveAttribute(
        "title",
        "Wait for the conversion to finish",
      );
    }
    const removes = screen.getAllByRole("button", {
      name: "Wait for the conversion to finish",
    });
    expect(removes).toHaveLength(2);
    for (const button of removes) {
      expect(button).toHaveAttribute("title", "Wait for the conversion to finish");
    }

    await act(async () => {
      convertDeferred().resolve(
        conversion([converted(FIRST, FIRST_OUTPUT), converted(SECOND, SECOND_OUTPUT)]),
      );
    });
  });

  it("reading_pickers_say_why_they_are_disabled", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    const scan = deferred<ScanResult>();
    vi.mocked(api.scanPaths).mockReturnValue(scan.promise);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText(/Reading folder/);

    const choose = screen.getByRole("button", { name: "Choose images" });
    const folder = screen.getByRole("button", { name: "Choose folder" });
    for (const picker of [choose, folder]) {
      expect(picker).toBeDisabled();
      expect(picker).toHaveAttribute(
        "title",
        "Wait for the files to finish reading",
      );
    }

    await act(async () => {
      scan.resolve(scanResult([FIRST]));
    });

    await screen.findByText("a.heic");
    expect(screen.queryByRole("button", { name: "Choose images" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Choose folder" })).not.toBeInTheDocument();
  });

  it("empty_while_reading_marks_no_disabled_primary", async () => {
    const { user, api, open } = renderStaffApp();
    open.mockResolvedValue([FIRST]);

    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    const scan = deferred<ScanResult>();
    vi.mocked(api.scanPaths).mockReturnValue(scan.promise);
    open.mockResolvedValue([SECOND]);

    await user.click(screen.getByRole("button", { name: "Add images" }));
    await screen.findByText(/Reading folder/);

    await user.click(screen.getByRole("button", { name: "Remove from list" }));

    const choose = await screen.findByRole("button", { name: "Choose images" });
    expect(choose).toBeDisabled();
    expect(choose).not.toHaveAttribute("data-primary", "true");

    for (const primary of primaries()) {
      expect(primary).toBeEnabled();
    }

    await act(async () => {
      scan.resolve(scanResult([SECOND]));
    });
  });

  it("a_failed_settings_load_is_not_overwritten_on_mount_but_later_changes_save", async () => {
    const writes: string[] = [];
    let legacyRemoved = 0;
    const legacyText = JSON.stringify({ format: "heic", quality: "smallest" });
    const unreadable: SettingsIO = {
      load: async () => {
        throw new Error("the settings file is unreadable");
      },
      save: async (contents) => {
        writes.push(contents);
      },
      readLegacy: () => legacyText,
      removeLegacy: () => {
        legacyRemoved += 1;
      },
    };

    const boot = await bootstrapSettings(unreadable);
    expect(boot).toEqual({ settings: DEFAULT_SETTINGS, loadFailed: true });
    expect(writes).toEqual([]);
    expect(legacyRemoved).toBe(0);

    const { user, api, open } = renderStaffApp(boot.settings, boot.loadFailed);

    // The mount effect has run by now. A failed read must not write defaults
    // over a file that may still hold the user's profile.
    await act(async () => {});
    expect(api.saveSettingsFile).not.toHaveBeenCalled();

    open.mockResolvedValue([FIRST]);
    await user.click(screen.getByRole("button", { name: "Choose images" }));
    await screen.findByText("a.heic");

    // The first real change arms saving again.
    await user.click(screen.getByRole("button", { name: "PNG" }));

    await waitFor(() => {
      expect(api.saveSettingsFile).toHaveBeenCalledTimes(1);
    });
    expect(JSON.parse(vi.mocked(api.saveSettingsFile).mock.calls[0][0])).toMatchObject({
      format: "png",
    });

    // The bootstrap's own file and the legacy key were never touched.
    expect(writes).toEqual([]);
    expect(legacyRemoved).toBe(0);
  });
});
