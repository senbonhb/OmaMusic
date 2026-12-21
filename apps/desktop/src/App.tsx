import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { currentState, request, type Command, type Library, type PlayerState } from "./api";
import { AppContext } from "./context";
import { uniqueSongs } from "./grouping";
import { type Kind, KindToggle, noneOfKind, ofKind } from "./components/KindToggle";
import { usePresence } from "./motion";
import { PlayButtons, summary } from "./components/Hero";
import { Icon } from "./components/Icon";
import { Sidebar, type Page } from "./components/Sidebar";
import { Transport } from "./components/Transport";
import { TrackTable } from "./components/TrackTable";
import { Albums } from "./views/Albums";
import { Artists } from "./views/Artists";
import { Discover } from "./views/Discover";
import { Folders } from "./views/Folders";
import { NowPlaying } from "./views/NowPlaying";
import { PlaylistView } from "./views/Playlists";
import { Queue } from "./views/Queue";

const EMPTY: Library = { folders: [], tracks: [], playlists: [] };

export default function App() {
  const [player, setPlayer] = useState<PlayerState | null>(null);
  const [library, setLibrary] = useState<Library>(EMPTY);
  const [page, setPage] = useState<Page>("Albums");
  /** The album or artist opened within its section. */
  const [open, setOpen] = useState<string | null>(null);
  const [nowPlaying, setNowPlaying] = useState(false);
  const [queueOpen, setQueueOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);
  // Each section and playlist remembers its own choice.
  const [kinds, setKinds] = useState<Record<string, Kind>>({});
  const playingPanel = usePresence(nowPlaying);
  const queuePanel = usePresence(queueOpen);
  // A dismissed notice keeps its text while it leaves.
  const lastMessage = useRef("");
  const noticeBar = usePresence(!!(notice ?? (player?.error === dismissed ? null : player?.error)));
  // Read by the key handler without re-binding it on every position update.
  const position = useRef(0);
  position.current = player?.position_ms ?? 0;

  useEffect(() => {
    let alive = true;
    const unlisten = listen<PlayerState | null>("player", (e) => setPlayer(e.payload));
    // Subscribe first, then ask for whatever was already sent.
    unlisten.then(async () => {
      const state = await currentState();
      if (alive && state) setPlayer((old) => old ?? state);
    });
    return () => {
      alive = false;
      unlisten.then((stop) => stop());
    };
  }, []);

  const run = useCallback((command: Command) => {
    request(command).then(
      (r) => setNotice(r.message),
      (e) => setNotice(String(e)),
    );
  }, []);

  const libraryRev = player?.library_rev;
  useEffect(() => {
    if (libraryRev === undefined) return;
    request({ cmd: "library" }).then(
      (r) => r.library && setLibrary(r.library),
      (e) => setNotice(String(e)),
    );
  }, [libraryRev]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const typing = !!target.closest("input[type=search], input:not([type]), select");
      if (e.key === "Escape" && target === search.current) {
        setQuery("");
        search.current?.blur();
      }
      if (typing) return;
      if (e.key === "Escape") {
        // Topmost layer first.
        if (document.querySelector(".queue:not(.closing)")) setQueueOpen(false);
        else setNowPlaying(false);
        return;
      }
      if (e.key === "/" || (e.ctrlKey && e.key === "f")) {
        e.preventDefault();
        // The field is inert under Now Playing until the close has rendered.
        flushSync(() => {
          setNowPlaying(false);
          setPage((p) => (p === "Discover" ? "Songs" : p));
        });
        search.current?.focus();
      } else if (e.ctrlKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        e.preventDefault();
        run({ cmd: e.key === "ArrowLeft" ? "prev" : "next" });
      } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && !target.closest("input")) {
        e.preventDefault();
        const step = e.key === "ArrowLeft" ? -5000 : 5000;
        run({ cmd: "seek", position_ms: Math.max(0, position.current + step) });
      } else if (e.code === "Space" && !target.closest("input, button, tr")) {
        // Space keeps its usual meaning on a focused control.
        e.preventDefault();
        run({ cmd: "toggle" });
      }
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [run]);

  const needle = query.trim().toLowerCase();
  const app = useMemo(
    () => player && { player, library, query: needle, run },
    [player, library, needle, run],
  );
  if (!app) return <p className="empty">Connecting to the audio daemon…</p>;

  const matches = library.tracks.filter(
    (t) => !needle || [t.title, t.artist, t.album].some((v) => v?.toLowerCase().includes(needle)),
  );
  const error = app.player.error === dismissed ? null : app.player.error;
  const message = notice ?? error;
  if (message) lastMessage.current = message;
  const list = library.playlists.find((p) => p.id === page);
  // A deleted playlist falls back to the home page.
  const section = typeof page === "number" ? (list ? null : "Albums") : page;
  const kind = kinds[page] ?? "all";
  const shown = matches.filter(ofKind(kind));
  const songs = section === "Songs" ? uniqueSongs(shown) : [];
  const hidden = kind !== "all" && !shown.length && ["Songs", "Albums", "Artists"].includes(section ?? "");
  const detail = (section === "Albums" || section === "Artists") && open !== null;

  const go = (next: Page) => {
    setPage(next);
    setOpen(null);
    setNowPlaying(false);
  };

  return (
    <AppContext.Provider value={app}>
      <div className="shell">
        {/* Kept mounted under Now Playing so it keeps its scroll position. */}
        <div className="browse" inert={nowPlaying}>
          <Sidebar page={section ?? page} onSelect={go} />
          <main>
            <header>
              <div className="title">
                {detail && (
                  <button className="icon" title="Back" aria-label={`Back to ${section}`} onClick={() => setOpen(null)}>
                    <Icon name="back" />
                  </button>
                )}
                <h1>{section ?? "Playlist"}</h1>
              </div>
              {/* Discover searches the network, with its own field. */}
              <div className="filters" hidden={section === "Discover"}>
                {section !== "Folders" && <KindToggle value={kind} onChange={(k) => setKinds({ ...kinds, [page]: k })} />}
                <label className="search">
                  <Icon name="search" />
                  <input
                    type="search"
                    ref={search}
                    placeholder="Search"
                    aria-label="Search the library"
                    value={query}
                    onChange={(e) => {
                      setQuery(e.target.value);
                      // Only these three filter their own contents.
                      if (e.target.value && !["Songs", "Albums", "Artists"].includes(section ?? "")) go("Songs");
                    }}
                  />
                  <kbd>/</kbd>
                </label>
              </div>
            </header>
            <section className="page" key={`${page}/${open}`}>
              {hidden && <p className="empty">{noneOfKind(kind)}</p>}
              {!hidden && section === "Songs" &&
                (library.tracks.length ? (
                  <>
                    <div className="toolbar">
                      <PlayButtons tracks={songs} />
                      <span className="dim">{summary(songs)}</span>
                    </div>
                    <TrackTable tracks={songs} />
                  </>
                ) : (
                  <p className="empty">No music yet. Add a folder under Folders.</p>
                ))}
              {!hidden && section === "Albums" && <Albums tracks={shown} open={open} onOpen={setOpen} />}
              {!hidden && section === "Artists" && <Artists tracks={shown} open={open} onOpen={setOpen} />}
              {section === "Folders" && <Folders />}
              {section === "Discover" && <Discover />}
              {list && <PlaylistView list={list} kind={kind} />}
            </section>
          </main>
        </div>
        {playingPanel.mounted && <NowPlaying closing={playingPanel.closing} onClose={() => setNowPlaying(false)} />}
        {queuePanel.mounted && <Queue closing={queuePanel.closing} onClose={() => setQueueOpen(false)} />}
        {noticeBar.mounted && (
          <div className={`notice ${noticeBar.closing ? "closing" : ""}`} role="status" inert={noticeBar.closing}>
            <span>{lastMessage.current}</span>
            <button onClick={() => (notice ? setNotice(null) : setDismissed(error))}>Dismiss</button>
          </div>
        )}
        <Transport onOpen={() => setNowPlaying(true)} onQueue={() => setQueueOpen((v) => !v)} queueOpen={queueOpen} />
      </div>
    </AppContext.Provider>
  );
}
