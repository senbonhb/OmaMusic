import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Track = {
  id: number;
  path: string;
  title: string;
  artist: string | null;
  album: string | null;
  album_artist: string | null;
  track_no: number | null;
  disc_no: number | null;
  year: number | null;
  duration_ms: number | null;
  sample_rate: number;
  bit_depth: number | null;
  codec: string;
  quality_tag: "LOSSLESS" | "COMPRESSED";
  has_video: boolean;
  art_path: string | null;
  video_url: string | null;
};

export type PlayerState = {
  state: "playing" | "paused" | "stopped";
  position_ms: number;
  volume: number;
  bit_perfect: boolean;
  track: Track | null;
  queue: Track[];
  queue_rev: number;
  library_rev: number;
  scanning: boolean;
  queue_index: number | null;
  error: string | null;
  import?: ImportStatus;
  /** Absent while the Soulseek switch is off. */
  discover?: DiscoverStatus;
};

export type DiscoverStatus = {
  ready: boolean;
  username: string;
  error: string | null;
  searching: boolean;
  results_rev: number;
  downloads: Download[];
  shared_files: number;
  shared_folder: string;
};

export type Download = {
  id: number;
  name: string;
  done: number;
  size: number;
  state: "queued" | "downloading" | "done" | "failed";
  note: string | null;
};

export type RemoteFile = {
  id: number;
  name: string;
  size: number;
  seconds: number | null;
  sample_rate: number | null;
  bit_depth: number | null;
};
export type Folder = { user: string; name: string; free: boolean; speed: number; files: RemoteFile[] };

/** An import: its progress, or how the last one ended. */
export type ImportStatus = {
  running: boolean;
  name: string;
  done: number;
  total: number;
  failed: string[];
  error: string | null;
  note: string | null;
};

export type Playlist = { id: number; name: string; track_ids: number[] };
export type Library = { folders: string[]; tracks: Track[]; playlists: Playlist[] };
export type Lyrics = { path: string; instrumental: boolean; lines: { at_ms: number | null; text: string }[] };
export type Response = { ok: boolean; message: string | null; state: PlayerState | null; library?: Library; lyrics?: Lyrics; found?: Folder[] };
export type Command = { cmd: string } & Record<string, unknown>;

export const request = (command: Command) => invoke<Response>("send", { command });
export const currentState = () => invoke<PlayerState | null>("state");

/** Cover art only: `.mp4` video must use the daemon's HTTP URL instead. */
export const artUrl = (track: Track | null | undefined) =>
  track?.art_path ? convertFileSrc(track.art_path) : null;

export const artistOf = (t: Track) => t.artist ?? "Unknown artist";
export const albumArtistOf = (t: Track) => t.album_artist ?? artistOf(t);
export const albumOf = (t: Track) => t.album ?? "Unknown album";

export function formatTime(ms: number | null | undefined) {
  if (ms == null) return "–:––";
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export const hasSound = (t: Track) => t.codec !== "no audio";

export function formatStream(t: Track) {
  if (!hasSound(t)) return "NO AUDIO IN THIS FILE";
  const rate = `${t.sample_rate / 1000} kHz`;
  return [t.codec.toUpperCase(), t.bit_depth && `${t.bit_depth}-bit`, rate].filter(Boolean).join(" · ");
}
