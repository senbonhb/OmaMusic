import { useEffect, useRef } from "react";
import { artistOf } from "../api";
import { useApp } from "../context";
import { Cover } from "../components/Cover";
import { Icon } from "../components/Icon";

/** Slides over the page, so the view underneath keeps its place. */
export function Queue({ closing, onClose }: { closing: boolean; onClose: () => void }) {
  const { player, run } = useApp();
  const current = useRef<HTMLLIElement>(null);
  // Only the list scrolls. `scrollIntoView` would also drag the whole window
  // sideways while the panel is still sliding in.
  useEffect(() => {
    const row = current.current;
    const list = row?.parentElement;
    if (!row || !list) return;
    const above = row.getBoundingClientRect().top - list.getBoundingClientRect().top;
    const below = above + row.offsetHeight - list.clientHeight;
    if (above < 0) list.scrollTop += above;
    else if (below > 0) list.scrollTop += below;
  }, [player.queue_index]);

  return (
    <aside className={`queue ${closing ? "closing" : ""}`} inert={closing} aria-label="Queue">
      <div className="queue-head">
        <h3>
          Queue <span className="dim">{player.queue.length || ""}</span>
        </h3>
        <button className="icon" title="Close (Esc)" aria-label="Close queue" onClick={onClose}>
          <Icon name="remove" />
        </button>
      </div>
      {player.queue.length ? (
        <ul>
          {player.queue.map((t, index) => {
            const on = player.queue_index === index;
            return (
              <li key={`${t.id}-${index}`} ref={on ? current : undefined} className={on ? "current" : ""}>
                <button className="next-row" aria-current={on} onClick={() => run({ cmd: "jump", index })}>
                  <Cover track={t} />
                  <span>
                    <strong>{t.title}</strong>
                    <span className="dim">{artistOf(t)}</span>
                  </span>
                </button>
                <button className="icon" aria-label={`Remove ${t.title} from queue`} onClick={() => run({ cmd: "remove", index })}>
                  <Icon name="remove" />
                </button>
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="empty">The queue is empty.</p>
      )}
    </aside>
  );
}
