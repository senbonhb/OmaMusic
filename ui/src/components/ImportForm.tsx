import { useState } from "react";
import type { ImportStatus } from "../api";
import { useApp } from "../context";

function progress({ running, name, done, total, failed, error }: ImportStatus) {
  if (running) return total ? `${name} · ${done} of ${total}` : "Reading the link…";
  if (error) return error;
  const saved = done - failed.length;
  return `${name}: ${saved} of ${total} ${total === 1 ? "song" : "songs"} in your library`;
}

/** Saves the songs behind a YouTube or Spotify link into the music folder. */
export function ImportForm() {
  const { player, run } = useApp();
  const [url, setUrl] = useState("");
  const status = player.import;

  return (
    <div className="import">
      <form
        className="toolbar"
        onSubmit={(e) => {
          e.preventDefault();
          run({ cmd: "import", url });
        }}
      >
        <input
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="Paste a YouTube or Spotify link"
          aria-label="YouTube or Spotify link"
        />
        <button className="pill" disabled={!url.trim() || status?.running}>
          Import
        </button>
      </form>
      {status && (
        <div className="toolbar" role="status">
          <span className="dim">{progress(status)}</span>
          {status.running && (
            <button className="pill" onClick={() => run({ cmd: "cancel_import" })}>
              Cancel
            </button>
          )}
        </div>
      )}
      {status?.note && <p className="dim">{status.note}</p>}
      {!!status?.failed.length && (
        <ul className="skipped dim">
          {status.failed.map((line, i) => (
            <li key={i}>Skipped {line}</li>
          ))}
        </ul>
      )}
      <p className="hint dim">Audio comes from YouTube as AAC, not lossless. Import only music you have the right to copy.</p>
    </div>
  );
}
