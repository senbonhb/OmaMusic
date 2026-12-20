import { albumArtistOf, albumOf, type Track } from "../api";
import { Cover } from "../components/Cover";
import { Hero, summary } from "../components/Hero";
import { TrackTable } from "../components/TrackTable";

export function groupAlbums(tracks: Track[]) {
  const albums = new Map<string, Track[]>();
  for (const t of tracks) {
    const key = `${albumArtistOf(t)}\u0000${albumOf(t)}`;
    albums.set(key, [...(albums.get(key) ?? []), t]);
  }
  return [...albums];
}

export function Albums({ tracks, open, onOpen }: { tracks: Track[]; open: string | null; onOpen: (key: string) => void }) {
  const albums = groupAlbums(tracks);
  const chosen = albums.find(([key]) => key === open)?.[1];

  if (chosen) {
    const year = chosen[0].year ? `${chosen[0].year} · ` : "";
    return (
      <>
        <Hero
          title={albumOf(chosen[0])}
          detail={`${albumArtistOf(chosen[0])} · ${year}${summary(chosen)}`}
          tracks={chosen}
          art={chosen.find((t) => t.art_path) ?? chosen[0]}
        />
        <TrackTable tracks={chosen} albumOrder />
      </>
    );
  }
  if (!albums.length) return <p className="empty">No albums. Add a folder under Folders.</p>;
  return (
    <div className="grid">
      {albums.map(([key, list]) => (
        <button key={key} className="card" onClick={() => onOpen(key)}>
          <Cover track={list.find((t) => t.art_path)} />
          <strong>{albumOf(list[0])}</strong>
          <span className="dim">{albumArtistOf(list[0])}</span>
        </button>
      ))}
    </div>
  );
}
