# Using OmaMusic

## Basics

The app reads `~/Music`; add more folders under **Folders**.

| Key | Does |
| --- | --- |
| `Ctrl+1` to `Ctrl+7` | Library, Albums, Artists, Playlists, Queue, Discover, Folders |
| `Space` | play or pause |
| `←` `→` | seek 5 seconds |
| `Ctrl+←` `Ctrl+→` | previous or next song |
| `/` or `Ctrl+F` | search |
| `Enter` | play the selected row |
| `Delete` | remove the selected row from the queue or a playlist |
| `Esc` | go back, or close Now Playing |
| `Ctrl+Q` | quit |

Click the song in the bottom bar for Now Playing: the artwork, what comes next and the lyrics.
A song with video has **Open video** there, which pauses it and opens your system's video player.

Closing the window keeps the music playing; open OmaMusic again to get it back. **Quit OmaMusic**
(bottom of the sidebar, `Ctrl+Q`, the tray menu or the bar dropdown) stops everything.

A music folder that is missing or completely empty is taken for a drive that is not mounted: its
songs stay in the library and in your playlists. Remove the folder under **Folders** to forget
them.

Click the tray icon for the player menu: track details, play controls, seek, volume and
bit-perfect. It needs a tray that supports StatusNotifierItem: KDE Plasma, Waybar and most
others do; GNOME needs the AppIndicator extension.

No tray icon on Hyprland? The bar draws it, so check that yours has a tray. In Waybar, add
`"tray"` to a module list such as `modules-right` in `~/.config/waybar/config.jsonc`, then
restart Waybar.

## Queue and playlists

**Play next** on a song puts it right after the current one; **Add to queue** puts it at the end.
Shuffle mixes the songs still to come, and turning it off restores their order. Repeat goes
round the whole queue or one song. The queue and position are kept: after a restart the song is
paused where you left it.

Make a playlist on the **Playlists** page, then add songs with the `⋯` button on any song.

## Output device

The speaker button beside the volume chooses where the sound goes; **System default** follows
your system. If the chosen device is unplugged, playback pauses. Pressing play then uses the
default, except with bit-perfect on, where the volume has no effect and another device is never
substituted.

## Lyrics

Press **Lyrics** in Now Playing. A `.lrc` file beside the song (`Song.flac`, `Song.lrc`) or
lyrics in its tags are used first. Otherwise, while **Search LRCLIB online** is ticked, the
song's title, artist, album and length are sent to lrclib.net, and the answer is kept for
offline use. LRCLIB is community-run and lyrics are copyrighted; they are for your own reading.

## Import from YouTube or Spotify

Under **Folders**, paste a link and press **Import**. Songs are saved to
`~/Music/YouTube/<name>/` or `~/Music/Spotify/<name>/`, and a playlist with the same name
and order appears under **Playlists**. Importing the same link again fetches only new songs;
songs removed from the original leave the playlist but stay on disk.

Imports need these programs, which the Arch package installs; **Cancel** stops one that is running.

```bash
sudo pacman -S yt-dlp ffmpeg nodejs curl           # curl is for Spotify links
```

**Spotify** links (public playlist, album or song; no login) only supply the song list.
The audio comes from YouTube Music's official song results, and a result is taken only if
title, artist and version agree and the length is within 3 seconds. Everything else is
skipped and listed with the reason. Spotify shows only the first 100 songs of a long
list, and its page is not an official interface, so it may change.

**Audio** is AAC at about 128 kbps, as YouTube serves it. It is **not lossless**, and no
conversion can make it so. Downloading is against YouTube's terms of service; import only
music you have the right to copy. If imports start failing, update `yt-dlp`. At most 500
songs are taken from a YouTube playlist.

## FLAC from Soulseek

Search, download and share lossless music on [Soulseek](https://www.slsknet.org), a
peer-to-peer network, from the **Discover** page. It is off until you switch it on.

**Turn it on.** Open **Discover** and tick **Soulseek FLAC downloads**. There is no login: an
account is made for you and kept in `~/.config/omamusic/soulseek.toml`, readable only by you.
Once it says *Signed in*, you can search.

**Search.** Only FLAC files are listed, with bit depth and sample rate where the sharer states
them, size, and whether the sharer is free now or has a queue. Switch between two views:

- **List**: one row per folder; open it to see the files.
- **Grid**: a tile per folder, square for several songs and round for one. Click a tile for its
  files. Only songs that match your search are listed, so a round tile may be one song out of
  a larger album.

**Download.** Take one file or the whole folder, watch the progress, or cancel. Each file is
checked to be real FLAC, saved to `~/Music/OmaMusic/<folder>/` and added to your library. It
then appears under the **FLAC** toggle like any other song.

**Share.** Other users see only `~/Music/OmaMusic Shared/`. Nothing goes there by itself:
press the share button on a FLAC song (shown while the switch is on), or put files in the
folder yourself. To stop sharing a file, delete it from that folder. Shared copies are not
listed in your library a second time.

**Know before you use it**

- Others see your IP address, as with any peer-to-peer network.
- You stay signed in and sharing while the switch is on, even with the window closed. Turn it
  off, or quit OmaMusic, to disconnect.
- Results do not say what is free to copy. Check a release's licence before you download or
  share it.
- Names and tags are the sharer's own and can be wrong. The app checks that a file is FLAC,
  not which song it is; compare its length with the official track list if it matters.
- Other users connect to you on TCP port 2234. With a firewall blocking it, some of them may
  be unreachable.
- A rare search can come back empty; try fewer or broader words.
