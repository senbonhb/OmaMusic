.pragma library

// Everything from the socket is untrusted: check types and bound sizes before
// any of it reaches the UI.

var MAX_LINE = 8 * 1024 * 1024
var MAX_TEXT = 300

function text(value) {
  return typeof value === "string" ? value.slice(0, MAX_TEXT) : ""
}

function count(value) {
  return typeof value === "number" && isFinite(value) && value > 0 ? Math.floor(value) : 0
}

function track(t) {
  if (!t || typeof t !== "object") return null
  var art = typeof t.art_path === "string" && t.art_path.charAt(0) === "/" ? t.art_path : ""
  // Only ever hand the media player the daemon's own loopback server.
  var video = typeof t.video_url === "string"
    && /^http:\/\/127\.0\.0\.1:\d{1,5}\/video\/[0-9a-f]+\/\d+$/.test(t.video_url) ? t.video_url : ""
  return {
    title: text(t.title),
    artist: text(t.artist),
    album: text(t.album),
    durationMs: count(t.duration_ms),
    quality: t.quality_tag === "LOSSLESS" || t.quality_tag === "COMPRESSED" ? t.quality_tag : "",
    artUrl: art ? fileUrl(art) : "",
    videoUrl: video
  }
}

// Returns null for anything that is not a state update.
function parse(line) {
  if (typeof line !== "string" || line.length > MAX_LINE) return null
  var response
  try { response = JSON.parse(line) } catch (e) { return null }
  if (!response || typeof response !== "object") return null
  if (response.message === "quit") return { quit: true }
  var s = response.state
  if (!s || typeof s !== "object") return null
  return {
    quit: false,
    status: s.state === "playing" || s.state === "paused" ? s.state : "stopped",
    positionMs: count(s.position_ms),
    volume: typeof s.volume === "number" && isFinite(s.volume) ? Math.max(0, Math.min(1, s.volume)) : 1,
    bitPerfect: s.bit_perfect === true,
    track: track(s.track)
  }
}

function fileUrl(path) {
  return "file://" + path.split("/").map(encodeURIComponent).join("/")
}

function time(ms) {
  var s = Math.floor(count(ms) / 1000)
  return Math.floor(s / 60) + ":" + ("0" + (s % 60)).slice(-2)
}

// For components whose text format the plugin cannot set, such as tooltips.
function plain(value) {
  return text(value).replace(/[<>&]/g, " ")
}
