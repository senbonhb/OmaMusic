import { useState } from "react";
import { useApp } from "../context";
import { Downloads } from "../components/Downloads";
import { Icon } from "../components/Icon";
import { SearchResults } from "../components/SearchResults";

/** FLAC from Soulseek: the switch, a search, and what is being downloaded. */
export function Discover() {
  const { player, run } = useApp();
  const status = player.discover;
  const [query, setQuery] = useState("");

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
          <Downloads downloads={status.downloads} />
          <SearchResults status={status} />
        </>
      )}
    </div>
  );
}
