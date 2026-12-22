import { open } from "@tauri-apps/plugin-dialog";
import { useApp } from "../context";
import { ConfirmButton } from "../components/ConfirmButton";
import { Icon } from "../components/Icon";
import { ImportForm } from "../components/ImportForm";

export function Folders() {
  const { library, player, run } = useApp();
  const add = async () => {
    const path = await open({ directory: true, title: "Add a music folder" });
    if (path) run({ cmd: "add_folder", path });
  };
  return (
    <div className="folders">
      <div className="toolbar">
        <button className="pill solid" onClick={add}>
          <Icon name="add" /> Add folder
        </button>
        <button className="pill" onClick={() => run({ cmd: "rescan" })} disabled={player.scanning}>
          {player.scanning ? "Scanning…" : "Rescan"}
        </button>
        <span className="dim">{library.tracks.length} tracks</span>
      </div>
      <ImportForm />
      {library.folders.length ? (
        <ul>
          {library.folders.map((path) => (
            <li key={path}>
              <code>{path}</code>
              <ConfirmButton label="Remove" onConfirm={() => run({ cmd: "remove_folder", path })} />
            </li>
          ))}
        </ul>
      ) : (
        <p className="empty">No folders. Only .flac, .mp3, .mp4 and .m4a files are read.</p>
      )}
    </div>
  );
}
