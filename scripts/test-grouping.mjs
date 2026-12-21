// Checks how songs, albums and artists are grouped. Usage: node scripts/test-grouping.mjs
import assert from "node:assert/strict";
import { albums, artists, primaryArtist, uniqueSongs } from "../apps/desktop/src/grouping.ts";

let next = 0;
const track = (title, artist, album, extra = {}) => ({
  id: ++next, path: `/${next}`, title, artist, album, album_artist: null, disc_no: null, track_no: null,
  duration_ms: 200_000, sample_rate: 44_100, bit_depth: null, quality_tag: "COMPRESSED", art_path: null, ...extra,
});

assert.equal(primaryArtist("Nelly Furtado, Timbaland"), "Nelly Furtado");
assert.equal(primaryArtist("Tyler, The Creator, Frank Ocean"), "Tyler, The Creator");
assert.equal(primaryArtist("Earth, Wind & Fire"), "Earth, Wind & Fire");

// The same song saved by two playlists, and a better copy of it.
const copies = [track("Loser", "Tame Impala", "Deadbeat"), track("loser", "Tame Impala", "Deadbeat", { duration_ms: 201_000 }),
  track("Loser", "Tame Impala", "Deadbeat", { quality_tag: "LOSSLESS" })];
assert.deepEqual(uniqueSongs(copies).map((t) => t.id), [copies[2].id]);
// A different length, a different artist, or no artist at all is a different song.
for (const other of [{ duration_ms: 260_000 }, { artist: "Beck" }])
  assert.equal(uniqueSongs([copies[0], track("Loser", "Tame Impala", "x", other)]).length, 2);
assert.equal(uniqueSongs([track("01", null, null), track("01", null, null)]).length, 2);

const library = [
  track("Maneater", "Nelly Furtado", "Loose", { track_no: 2 }),
  track("Promiscuous", "Nelly Furtado, Timbaland", "Loose", { track_no: 1 }),
  track("Say It Right", "nelly furtado", "loose", { track_no: 3 }),
  track("Maneater", "Nelly Furtado", "Loose", { track_no: 2 }),
];
assert.equal(artists(library).length, 1);
assert.deepEqual(albums(library).map((a) => a.tracks.map((t) => t.title)), [["Promiscuous", "Maneater", "Say It Right"]]);
// A single and the full album both keep the song.
assert.equal(albums([track("Dracula", "Tame Impala", "Dracula"), track("Dracula", "Tame Impala", "Deadbeat")]).length, 2);
console.log("grouping: ok");
