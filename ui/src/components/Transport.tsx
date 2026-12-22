import { useEffect, useState } from "react";
import { artistOf, formatTime, hasSound } from "../api";
import { useApp } from "../context";
import { Cover } from "./Cover";
import { Icon } from "./Icon";
import { QualityBadge } from "./QualityBadge";

const fill = (value: number, max: number) =>
  ({ "--fill": `${max ? (value / max) * 100 : 0}%` }) as React.CSSProperties;

type Props = { onOpen: () => void; onQueue: () => void; queueOpen: boolean };

export function Transport({ onOpen, onQueue, queueOpen }: Props) {
  const { player, run } = useApp();
  const { track, state } = player;
  // While dragging, show the thumb where the pointer is, not where the audio is.
  const [drag, setDrag] = useState<number | null>(null);
  // Keep showing the requested spot until the daemon reports it, so the thumb
  // does not jump back for a moment.
  const [sought, setSought] = useState<number | null>(null);
  const position = drag ?? sought ?? player.position_ms;
  useEffect(() => setSought(null), [player.position_ms, track?.path]);

  const commit = () => {
    if (drag !== null) {
      run({ cmd: "seek", position_ms: drag });
      setSought(drag);
    }
    setDrag(null);
  };
  const empty = player.queue.length === 0;

  return (
    <footer>
      <button className="now" onClick={onOpen} disabled={!track} title="Now Playing">
        <Cover track={track} />
        <span>
          <strong>{track?.title ?? "Nothing playing"}</strong>
          <span className="dim">{track && artistOf(track)}</span>
        </span>
      </button>
      <div className="mid">
        <div className="controls">
          <button className="icon" title="Previous (Ctrl+←)" aria-label="Previous" disabled={empty} onClick={() => run({ cmd: "prev" })}>
            <Icon name="prev" />
          </button>
          <button
            className="primary"
            title={state === "playing" ? "Pause (Space)" : "Play (Space)"}
            aria-label={state === "playing" ? "Pause" : "Play"}
            disabled={empty}
            onClick={() => run({ cmd: "toggle" })}
          >
            <Icon name={state === "playing" ? "pause" : "play"} />
          </button>
          <button className="icon" title="Next (Ctrl+→)" aria-label="Next" disabled={empty} onClick={() => run({ cmd: "next" })}>
            <Icon name="next" />
          </button>
        </div>
        <div className="seek">
          <span>{formatTime(position)}</span>
          <input
            type="range"
            aria-label="Seek"
            min={0}
            max={track?.duration_ms ?? 0}
            value={position}
            style={fill(position, track?.duration_ms ?? 0)}
            disabled={state === "stopped"}
            onChange={(e) => setDrag(Number(e.target.value))}
            onPointerUp={commit}
            onKeyUp={commit}
          />
          <span>{formatTime(track?.duration_ms)}</span>
        </div>
      </div>
      <div className="side">
        {track && state !== "stopped" && hasSound(track) && <QualityBadge tag={track.quality_tag} />}
        <label className="exact" title="Bypass software volume">
          <input
            type="checkbox"
            checked={player.bit_perfect}
            onChange={(e) => run({ cmd: "set_bit_perfect", enabled: e.target.checked })}
          />
          Bit-perfect
        </label>
        <label className="volume" title="Volume">
          <Icon name="volume" />
          <input
            type="range"
            aria-label="Volume"
            min={0}
            max={100}
            value={Math.round(player.volume * 100)}
            style={fill(player.volume, 1)}
            disabled={player.bit_perfect}
            onChange={(e) => run({ cmd: "set_volume", volume: Number(e.target.value) / 100 })}
          />
        </label>
        <button className={`icon ${queueOpen ? "on" : ""}`} title="Queue" aria-label="Queue" aria-pressed={queueOpen} onClick={onQueue}>
          <Icon name="list" />
        </button>
      </div>
    </footer>
  );
}
