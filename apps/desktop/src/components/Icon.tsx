// Line icons on a 24px grid. The logo alone stays pixel art.
const PATHS = {
  albums: "M3 3h8v8H3zM13 3h8v8h-8zM3 13h8v8H3zM13 13h8v8h-8z",
  artist: "M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21c1-5 15-5 16 0",
  song: "M4 18a3 3 0 1 0 6 0 3 3 0 1 0-6 0M10 18V5l10-2v12M14 15a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
  folder: "M3 6h6l2 2h10v11H3z",
  list: "M4 6h16M4 12h16M4 18h10",
  discover: "M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18",
  share: "M12 15V4M7 9l5-5 5 5M5 14v6h14v-6",
  search: "M4 11a7 7 0 1 0 14 0 7 7 0 1 0-14 0M16 16l5 5",
  play: "M7 4v16l13-8z",
  pause: "M7 5h3v14H7zM14 5h3v14h-3z",
  prev: "M19 5v14L8 12zM5 5v14",
  next: "M5 5v14l11-7zM19 5v14",
  shuffle: "M3 7h4l9 10h5M3 17h4l9-10h5M18 4l3 3-3 3M18 14l3 3-3 3",
  volume: "M4 9h4l5-4v14l-5-4H4zM16 9c2 2 2 4 0 6",
  back: "M15 5l-7 7 7 7",
  chevron: "M5 9l7 7 7-7",
  add: "M12 5v14M5 12h14",
  remove: "M6 6l12 12M18 6L6 18",
  up: "M12 19V5M6 11l6-6 6 6",
  down: "M12 5v14M6 13l6 6 6-6",
  more: "M5 12h.01M12 12h.01M19 12h.01",
};
const FILLED = new Set<IconName>(["play", "pause", "prev", "next"]);

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg className={`glyph i-${name}`} viewBox="0 0 24 24" fill={FILLED.has(name) ? "currentColor" : "none"} aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}
