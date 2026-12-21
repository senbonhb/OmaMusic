import type { Track } from "../api";

export type Kind = "all" | "video" | "flac";

const LABELS: Record<Kind, string> = { all: "All", video: "Video", flac: "FLAC" };

export const ofKind = (kind: Kind) => (t: Track) => (kind === "video" ? t.has_video : kind === "flac" ? t.codec === "flac" : true);

/** What an empty section says when the toggle is what emptied it. */
export const noneOfKind = (kind: Kind) => (kind === "video" ? "No videos here." : "No FLAC files here.");

export function KindToggle({ value, onChange }: { value: Kind; onChange: (kind: Kind) => void }) {
  return (
    <div className="kinds" role="group" aria-label="Show">
      {(Object.keys(LABELS) as Kind[]).map((kind) => (
        <button key={kind} aria-pressed={kind === value} onClick={() => onChange(kind)}>
          {LABELS[kind]}
        </button>
      ))}
    </div>
  );
}
