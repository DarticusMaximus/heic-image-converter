import { describe, expect, it } from "vitest";

import railSource from "./components/SettingsRail.tsx?raw";
import {
  FORMAT_INFO,
  estimateFor,
  estimateIndex,
  estimateKey,
  formatBytes,
  settleEstimate,
  targetPixels,
} from "./format";
import type { EstimateResult } from "./types";

describe("formatBytes", () => {
  it("reports zero, negative, and non-finite sizes as zero bytes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-1)).toBe("0 B");
    expect(formatBytes(NaN)).toBe("0 B");
    expect(formatBytes(Infinity)).toBe("0 B");
  });

  it("keeps sub-kilobyte sizes in whole bytes", () => {
    expect(formatBytes(1)).toBe("1 B");
    expect(formatBytes(1023)).toBe("1023 B");
  });

  it("switches to kilobytes at the 1024 boundary with one decimal", () => {
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
  });

  it("honors the digits argument for the fractional part", () => {
    expect(formatBytes(1536, 2)).toBe("1.50 KB");
  });

  it("drops decimals once the scaled value reaches 100", () => {
    expect(formatBytes(100 * 1024)).toBe("100 KB");
  });

  it("scales up through megabytes and terabytes", () => {
    expect(formatBytes(1024 ** 2)).toBe("1.0 MB");
    expect(formatBytes(1024 ** 4)).toBe("1.0 TB");
  });

  it("stops scaling at terabytes", () => {
    expect(formatBytes(1024 ** 5)).toBe("1024 TB");
  });
});

describe("targetPixels", () => {
  it("counts every pixel when no cap is set", () => {
    expect(targetPixels(4000, 3000, null)).toBe(12_000_000);
  });

  it("leaves an image that already fits under the cap at its full pixel count", () => {
    expect(targetPixels(1000, 800, 2000)).toBe(800_000);
  });

  it("scales a landscape image so the longest edge matches the cap", () => {
    expect(targetPixels(4000, 3000, 2000)).toBe(2000 * 1500);
  });

  it("scales a portrait image so the longest edge matches the cap", () => {
    expect(targetPixels(3000, 4000, 2000)).toBe(1500 * 2000);
  });

  it("keeps at least one pixel per axis on extreme aspect ratios", () => {
    expect(targetPixels(10000, 1, 100)).toBe(100);
    expect(targetPixels(1, 10000, 100)).toBe(100);
  });

  it("keeps the full pixel count when the cap equals the longest edge", () => {
    expect(targetPixels(4000, 3000, 4000)).toBe(12_000_000);
  });
});

describe("estimateIndex", () => {
  it("maps every item's path to its own estimated bytes", () => {
    const index = estimateIndex([
      { path: "/shots/a.heic", estimatedBytes: 1_048_576 },
      { path: "/shots/b.jpg", estimatedBytes: 4096 },
      { path: "/shots/c.png", estimatedBytes: 0 },
    ]);

    expect(index.size).toBe(3);
    expect(index.get("/shots/a.heic")).toBe(1_048_576);
    expect(index.get("/shots/b.jpg")).toBe(4096);
    expect(index.get("/shots/c.png")).toBe(0);
    expect(index.get("/shots/missing.heic")).toBeUndefined();
  });

  it("returns an empty map for an empty list", () => {
    const index = estimateIndex([]);
    expect(index.size).toBe(0);
    expect(index.get("/shots/a.heic")).toBeUndefined();
  });

  it("keeps the last entry when a path repeats", () => {
    const index = estimateIndex([
      { path: "/shots/a.heic", estimatedBytes: 100 },
      { path: "/shots/b.jpg", estimatedBytes: 200 },
      { path: "/shots/a.heic", estimatedBytes: 300 },
    ]);

    expect(index.size).toBe(2);
    expect(index.get("/shots/a.heic")).toBe(300);
    expect(index.get("/shots/b.jpg")).toBe(200);
  });
});

describe("estimate lifecycle", () => {
  const files = [
    { path: "/shots/a.heic", width: 4000, height: 3000, bytes: 2_000_000 },
    { path: "/shots/b.jpg", width: 1200, height: 800, bytes: 400_000 },
  ];
  const settings = {
    format: "jpeg" as const,
    quality: "high" as const,
    maxDimension: null,
  };

  function result(totalBytes = 1_000): EstimateResult {
    return {
      bytesPerPixel: 0.5,
      estimatedTotalBytes: totalBytes,
      totalPixels: 2_000,
      sampled: 2,
      samples: [],
      items: [{ path: "/shots/a.heic", estimatedBytes: totalBytes }],
    };
  }

  it("keys the estimate by the queue and the three settings that change size", () => {
    const base = estimateKey(files, settings);

    // Same inputs, new objects: the key is a value, so nothing re-samples.
    expect(estimateKey(files.map((file) => ({ ...file })), { ...settings })).toBe(base);

    expect(estimateKey(files, { ...settings, format: "heic" })).not.toBe(base);
    expect(estimateKey(files, { ...settings, quality: "maximum" })).not.toBe(base);
    expect(estimateKey(files, { ...settings, maxDimension: 1920 })).not.toBe(base);
    expect(estimateKey([{ ...files[0], bytes: files[0].bytes + 1 }], settings)).not.toBe(base);
    expect(estimateKey([files[1], files[0]], settings)).not.toBe(base);
  });

  it("renders no estimate after a settings change: the new key has no result yet", () => {
    const pngKey = estimateKey(files, { ...settings, format: "png" });
    const heicKey = estimateKey(files, { ...settings, format: "heic" });
    const stored = { key: pngKey, result: result(10_600_000) };

    expect(estimateFor(pngKey, stored)).toEqual(stored.result);
    expect(estimateFor(heicKey, stored)).toBeNull();
    expect(estimateFor(heicKey, null)).toBeNull();
  });

  it("does not render a superseded result computed for a different key", () => {
    const oldKey = estimateKey(files, settings);
    const grownKey = estimateKey(
      [...files, { path: "/shots/c.png", width: 800, height: 600, bytes: 100_000 }],
      settings,
    );

    const settled = settleEstimate(oldKey, result(), 4, 4);
    expect(settled).toEqual({ key: oldKey, result: result() });
    expect(estimateFor(grownKey, settled)).toBeNull();
  });

  it("clearAll invalidates an in-flight result by bumping the sequence", () => {
    const key = estimateKey(files, settings);

    // Clear all issues sequence 5 while request 4 is still encoding, so its
    // result is dropped and cannot repopulate the emptied queue.
    expect(settleEstimate(key, result(), 4, 5)).toBeNull();

    // The same job is stored while it is the latest request.
    expect(settleEstimate(key, result(), 5, 5)).toEqual({ key, result: result() });
  });
});

describe("format metadata copy", () => {
  it("each_format_states_what_metadata_it_keeps", () => {
    const png = FORMAT_INFO.png.metadata;
    const jpeg = FORMAT_INFO.jpeg.metadata;
    const heic = FORMAT_INFO.heic.metadata;

    // Exact strings: the policy is a promise, so a vague or reverted line fails.
    expect(png).toBe("Keeps the capture date and colour profile. Location is removed.");
    expect(jpeg).toBe("Keeps the capture date and colour profile. Location is removed.");
    expect(heic).toBe("HEIC output keeps neither the capture date nor the colour profile.");

    // Every format says something; the pair that keeps metadata is identical,
    // and HEIC's honest "neither" is visibly different from it.
    for (const line of [png, jpeg, heic]) {
      expect(line.trim().length).toBeGreaterThan(0);
    }
    expect(png).toBe(jpeg);
    expect(heic).not.toBe(png);

    // The CTA footnote names the one field that is always removed instead of
    // making a blanket claim about all metadata. Source-level; rendered tests
    // are feature 05's job.
    expect(railSource).toContain("GPS location is always removed");
    expect(railSource).not.toContain(["metadata", "is", "dropped"].join(" "));
  });
});

