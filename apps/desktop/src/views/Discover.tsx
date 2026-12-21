import { useEffect, useState } from "react";
import { formatTime, request, type Download, type Folder, type RemoteFile } from "../api";
import { useApp } from "../context";
import { Icon } from "../components/Icon";

const size = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`;

const quality = (f: RemoteFile) =>
  [f.bit_depth && `${f.bit_depth}-bit`, f.sample_rate && `${f.sample_rate / 1000} kHz`].filter(Boolean).join(" / ");

function progress({ state, done, size: total, note }: Download) {
  if (state === "done") return "In your library";
  if (state === "failed") return note ?? "Failed";
  return state === "queued" ? "Waiting" : `${Math.floor((done / total) * 100)}%`;
}

/** A song's name without its track number and extension. */
const songName = (file: string) => file.replace(/\.flac$/i, "").replace(/^\d{1,3}\s*[-._)]\s*/, "");

/** A folder with one match stands for that song. */
const titleOf = (folder: Folder) => (folder.files.length === 1 ? songName(folder.files[0].name) : folder.name);

/** Drawn from the name, so that each tile is told apart at a glance. */
function Tile({ name }: { name: string }) {
  const hue = [...name].reduce((sum, c) => (sum * 31 + c.codePointAt(0)!) % 360, 7);
  const initials = (name.match(/[\p{L}\p{N}]+/gu) ?? []).slice(0, 2).map((w) => [...w][0]);
  return (
    <div
      className="cover tile"
      aria-hidden="true"
      style={{ background: `linear-gradient(135deg, hsl(${hue} 55% 38%), hsl(${(hue + 50) % 360} 60% 18%))` }}
    >
      {initials.join("")}
    </div>
  );
}

const about = (folder: Folder) =>
  `${quality(folder.files[0]) || "quality not stated"} · ${folder.user} · ${folder.free ? "free now" : "has a queue"}`;

// The earliest id stays put while more files arrive.
const keyOf = (folder: Folder) => Math.min(...folder.files.map((f) => f.id));

function Files({ files, download }: { files: RemoteFile[]; download: (files: RemoteFile[]) => void }) {
  return (
    <ul>
      {files.map((f) => (
        <li key={f.id}>
          <span>{f.name}</span>
          <span className="dim">{quality(f)}</span>
          <span className="dim">{f.seconds != null && formatTime(f.seconds * 1000)}</span>
          <span className="dim">{size(f.size)}</span>
          <button className="icon" title="Download" aria-label={`Download ${f.name}`} onClick={() => download([f])}>
            <Icon name="down" />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** FLAC from Soulseek: the switch, a search, and what is being downloaded. */
export function Discover() {
  const { player, run } = useApp();
  const status = player.discover;
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Folder[]>([]);
  const [grid, setGrid] = useState(() => localStorage.getItem("discover-view") === "grid");
  const [open, setOpen] = useState<number | null>(null);
  const opened = grid ? found.find((folder) => keyOf(folder) === open) : undefined;
  const view = (next: boolean) => {
    localStorage.setItem("discover-view", next ? "grid" : "list");
    setGrid(next);
    setOpen(null);
  };

  const rev = status?.results_rev;
  useEffect(() => {
    let alive = true;
    if (rev === undefined) setFound([]);
    else request({ cmd: "discover_results" }).then((r) => alive && setFound(r.found ?? []));
    return () => {
      alive = false;
    };
  }, [rev]);

  const download = (files: RemoteFile[]) => run({ cmd: "discover_download", ids: files.map((f) => f.id) });

  return (
    <div className="discover">
      <label className="switch">
        <input type="checkbox" checked={!!status} onChange={(e) => run({ cmd: "discover", enabled: e.target.checked })} />
        Soulseek FLAC downloads
      </label>
      <p className="dim">
        Soulseek is peer to peer: other users see your IP address and can download what you share. Results do not say what
        is free to copy, so check a release&rsquo;s licence before you download or share it.
      </p>
      {status && (
        <>
          <p className="dim" role="status">
            {status.error ??
              (status.ready
                ? `Signed in as ${status.username}. Sharing ${status.shared_files} ${status.shared_files === 1 ? "file" : "files"} from ${status.shared_folder}`
                : "Connecting…")}
          </p>
          <form
            className="toolbar"
            onSubmit={(e) => {
              e.preventDefault();
              run({ cmd: "discover_search", query });
            }}
          >
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Artist, album or song"
              aria-label="Search Soulseek"
            />
            <button className="pill solid" disabled={!status.ready || !query.trim()}>
              <Icon name="search" /> Search
            </button>
            {status.searching && <span className="dim">Searching…</span>}
          </form>
          {!!status.downloads.length && (
            <ul className="downloads">
              {status.downloads.map((d) => (
                <li key={d.id}>
                  <span>{d.name}</span>
                  {d.state === "downloading" && <progress value={d.done} max={d.size} aria-label={d.name} />}
                  <span className="dim">{progress(d)}</span>
                  <button
                    className="icon"
                    title={d.state === "queued" || d.state === "downloading" ? "Cancel" : "Clear"}
                    aria-label={`${d.state === "queued" || d.state === "downloading" ? "Cancel" : "Clear"} ${d.name}`}
                    onClick={() => run({ cmd: "discover_cancel", id: d.id })}
                  >
                    <Icon name="remove" />
                  </button>
                </li>
              ))}
            </ul>
          )}
          {!!found.length && (
            <div className="toolbar views">
              {opened && (
                <button className="pill" onClick={() => setOpen(null)}>
                  <Icon name="back" /> All results
                </button>
              )}
              <div className="kinds" role="group" aria-label="Result view">
                <button aria-pressed={!grid} onClick={() => view(false)}>
                  List
                </button>
                <button aria-pressed={grid} onClick={() => view(true)}>
                  Grid
                </button>
              </div>
            </div>
          )}
          {!grid &&
            found.map((folder) => (
              <details key={keyOf(folder)}>
                <summary>
                  <div>
                    <strong>{folder.name}</strong>
                    <span className="dim">
                      {folder.files.length} FLAC · {size(folder.files.reduce((sum, f) => sum + f.size, 0))} ·{" "}
                      {about(folder)}
                    </span>
                  </div>
                  <button
                    className="pill"
                    onClick={(e) => {
                      // Not also opening or closing the folder.
                      e.preventDefault();
                      download(folder.files);
                    }}
                  >
                    Download all
                  </button>
                </summary>
                <Files files={folder.files} download={download} />
              </details>
            ))}
          {opened && (
            <>
              <div className="toolbar opened">
                <div>
                  <h2>{titleOf(opened)}</h2>
                  <span className="dim">{about(opened)}</span>
                </div>
                <button className="pill solid" onClick={() => download(opened.files)}>
                  <Icon name="down" /> {opened.files.length === 1 ? "Download" : "Download all"}
                </button>
              </div>
              <Files files={opened.files} download={download} />
            </>
          )}
          {grid && !opened && (
            <div className="grid">
              {found.map((folder) => (
                <button
                  key={keyOf(folder)}
                  className={`card ${folder.files.length === 1 ? "round" : ""}`}
                  title={about(folder)}
                  onClick={() => setOpen(keyOf(folder))}
                >
                  <Tile name={titleOf(folder)} />
                  <strong>{titleOf(folder)}</strong>
                  <span className="dim">
                    {folder.files.length === 1 ? "1 song" : `${folder.files.length} songs`} · {folder.user}
                  </span>
                </button>
              ))}
            </div>
          )}
          {!found.length && status.ready && !status.searching && !!status.results_rev && (
            <p className="empty">No FLAC found. Try fewer words.</p>
          )}
        </>
      )}
    </div>
  );
}
