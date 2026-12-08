import type {
  ConversionOutcome,
  EstimateResult,
  FileOutcome,
  ScanResult,
  SkippedFile,
  SourceFile,
} from "../types";

const DEFAULT_BYTES = 250_000;
const DEFAULT_WIDTH = 1600;
const DEFAULT_HEIGHT = 1200;
const DEFAULT_OUTPUT_BYTES = 1_048_576;
const ESTIMATED_BYTES_PER_ITEM = 629_146;

function nameOf(path: string): string {
  const segment = path.split(/[\\/]/).pop();
  return segment ?? path;
}

function kindOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot === -1 ? "" : name.slice(dot + 1).toLowerCase();
}

export function sourceFile(path: string, overrides?: Partial<SourceFile>): SourceFile {
  const name = nameOf(path);
  return {
    id: path,
    path,
    name,
    kind: kindOf(name),
    bytes: DEFAULT_BYTES,
    width: DEFAULT_WIDTH,
    height: DEFAULT_HEIGHT,
    root: null,
    relative: null,
    ...overrides,
  };
}

export function scanResult(
  paths: string[],
  skipped: SkippedFile[] = [],
  truncated = false,
): ScanResult {
  return { files: paths.map((path) => sourceFile(path)), skipped, truncated };
}

export function estimateResult(items: { path: string }[]): EstimateResult {
  return {
    bytesPerPixel: 0.05,
    estimatedTotalBytes: items.length * ESTIMATED_BYTES_PER_ITEM,
    totalPixels: items.length * DEFAULT_WIDTH * DEFAULT_HEIGHT,
    sampled: items.length,
    samples: [],
    items: items.map((item) => ({
      path: item.path,
      estimatedBytes: ESTIMATED_BYTES_PER_ITEM,
    })),
  };
}

export function converted(
  path: string,
  outputPath: string,
  outputBytes = DEFAULT_OUTPUT_BYTES,
): FileOutcome {
  return {
    path,
    outputPath,
    outputBytes,
    inputBytes: DEFAULT_BYTES,
    width: DEFAULT_WIDTH,
    height: DEFAULT_HEIGHT,
    error: null,
    cancelled: false,
  };
}

export function failed(path: string, error: string): FileOutcome {
  return {
    path,
    outputPath: null,
    outputBytes: null,
    inputBytes: DEFAULT_BYTES,
    width: null,
    height: null,
    error,
    cancelled: false,
  };
}

export function cancelled(path: string): FileOutcome {
  return {
    path,
    outputPath: null,
    outputBytes: null,
    inputBytes: DEFAULT_BYTES,
    width: null,
    height: null,
    error: null,
    cancelled: true,
  };
}

export function conversion(results: FileOutcome[], cancelled = false): ConversionOutcome {
  return { results, cancelled };
}
