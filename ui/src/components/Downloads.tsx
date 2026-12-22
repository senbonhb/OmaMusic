import { type Download } from "../api";
import { useApp } from "../context";
import { Icon } from "./Icon";

function progress({ state, done, size: total, note }: Download) {
  if (state === "done") return "In your library";
  if (state === "failed") return note ?? "Failed";
  return state === "queued" ? "Waiting" : `${Math.floor((done / total) * 100)}%`;
}

export function Downloads({ downloads }: { downloads: Download[] }) {
  const { run } = useApp();
  if (!downloads.length) return null;
  return (
    <ul className="downloads">
      {downloads.map((d) => (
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
  );
}
