import { useEffect, useRef } from "react";
import { artistOf } from "../api";
import { useApp } from "../context";
import { Cover } from "../components/Cover";
import { Icon } from "../components/Icon";

/** Slides over the page, so the view underneath keeps its place. */
export function Queue({ onClose }: { onClose: () => void }) {
  const { player, run } = useApp();
  const current = useRef<HTMLLIElement>(null);
  useEffect(() => {
    current.current?.scrollIntoView({ block: "nearest" });
  }, [player.queue_index]);

  return (
    <aside className="queue" aria-label="Queue">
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
