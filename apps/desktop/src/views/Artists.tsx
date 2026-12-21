import type { Track } from "../api";
import { Cover } from "../components/Cover";
import { Hero, summary } from "../components/Hero";
import { TrackTable } from "../components/TrackTable";
import { artists as groupArtists } from "../grouping";

export function Artists({ tracks, open, onOpen }: { tracks: Track[]; open: string | null; onOpen: (key: string) => void }) {
  const artists = groupArtists(tracks);
  const chosen = artists.find((a) => a.key === open);

  if (chosen) {
    return (
      <>
        <Hero
          title={chosen.name}
          detail={summary(chosen.tracks)}
          tracks={chosen.tracks}
          art={chosen.tracks.find((t) => t.art_path) ?? chosen.tracks[0]}
          round
        />
        <TrackTable tracks={chosen.tracks} />
      </>
    );
  }
  if (!artists.length) return <p className="empty">No artists.</p>;
  return (
    <div className="grid">
      {artists.map((artist) => (
        <button key={artist.key} className="card round" onClick={() => onOpen(artist.key)}>
          <Cover track={artist.tracks.find((t) => t.art_path)} />
          <strong>{artist.name}</strong>
          <span className="dim">{artist.tracks.length === 1 ? "1 song" : `${artist.tracks.length} songs`}</span>
        </button>
      ))}
    </div>
  );
}
