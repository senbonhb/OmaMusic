import type { Playlist, Track } from "../api";
import { useApp } from "../context";
import { ConfirmButton } from "../components/ConfirmButton";
import { Hero, summary } from "../components/Hero";
import { Icon } from "../components/Icon";
import { TrackTable } from "../components/TrackTable";

export function PlaylistView({ list }: { list: Playlist }) {
  const { library, run } = useApp();
  const byId = new Map(library.tracks.map((t) => [t.id, t]));
  // Entries whose track has gone are already dropped by the database.
  const tracks = list.track_ids.map((id) => byId.get(id)).filter((t): t is Track => !!t);

  const save = (track_ids: number[]) => run({ cmd: "set_playlist", id: list.id, track_ids });
  const move = (from: number, to: number) => {
    const ids = tracks.map((t) => t.id);
    ids.splice(to, 0, ...ids.splice(from, 1));
    save(ids);
  };

  return (
    <>
      <Hero title={list.name} detail={summary(tracks)} tracks={tracks} art={tracks.find((t) => t.art_path) ?? tracks[0]}>
        <ConfirmButton key={list.id} label="Delete playlist" onConfirm={() => run({ cmd: "delete_playlist", id: list.id })} />
      </Hero>
      {tracks.length ? (
        <TrackTable
          tracks={tracks}
          actions={(t, i) => (
            <>
              <button className="icon" aria-label={`Move ${t.title} up`} disabled={i === 0} onClick={() => move(i, i - 1)}>
                <Icon name="up" />
              </button>
              <button
                className="icon"
                aria-label={`Move ${t.title} down`}
                disabled={i === tracks.length - 1}
                onClick={() => move(i, i + 1)}
              >
                <Icon name="down" />
              </button>
              <button className="icon" aria-label={`Remove ${t.title}`} onClick={() => save(tracks.filter((_, j) => j !== i).map((x) => x.id))}>
                <Icon name="remove" />
              </button>
            </>
          )}
        />
      ) : (
        <p className="empty">Empty. Add songs with the ⋯ menu on any song.</p>
      )}
    </>
  );
}
