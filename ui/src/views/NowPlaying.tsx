import { useEffect, useRef, useState } from "react";
import { albumOf, artistOf, artUrl, formatStream, formatTime, hasSound, type PlayerState } from "../api";
import { useApp } from "../context";
import { Cover } from "../components/Cover";
import { Icon } from "../components/Icon";
import { Lyrics } from "../components/Lyrics";
import { QualityBadge } from "../components/QualityBadge";

/** Muted picture slaved to the daemon's clock; the daemon alone makes sound. */
function SyncedVideo({ player, src, poster, onError }: { player: PlayerState; src: string; poster?: string; onError: () => void }) {
  const video = useRef<HTMLVideoElement>(null);

  const sync = () => {
    const v = video.current;
    if (!v) return;
    const target = player.position_ms / 1000;
    const over = Number.isFinite(v.duration) && target >= v.duration;
    if (!over && Math.abs(v.currentTime - target) > 0.15) v.currentTime = target;
    if (player.state === "playing" && !over) v.play().catch(() => {});
    else v.pause();
  };
  useEffect(sync, [player.position_ms, player.state, src]);

  return <video ref={video} className="cover" src={src} poster={poster} muted playsInline onLoadedMetadata={sync} onError={onError} />;
}

export function NowPlaying({ closing, onClose }: { closing: boolean; onClose: () => void }) {
  const { player, run } = useApp();
  const [theater, setTheater] = useState(false);
  const [showLyrics, setShowLyrics] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const { track } = player;
  const playing = track && player.state !== "stopped";

  const src = playing ? track.video_url : null;
  const video = src && src !== failed;
  const art = playing ? artUrl(track) : null;
  const first = (player.queue_index ?? -1) + 1;
  const theaterOn = theater && !!video;
  const lyrics = showLyrics && !theaterOn;

  return (
    <div className={`nowplaying ${theater && video ? "theater" : ""} ${lyrics ? "with-lyrics" : ""} ${closing ? "closing" : ""}`} inert={closing}>
      {/* The blurred artwork tints the page without reading its pixels. */}
      {art && <img className="backdrop" src={art} alt="" />}
      <button className="icon close" title="Close (Esc)" aria-label="Close Now Playing" onClick={onClose}>
        <Icon name="chevron" />
      </button>
      {playing ? (
        <>
          <div className="stage">
            {video ? <SyncedVideo player={player} src={src} poster={art ?? undefined} onError={() => setFailed(src)} /> : <Cover track={track} eager />}
          </div>
          <div className="meta">
            <h2>{track.title}</h2>
            <p>{artistOf(track)}</p>
            <p className="dim">
              {albumOf(track)}
              {track.year ? ` · ${track.year}` : ""}
            </p>
            <code className="dim">{formatStream(track)}</code>
            {hasSound(track) && <QualityBadge tag={track.quality_tag} />}
            <div className="meta-actions">
              {video && (
                <button className="pill" onClick={() => setTheater(!theater)}>
                  {theater ? "Exit theater" : "Theater"}
                </button>
              )}
              {!theaterOn && (
                <button className={`pill ${showLyrics ? "solid" : ""}`} aria-pressed={showLyrics} onClick={() => setShowLyrics(!showLyrics)}>
                  Lyrics
                </button>
              )}
            </div>
            {src && !video && <p className="dim">Video can't be decoded here; showing the cover.</p>}
            {!theater && !lyrics && player.queue.length > first && (
              <>
                <h6>Up next</h6>
                {player.queue.slice(first, first + 4).map((t, i) => (
                  <button key={`${t.id}-${i}`} className="next-row" onClick={() => run({ cmd: "jump", index: first + i })}>
                    <Cover track={t} eager />
                    <span>
                      <strong>{t.title}</strong>
                      <span className="dim">{artistOf(t)}</span>
                    </span>
                    <small className="dim">{formatTime(t.duration_ms)}</small>
                  </button>
                ))}
              </>
            )}
          </div>
          {lyrics && <Lyrics player={player} />}
        </>
      ) : (
        <p className="empty">Nothing playing.</p>
      )}
    </div>
  );
}
