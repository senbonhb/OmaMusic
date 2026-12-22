import { listen } from "@tauri-apps/api/event";
import { type Dispatch, type RefObject, type SetStateAction, useEffect, useState } from "react";
import { flushSync } from "react-dom";
import { currentState, request, type Command, type Library, type PlayerState } from "./api";
import type { Page } from "./components/Sidebar";

const EMPTY: Library = { folders: [], tracks: [], playlists: [] };

/** The daemon's state, as the window shell passes it on. */
export function usePlayer() {
  const [player, setPlayer] = useState<PlayerState | null>(null);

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

  return player;
}

/** The library, read again whenever the daemon says it changed. */
export function useLibrary(libraryRev: number | undefined, onError: (message: string) => void) {
  const [library, setLibrary] = useState<Library>(EMPTY);

  useEffect(() => {
    if (libraryRev === undefined) return;
    request({ cmd: "library" }).then(
      (r) => r.library && setLibrary(r.library),
      (e) => onError(String(e)),
    );
  }, [libraryRev, onError]);

  return library;
}

interface Shortcuts {
  run: (command: Command) => void;
  search: RefObject<HTMLInputElement | null>;
  /** Where the song is, in milliseconds. */
  position: RefObject<number>;
  setQuery: Dispatch<SetStateAction<string>>;
  setPage: Dispatch<SetStateAction<Page>>;
  setNowPlaying: Dispatch<SetStateAction<boolean>>;
  setQueueOpen: Dispatch<SetStateAction<boolean>>;
}

export function useShortcuts({ run, search, position, setQuery, setPage, setNowPlaying, setQueueOpen }: Shortcuts) {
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
    // The refs and setters never change.
  }, [run]);
}
