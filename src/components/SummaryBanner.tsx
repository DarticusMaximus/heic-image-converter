import type { Ref } from "react";
import { summarizeFailures } from "../errors";
import { formatBytes } from "../format";
import type { Summary } from "../types";
import { IconAlert, IconCheck, IconReveal, IconX } from "./Icons";

interface Props {
  summary: Summary;
  failedFiles: { error: string | null }[];
  onReveal: (path: string) => void;
  onDismiss: () => void;
  showResultsPrimary: boolean;
  showResultsRef: Ref<HTMLButtonElement>;
}

export function SummaryBanner({
  summary,
  failedFiles,
  onReveal,
  onDismiss,
  showResultsPrimary,
  showResultsRef,
}: Props) {
  const failed = summary.failed > 0;
  const cancelled = summary.cancelled;
  const tone = failed ? "warn" : cancelled ? "muted" : "ok";

  const title = cancelled
    ? `Cancelled after ${summary.converted} ${summary.converted === 1 ? "image" : "images"}`
    : failed
      ? `${summary.converted} converted, ${summary.failed} failed`
      : `${summary.converted} ${summary.converted === 1 ? "image" : "images"} converted`;

  const detail = cancelled
    ? "The images already written are safe."
    : `${formatBytes(summary.outputBytes)} written${
        summary.inputBytes > 0 && summary.outputBytes > 0
          ? ` · from ${formatBytes(summary.inputBytes)}`
          : ""
      }${failed ? " · open a failed row's Details for the technical message" : ""}`;

  const failureSummary = failed
    ? summarizeFailures(failedFiles.map((file) => file.error))
    : null;

  return (
    <div className={`banner ${tone}`} role="status">
      <div className="banner-icon">{failed ? <IconAlert size={18} /> : <IconCheck size={18} />}</div>
      <div className="banner-text">
        <strong>{title}</strong>
        <span>{detail}</span>
        {failed && failureSummary && (
          <span className="banner-advice">
            {failureSummary.message} {failureSummary.advice}
          </span>
        )}
      </div>
      {summary.firstOutput && (
        <button
          className={showResultsPrimary ? "btn small primary" : "btn small"}
          data-primary={showResultsPrimary ? "true" : undefined}
          onClick={() => onReveal(summary.firstOutput!)}
          ref={showResultsRef}
        >
          <IconReveal size={14} />
          Show results
        </button>
      )}
      <button className="icon-btn" onClick={onDismiss} title="Dismiss">
        <IconX size={15} />
      </button>
    </div>
  );
}
