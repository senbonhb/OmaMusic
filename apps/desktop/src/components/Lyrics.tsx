import { useEffect, useRef, useState } from "react";
import { request, type Lyrics as Words, type PlayerState } from "../api";
import { useApp } from "../context";
import { reducedMotion } from "../motion";

/** A line lights slightly early, which reads as on time. */
const LEAD_MS = 200;
/** After the listener scrolls, how long before the view follows the song again. */
const HANDS_OFF_MS = 4000;
const OFFLINE = "lyrics-offline";

/** The current track's words over the artwork, the line being sung kept in the middle. */
export function Lyrics({ player }: { player: PlayerState }) {
  const { run } = useApp();
  const path = player.track?.path;
  const [online, setOnline] = useState(() => localStorage.getItem(OFFLINE) !== "true");
  const [result, setResult] = useState<{ path: string; words?: Words; error?: string } | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const heldUntil = useRef(0);
  const [released, setReleased] = useState(0);
  const release = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => {
    if (!path) return;
    let wanted = true;
    setResult(null);
    heldUntil.current = 0;
    request({ cmd: "lyrics", online }).then(
      (r) => {
        if (!wanted) return;
        if (r.lyrics?.path === path) setResult({ path, words: r.lyrics });
        else if (!r.ok) setResult({ path, error: r.message ?? "Could not get lyrics." });
      },
      (e) => wanted && setResult({ path, error: String(e) }),
    );
    return () => {
      wanted = false;
    };
  }, [path, online]);
  useEffect(() => () => clearTimeout(release.current), []);
  // A resized or re-tiled window moves the middle; centre again, even while paused.
  const hasLines = !!result?.words?.lines.length;
  useEffect(() => {
    if (!list.current) return;
    const watch = new ResizeObserver(() => setReleased((n) => n + 1));
    watch.observe(list.current);
    return () => watch.disconnect();
  }, [hasLines]);

  const current = result && result.path === path ? result : null;
  const lines = current?.words?.lines ?? [];
  const at = player.position_ms + LEAD_MS;
  const active = lines.findLastIndex((l) => l.at_ms !== null && l.at_ms <= at);

  // Only this list scrolls; `scrollIntoView` would move the panels around it too.
  useEffect(() => {
    const box = list.current;
    if (!box || Date.now() < heldUntil.current) return;
    const line = box.children[Math.max(active, 0)] as HTMLElement | undefined;
    if (!line) return;
    const offset = line.getBoundingClientRect().top - box.getBoundingClientRect().top;
    const top = lines[0]?.at_ms == null ? 0 : box.scrollTop + offset - (box.clientHeight - line.offsetHeight) / 2;
    box.scrollTo({ top, behavior: reducedMotion() ? "auto" : "smooth" });
  }, [active, current, released]);

  const hold = () => {
    heldUntil.current = Date.now() + HANDS_OFF_MS;
    clearTimeout(release.current);
    release.current = setTimeout(() => setReleased((n) => n + 1), HANDS_OFF_MS);
  };

  const timed = lines[0]?.at_ms != null;
  const message = !current
    ? "Looking for lyrics…"
    : (current.error ??
      (current.words?.instrumental ? "Instrumental" : lines.length ? null : online ? "No lyrics found." : "No lyrics saved for this song."));

  return (
    <div className="lyrics">
      {message ? (
        <p className="dim" role="status">
          {message}
        </p>
      ) : (
        <div className={`lyrics-lines ${timed ? "timed" : ""}`} ref={list} onWheel={hold} onPointerDown={hold} onKeyDown={hold}>
          {lines.map((line, i) =>
            line.at_ms === null ? (
              <p key={i}>{line.text || "\u00a0"}</p>
            ) : (
              <button
                key={i}
                className={i === active ? "current" : ""}
                aria-current={i === active || undefined}
                onClick={() => {
                  heldUntil.current = 0;
                  run({ cmd: "seek", position_ms: line.at_ms });
                }}
              >
                {line.text || "♪"}
              </button>
            ),
          )}
        </div>
      )}
      <label className="dim" title="Sends the song's title, artist, album and length to lrclib.net">
        <input
          type="checkbox"
          checked={online}
          onChange={(e) => {
            localStorage.setItem(OFFLINE, String(!e.target.checked));
            setOnline(e.target.checked);
          }}
        />
        Search LRCLIB online
      </label>
    </div>
  );
}
