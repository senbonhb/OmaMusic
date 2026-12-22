// How the library is sorted into songs, albums and artists. Display only: playlists
// keep their own entries, and nothing here changes a file or the database.
import type { Track } from "./api";

/** Names that contain a comma and must not be read as two artists. */
const WITH_COMMA = [
  "Tyler, The Creator",
  "Earth, Wind & Fire",
  "Crosby, Stills & Nash",
  "Crosby, Stills, Nash & Young",
  "Emerson, Lake & Palmer",
  "Blood, Sweat & Tears",
];
/** Two copies of one recording may differ by this much. */
const SAME_LENGTH_MS = 2000;

const fold = (text: string) => text.trim().toLowerCase();

/** The first-named artist of "A, B". */
export function primaryArtist(names: string) {
  const known = WITH_COMMA.find((name) => fold(names).startsWith(fold(name)));
  return known ? names.slice(0, known.length) : names.split(", ")[0];
}

/** Whom an album or song is filed under. */
export const filedUnder = (t: Track) => primaryArtist(t.album_artist ?? t.artist ?? "Unknown artist");

const songKey = (t: Track) => `${fold(t.title)}\u0000${fold(primaryArtist(t.artist ?? ""))}`;

/** Whether two entries are copies of the same recording. Untagged files never are. */
export function sameSong(a: Track, b: Track) {
  if (a.id === b.id && a.path === b.path) return true;
  if (!a.artist || !b.artist || a.duration_ms == null || b.duration_ms == null) return false;
  return songKey(a) === songKey(b) && Math.abs(a.duration_ms - b.duration_ms) <= SAME_LENGTH_MS;
}

/** Positive if `a` is the better copy. */
const better = (a: Track, b: Track) =>
  Number(a.quality_tag === "LOSSLESS") - Number(b.quality_tag === "LOSSLESS") ||
  a.sample_rate - b.sample_rate ||
  (a.bit_depth ?? 0) - (b.bit_depth ?? 0) ||
  Number(!!a.art_path) - Number(!!b.art_path);

/** Each recording once, as its best copy, where its first copy stood. */
export function uniqueSongs(tracks: Track[]) {
  const kept: Track[] = [];
  const places = new Map<string, number[]>();
  for (const track of tracks) {
    const key = songKey(track);
    const at = places.get(key)?.find((i) => sameSong(kept[i], track));
    if (at === undefined) {
      places.set(key, [...(places.get(key) ?? []), kept.length]);
      kept.push(track);
    } else if (better(track, kept[at]) > 0) {
      kept[at] = track;
    }
  }
  return kept;
}

export type Group = { key: string; name: string; artist: string; tracks: Track[] };

function groupBy(tracks: Track[], keyOf: (t: Track) => string, nameOf: (t: Track) => string): Group[] {
  const groups = new Map<string, Group>();
  for (const t of tracks) {
    const key = keyOf(t);
    let group = groups.get(key);
    if (!group) groups.set(key, (group = { key, name: nameOf(t), artist: filedUnder(t), tracks: [] }));
    group.tracks.push(t);
  }
  for (const group of groups.values()) group.tracks = uniqueSongs(group.tracks);
  return [...groups.values()];
}

const albumName = (t: Track) => t.album ?? "Unknown album";

/** One entry per album title and first-named artist, in disc and track order. */
export function albums(tracks: Track[]) {
  const groups = groupBy(tracks, (t) => `${fold(filedUnder(t))}\u0000${fold(albumName(t))}`, albumName);
  for (const group of groups) {
    group.tracks.sort((a, b) => (a.disc_no ?? 1) - (b.disc_no ?? 1) || (a.track_no ?? 0) - (b.track_no ?? 0));
  }
  return groups.sort((a, b) => a.artist.localeCompare(b.artist) || a.name.localeCompare(b.name));
}

/** One entry per first-named artist, however its capitals are written. */
export function artists(tracks: Track[]) {
  return groupBy(tracks, (t) => fold(filedUnder(t)), filedUnder).sort((a, b) => a.name.localeCompare(b.name));
}
