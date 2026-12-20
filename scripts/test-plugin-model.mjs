// Checks that the dropdown's parser rejects hostile input. Usage: node scripts/test-plugin-model.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../omarchy-plugin/Model.js", import.meta.url), "utf8")
  .replace(".pragma library", "");
const Model = new Function(`${source}\nreturn { parse, fileUrl, time, plain };`)();

const state = (track, extra = {}) =>
  Model.parse(JSON.stringify({ ok: true, state: { state: "playing", position_ms: 5, volume: 0.5, track, ...extra } }));
const good = "http://127.0.0.1:4000/video/ab12/3";

for (const bad of ["", "nonsense", "null", "[]", '{"state":5}', "x".repeat(9 << 20)]) assert.equal(Model.parse(bad), null);
assert.deepEqual(Model.parse('{"message":"quit"}'), { quit: true });
assert.equal(state({ video_url: good }).track.videoUrl, good);
for (const url of ["https://example.com/x.mp4", "file:///etc/passwd", "http://127.0.0.1.evil/video/a/1", `${good}?x`])
  assert.equal(state({ video_url: url }).track.videoUrl, "");
assert.equal(state({ art_path: "https://example.com/a.png" }).track.artUrl, "");
assert.equal(state({ art_path: "/a b/#1?.jpg" }).track.artUrl, "file:///a%20b/%231%3F.jpg");
assert.equal(state({ title: "t".repeat(1000) }).track.title.length, 300);
assert.equal(state({ quality_tag: "<b>" }).track.quality, "");
assert.equal(state(null, { volume: 9, position_ms: -1, state: "?" }).volume, 1);
assert.equal(state(null, { state: "?" }).status, "stopped");
assert.equal(Model.plain('<img src="x">&'), ' img src="x"  ');
assert.equal(Model.time(258866), "4:18");
console.log("plugin model: ok");
