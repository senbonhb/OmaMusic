import type { Track } from "../api";
import { Cover } from "../components/Cover";
import { Hero, summary } from "../components/Hero";
import { TrackTable } from "../components/TrackTable";
import { albums as groupAlbums } from "../grouping";

export function Albums({ tracks, open, onOpen }: { tracks: Track[]; open: string | null; onOpen: (key: string) => void }) {
  const albums = groupAlbums(tracks);
  const chosen = albums.find((a) => a.key === open);

  if (chosen) {
    const year = chosen.tracks[0].year ? `${chosen.tracks[0].year} · ` : "";
    return (
      <>
        <Hero
          title={chosen.name}
          detail={`${chosen.artist} · ${year}${summary(chosen.tracks)}`}
          tracks={chosen.tracks}
          art={chosen.tracks.find((t) => t.art_path) ?? chosen.tracks[0]}
        />
        <TrackTable tracks={chosen.tracks} albumOrder />
      </>
    );
  }
  if (!albums.length) return <p className="empty">No albums. Add a folder under Folders.</p>;
  return (
    <div className="grid">
      {albums.map((album) => (
        <button key={album.key} className="card" onClick={() => onOpen(album.key)}>
          <Cover track={album.tracks.find((t) => t.art_path)} />
          <strong>{album.name}</strong>
          <span className="dim">{album.artist}</span>
        </button>
      ))}
    </div>
  );
}
