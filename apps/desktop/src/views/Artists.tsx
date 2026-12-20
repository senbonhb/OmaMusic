import { albumArtistOf, type Track } from "../api";
import { Cover } from "../components/Cover";
import { Hero, summary } from "../components/Hero";
import { TrackTable } from "../components/TrackTable";

export function Artists({ tracks, open, onOpen }: { tracks: Track[]; open: string | null; onOpen: (name: string) => void }) {
  const byName = new Map<string, Track[]>();
  for (const t of tracks) {
    const name = albumArtistOf(t);
    if (!byName.has(name)) byName.set(name, []);
    byName.get(name)!.push(t);
  }
  const chosen = open === null ? undefined : byName.get(open);

  if (chosen) {
    return (
      <>
        <Hero title={open!} detail={summary(chosen)} tracks={chosen} art={chosen.find((t) => t.art_path) ?? chosen[0]} round />
        <TrackTable tracks={chosen} />
      </>
    );
  }
  if (!byName.size) return <p className="empty">No artists.</p>;
  return (
    <div className="grid">
      {[...byName]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([name, list]) => (
          <button key={name} className="card round" onClick={() => onOpen(name)}>
            <Cover track={list.find((t) => t.art_path)} />
            <strong>{name}</strong>
            <span className="dim">{list.length === 1 ? "1 song" : `${list.length} songs`}</span>
          </button>
        ))}
    </div>
  );
}
