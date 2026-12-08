import { memo, useEffect, useRef } from "react";
import { explainFailure } from "../errors";
import { formatBytes } from "../format";
import type { FileItem } from "../types";
import {
  IconAlert,
  IconCheck,
  IconFiles,
  IconFolderPlus,
  IconImage,
  IconReveal,
  IconX,
  Spinner,
} from "./Icons";

interface Props {
  files: FileItem[];
  thumbs: Record<string, string>;
  estimateFor: (file: FileItem) => number | null;
  totalBytes: number;
  scanning: boolean;
  busy: boolean;
  onPickFiles: () => void;
  onPickFolder: () => void;
  onClear: () => void;
  onRemove: (path: string) => void;
  onReveal: (path: string) => void;
  onVisible: (path: string) => void;
}

export function FileList({
  files,
  thumbs,
  estimateFor,
  totalBytes,
  scanning,
  busy,
  onPickFiles,
  onPickFolder,
  onClear,
  onRemove,
  onReveal,
  onVisible,
}: Props) {
  return (
    <section className="file-list" aria-label="Selected images">
      <header className="list-header">
        <div className="list-summary">
          <strong>
            {files.length} {files.length === 1 ? "image" : "images"}
          </strong>
          <span>{formatBytes(totalBytes)}</span>
          {scanning && (
            <span className="scanning">
              <Spinner size={13} /> reading…
            </span>
          )}
        </div>
        <div className="list-actions">
          <button
            className="btn small"
            onClick={onPickFiles}
            disabled={busy}
            title={busy ? "Wait for the conversion to finish" : undefined}
          >
            <IconFiles size={15} />
            Add images
          </button>
          <button
            className="btn small"
            onClick={onPickFolder}
            disabled={busy}
            title={busy ? "Wait for the conversion to finish" : undefined}
          >
            <IconFolderPlus size={15} />
            Add folder
          </button>
          <button
            className="btn small ghost"
            onClick={onClear}
            disabled={busy}
            title={busy ? "Wait for the conversion to finish" : undefined}
          >
            Clear
          </button>
        </div>
      </header>

      <div className="rows">
        {files.map((file) => (
          <FileRow
            key={file.id}
            file={file}
            thumb={thumbs[file.path]}
            estimate={file.status === "pending" ? estimateFor(file) : null}
            busy={busy}
            onRemove={onRemove}
            onReveal={onReveal}
            onVisible={onVisible}
          />
        ))}
      </div>
    </section>
  );
}

interface RowProps {
  file: FileItem;
  thumb: string | undefined;
  estimate: number | null;
  busy: boolean;
  onRemove: (path: string) => void;
  onReveal: (path: string) => void;
  onVisible: (path: string) => void;
}

const FileRow = memo(function FileRow({
  file,
  thumb,
  estimate,
  busy,
  onRemove,
  onReveal,
  onVisible,
}: RowProps) {
  const rowRef = useRef<HTMLDivElement | null>(null);
  const reported = useRef(false);

  // §6b: one observer per row, 200 px ahead of the viewport. It reports once
  // and disconnects; without `IntersectionObserver` it reports immediately, so
  // the list degrades to eager thumbnails instead of showing none.
  useEffect(() => {
    const node = rowRef.current;
    if (!node) return;
    const report = () => {
      if (reported.current) return;
      reported.current = true;
      onVisible(file.path);
    };
    if (typeof IntersectionObserver === "undefined") {
      report();
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            report();
            observer.disconnect();
            return;
          }
        }
      },
      { rootMargin: "200px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [file.path, onVisible]);

  const dimensions =
    file.width != null && file.height != null
      ? `${file.width} × ${file.height}`
      : "unknown size";
  const meta = [file.kind.toUpperCase(), dimensions, formatBytes(file.bytes)].join(" · ");
  const failure = file.error ? explainFailure(file.error) : null;

  return (
    <div ref={rowRef} className={`row ${file.status}`} data-path={file.path}>
      <div className="thumb">
        {thumb ? (
          <img src={thumb} alt="" width={44} height={44} draggable={false} />
        ) : (
          <IconImage size={19} />
        )}
      </div>

      <div className="row-main">
        <div className="row-name" title={file.path}>
          {file.name}
        </div>
        <div className="row-meta">{meta}</div>
        {failure && (
          <div className="row-error">
            <div className="row-error-message">{failure.message}</div>
            <div className="row-error-advice">{failure.advice}</div>
            {failure.detail && (
              <div className="row-error-detail">
                <details>
                  <summary>Details</summary>
                  <code>{failure.detail}</code>
                </details>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="row-status">
        {file.status === "converting" && (
          <span className="status working">
            <Spinner size={14} /> Converting
          </span>
        )}
        {file.status === "done" && file.result && (
          <span className="status done" title={file.result.path}>
            <IconCheck size={15} /> {formatBytes(file.result.bytes)}
          </span>
        )}
        {file.status === "error" && (
          <span className="status failed">
            <IconAlert size={15} /> Failed
          </span>
        )}
        {file.status === "cancelled" && <span className="status skipped">Skipped</span>}
        {file.status === "pending" && (
          <span className="status estimate">
            {estimate != null ? `≈ ${formatBytes(estimate)}` : "—"}
          </span>
        )}
      </div>

      <div className="row-tools">
        {file.status === "done" && file.result && (
          <button
            className="icon-btn"
            title="Show in folder"
            onClick={() => onReveal(file.result!.path)}
          >
            <IconReveal size={15} />
          </button>
        )}
        <button
          className="icon-btn"
          title={busy ? "Wait for the conversion to finish" : "Remove from list"}
          disabled={busy}
          onClick={() => onRemove(file.path)}
          data-remove-for={file.path}
        >
          <IconX size={15} />
        </button>
      </div>
    </div>
  );
});
