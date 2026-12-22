import type { Track } from "../api";
import { useApp } from "../context";
import { Cover } from "./Cover";
import { Icon } from "./Icon";

type Props = {
  title: string;
  detail: string;
  tracks: Track[];
  /** Artwork source; omit for a page without a picture. */
  art?: Track;
  round?: boolean;
  children?: React.ReactNode;
};

function shuffled(ids: number[]) {
  for (let i = ids.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [ids[i], ids[j]] = [ids[j], ids[i]];
  }
  return ids;
}

export function PlayButtons({ tracks }: { tracks: Track[] }) {
  const { run } = useApp();
  const ids = () => tracks.map((t) => t.id);
  return (
    <>
      <button className="pill solid" disabled={!tracks.length} onClick={() => run({ cmd: "play_tracks", ids: ids(), start: 0 })}>
        <Icon name="play" /> Play
      </button>
      <button className="pill" disabled={!tracks.length} onClick={() => run({ cmd: "play_tracks", ids: shuffled(ids()), start: 0 })}>
        <Icon name="shuffle" /> Shuffle
      </button>
    </>
  );
}

export const summary = (tracks: Track[]) => {
  const minutes = Math.round(tracks.reduce((sum, t) => sum + (t.duration_ms ?? 0), 0) / 60000);
  return `${tracks.length} ${tracks.length === 1 ? "song" : "songs"}, ${minutes} min`;
};

/** Heading of an album, artist or playlist page. */
export function Hero({ title, detail, tracks, art, round, children }: Props) {
  return (
    <div className="hero">
      {art && (
        <div className={`hero-art ${round ? "round" : ""}`}>
          <Cover track={art} />
        </div>
      )}
      <div className="hero-text">
        <h2>{title}</h2>
        <p className="dim">{detail}</p>
        <div className="buttons">
          <PlayButtons tracks={tracks} />
          {children}
        </div>
      </div>
    </div>
  );
}
