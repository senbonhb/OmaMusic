# Using OmaMusic

## Basics

The app reads `~/Music`; add more folders under **Folders**.

| Key | Does |
| --- | --- |
| `Ctrl+1` to `Ctrl+9` | Library, Albums, Artists, Playlists, Queue, Discover, Folders, Your listening, Quality check |
| `Space` | play or pause |
| `←` `→` | seek 5 seconds |
| `Ctrl+←` `Ctrl+→` | previous or next song |
| `/` or `Ctrl+F` | search |
| `Enter` | play the selected row |
| `Delete` | remove the selected row from the queue or a playlist |
| `Esc` | go back, or close Now Playing |
| `Ctrl` `+` / `-` | larger or smaller cards |
| `Ctrl+0` | usual card size |
| `Ctrl+Q` | quit |

Albums, artists, playlists and the grids on Discover have a slider for the size of their cards.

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

## Quality check

Is a lossless file really lossless? Choose **Check quality** from a song's `⋯` button or on an
album, or **Check all lossless songs** on the **Quality check** page. Each gets a score out of
10 with the reasons:

- a sudden cut-off in the high frequencies, as left by a lossy source such as MP3;
- a high sample rate with nothing up there (upsampled);
- 24-bit files that only use 16 bits;
- damage: audio that ends early or does not match the file's checksum.

It is a likelihood, never proof. A good 320 kbps source is hard to tell from a filtered
master, and old or quiet recordings can look cut off. **Dev mode** adds the numbers and a
spectrogram, so you can judge for yourself. Nothing is changed or sent anywhere.

## Volume levelling

Tick **Level volume between songs** under the speaker button, so that one song is not much
louder than the next. It uses the file's ReplayGain tags; songs without them are measured in
the background, which takes a while for a large library. Songs of an album played together
keep their differences. Files are not changed, songs are never turned up enough to clip, and
it is off while bit-perfect is on.

## Queue and playlists

**Play next** on a song puts it right after the current one; **Add to queue** puts it at the end.
Shuffle mixes the songs still to come, and turning it off restores their order. Repeat goes
round the whole queue or one song. The queue and position are kept: after a restart the song is
paused where you left it.

Make a playlist on the **Playlists** page, then add songs with the `⋯` button on any song.

## Moving from another player

Your songs need no import: add their folder under **Folders**. To bring the rest, press
**Import** on the **Playlists** page, or drop files on the window.

| From | What to choose | Brings |
| --- | --- | --- |
| Any player | an `.m3u`, `.m3u8` or `.pls` playlist | that playlist |
| iTunes, Apple Music | the library exported with **File → Library → Export Library** | playlists, ratings, play counts |
| Rhythmbox | **From Rhythmbox** | playlists, ratings, play counts |
| Strawberry | **From Strawberry** | playlists, ratings, play counts |

Songs are found by their location, or else by title and artist, or a file name only one of
your songs has, so a library from another computer works too. Nothing is copied or moved, and
importing again does not double anything. Imported play counts have no dates, so they appear
under **All time** only.

Dropping a folder adds it to the library, and dropping songs plays them.

Rate a song with its `⋯` button.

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

## Your listening

The artists and songs you have played most in the last week, month or all time. A song counts
once you have heard half of it, or four minutes; skipping forward does not count. The history
starts with this version, stays on your computer and is never sent anywhere.

## Discover

With the Soulseek switch off, **Discover** has three parts. Switching Soulseek on replaces
them with the FLAC search.

**Top songs** shows this week's top 100 on YouTube, with names, albums and covers as YouTube
Music has them. The country comes from your time zone; you can pick any of YouTube's 68, or
**Global**. YouTube publishes charts by genre for the United States only, so the genre menu
appears when that is the country, and those rank music videos.

Click a cover to download the song, or to play it if your library already has it. Where YouTube
Music has the song on an album, that audio is what is saved. A few chart entries have no such
version, mostly live and lyric uploads: they keep the video's name and picture, and the video's
audio is saved. Downloads go to `~/Music/YouTube/Singles/`, one song at a time, and **Cancel**
stops one. The audio is AAC, not lossless. Only save music you have the right to copy.

Opening this part asks YouTube Music for the chart, looks each song up and fetches the covers,
so the first time takes around twenty seconds. Google sees your IP address, the country and the
songs looked up. Nothing is signed in, and nothing about your library or listening is sent. A
chart is kept for six hours, and the last one is shown if YouTube Music cannot be reached. It
reads the same unpublished interface YouTube Music's own website does, which Google can change.

**Your mixes** are made on your computer from your own songs: what you play most, your four
and five star songs, what you have not played yet, your newest additions, and one for each of
your main genres and decades. A mix needs at least five songs, holds up to fifty and is
reshuffled once a day. They work offline.

**Search** finds a song on YouTube: type a song or artist, press **Search**, then the download
button on a result.

Downloading needs `yt-dlp`, and the notes under *Import from YouTube or Spotify* apply.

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
