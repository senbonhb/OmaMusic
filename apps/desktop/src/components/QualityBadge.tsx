import type { Track } from "../api";

export function QualityBadge({ tag }: { tag: Track["quality_tag"] }) {
  return <span className={`badge ${tag.toLowerCase()}`}>{tag}</span>;
}
