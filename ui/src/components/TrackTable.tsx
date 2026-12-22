import { artistOf, albumOf, formatTime, type Track } from "../api";
import { useApp } from "../context";
import { sameSong } from "../grouping";
import { Cover } from "./Cover";
import { Icon } from "./Icon";

type Props = {
  tracks: Track[];
  /** Extra buttons for one row. */
  actions?: (track: Track, index: number) => React.ReactNode;
  /** Defaults to playing this list from the chosen row. */
  onPlay?: (index: number) => void;
  currentIndex?: number | null;
  /** Show album track numbers instead of list positions. */
  albumOrder?: boolean;
};

export function TrackTable({ tracks, actions, onPlay, currentIndex, albumOrder }: Props) {
  const { player, library, run } = useApp();
  const play = onPlay ?? ((start: number) => run({ cmd: "play_tracks", ids: tracks.map((t) => t.id), start }));

  if (!tracks.length) return <p className="empty">Nothing here.</p>;
  return (
    <table className="tracks">
      <thead className="sr-only">
        <tr>
          <th className="index">#</th>
          <th>Title</th>
          <th className="album">Album</th>
          <th className="actions">Actions</th>
          <th className="time">Time</th>
        </tr>
      </thead>
      <tbody>
        {tracks.map((t, i) => {
          // Another copy of the playing song counts: a list may show a different one.
          const current =
            currentIndex === undefined ? !!player.track && sameSong(player.track, t) : currentIndex === i;
          return (
            <tr
              key={`${t.id}-${i}`}
              tabIndex={0}
              className={current ? "current" : ""}
              onDoubleClick={() => play(i)}
              onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && play(i)}
            >
              <td className="index">
                <button className="play icon" title={current && player.state === "playing" ? "Pause" : "Play"} aria-label={`${current && player.state === "playing" ? "Pause" : "Play"} ${t.title}`} onClick={() => (current && player.state !== "stopped" ? run({ cmd: "toggle" }) : play(i))}>
                  <span className="n">{(albumOrder && t.track_no) || i + 1}</span>
                  <Icon name={current && player.state === "playing" ? "pause" : "play"} />
                </button>
              </td>
              <td>
                <div className="song">
                  <Cover track={t} />
                  <div>
                    <strong>{t.title}</strong>
                    <span className="dim">
                      {artistOf(t)}
                      {t.has_video && " · video"}
                    </span>
                  </div>
                </div>
              </td>
              <td className="album dim">{albumOf(t)}</td>
              <td className="actions" onDoubleClick={(e) => e.stopPropagation()}>
                {actions ? (
                  actions(t, i)
                ) : (
                  <>
                    <button
                      className="icon"
                      title="Add to queue"
                      aria-label={`Add ${t.title} to queue`}
                      onClick={() => run({ cmd: "enqueue_tracks", ids: [t.id] })}
                    >
                      <Icon name="add" />
                    </button>
                    {player.discover && t.codec === "flac" && (
                      <button
                        className="icon"
                        title="Share on Soulseek"
                        aria-label={`Share ${t.title} on Soulseek`}
                        onClick={() => run({ cmd: "share", id: t.id })}
                      >
                        <Icon name="share" />
                      </button>
                    )}
                    <select
                        aria-label={`Add ${t.title} to playlist`}
                        value=""
                        onChange={(e) => {
                          const list = library.playlists.find((p) => p.id === Number(e.target.value));
                          if (list) run({ cmd: "set_playlist", id: list.id, track_ids: [...list.track_ids, t.id] });
                        }}
                      >
                        <option value="">⋯</option>
                        {!library.playlists.length && <option disabled>Create a playlist under Playlists</option>}
                        {library.playlists.map((p) => (
                          <option key={p.id} value={p.id}>
                            Add to {p.name}
                          </option>
                        ))}
                      </select>
                  </>
                )}
              </td>
              <td className="time dim">{formatTime(t.duration_ms)}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
