import type { Ref } from "react";
import { IconDrop, IconFiles, IconFolder, IconShield } from "./Icons";

interface Props {
  onPickFiles: () => void;
  onPickFolder: () => void;
  busy: boolean;
  chooseRef: Ref<HTMLButtonElement>;
  containerRef: Ref<HTMLDivElement>;
}

export function DropZone({
  onPickFiles,
  onPickFolder,
  busy,
  chooseRef,
  containerRef,
}: Props) {
  return (
    <div className="dropzone" ref={containerRef} tabIndex={-1}>
      <div className="dropzone-glow" />
      <div className="dropzone-icon">
        <IconDrop size={30} />
      </div>
      <h1>Drop your images here</h1>
      <p className="dropzone-sub">
        HEIC, HEIF, JPEG, PNG, WebP, TIFF, BMP and GIF. Add single files or a whole
        folder &mdash; subfolders included.
      </p>
      <div className="dropzone-actions">
        <button
          className={busy ? "btn" : "btn primary"}
          data-primary={busy ? undefined : "true"}
          onClick={onPickFiles}
          disabled={busy}
          title={busy ? "Wait for the files to finish reading" : undefined}
          ref={chooseRef}
        >
          <IconFiles size={18} />
          Choose images
        </button>
        <button
          className="btn"
          onClick={onPickFolder}
          disabled={busy}
          title={busy ? "Wait for the files to finish reading" : undefined}
        >
          <IconFolder size={18} />
          Choose folder
        </button>
      </div>
      <p className="privacy">
        <IconShield size={15} />
        Nothing is uploaded. Every conversion runs on this machine.
      </p>
    </div>
  );
}
