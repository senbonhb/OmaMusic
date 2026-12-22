import { useState } from "react";
import { useApp } from "../context";
import logo from "../logo.svg";
import { Icon, type IconName } from "./Icon";

export const SECTIONS = ["Albums", "Artists", "Songs", "Folders", "Discover"] as const;
const ICONS: Record<(typeof SECTIONS)[number], IconName> = { Albums: "albums", Artists: "artist", Songs: "song", Folders: "folder", Discover: "discover" };

/** A section name, or a playlist's id. */
export type Page = (typeof SECTIONS)[number] | number;

export function Sidebar({ page, onSelect }: { page: Page; onSelect: (page: Page) => void }) {
  const { library, player, run } = useApp();
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");
  const item = (target: Page, icon: IconName, label: string) => (
    <button key={target} className={`item ${page === target ? "active" : ""}`} onClick={() => onSelect(target)}>
      <Icon name={icon} />
      <span>{label}</span>
    </button>
  );

  return (
    <nav>
      <h1>
        <img src={logo} alt="" />
        OmaMusic
      </h1>
      <h6>Library</h6>
      {SECTIONS.map((s) => item(s, ICONS[s], s))}
      <h6>Playlists</h6>
      {library.playlists.map((p) => item(p.id, "list", p.name))}
      {naming ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) run({ cmd: "create_playlist", name });
            setName("");
            setNaming(false);
          }}
        >
          <input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            onBlur={() => !name && setNaming(false)}
            onKeyDown={(e) => e.key === "Escape" && (setName(""), setNaming(false))}
            placeholder="Playlist name"
            aria-label="New playlist name"
          />
        </form>
      ) : (
        <button className="item" onClick={() => setNaming(true)}>
          <Icon name="add" />
          <span>New playlist</span>
        </button>
      )}
      {player.scanning && <p className="dim">Scanning…</p>}
    </nav>
  );
}
