# YTM Zero v0.2.3

## New
- **New look, following the YouTube Music layout**
  - Home: logo, mood chips (Workout, Relax, Energize, Commute, Focus, Party) and card shelves.
  - Three-tab bottom navigation: Home, Explore, Library. Downloads now live inside Library.
  - Full-screen player with a background colour that changes per song, favorite and download buttons
    beside the title, and bottom tabs **Up Next / Lyrics / Related**.
  - Speed, equalizer and sleep timer moved to the three-dot menu in the player.
- **Update check at every launch** (can be turned off in Settings), with an update dialog when a new
  version is available.
- **Skip non-music parts** (SponsorBlock): non-music sections, sponsor segments, self-promotion and
  interaction reminders are skipped automatically. Can be turned off in Settings.
- **Play from a link**: paste a YouTube video or playlist link into the search box to play it.
- **Stop after this song**: new option in the sleep timer.
- **Swipe the mini player**: swipe left for the next song, right for the previous one; tap to open.
- **Related tab** in the player shows songs similar to the current one.
- **License**: the project is now released under GPL-3.0-or-later. See `LICENSE` and `NOTICE.md`.

## Notes
- The "Song / Video" switch from the reference design is not included: playback is audio only.
- Android: the app version code was raised to 3 so the APK installs over the previous version.

---

## Also included: v0.2.1 changes

## New
- **Video / cover search**: a new "Video / cover" option next to "Lagu" in search finds cover versions,
  live performances and music videos uploaded by other people, which the song search does not include.
- **Start radio**: open the three-dot menu on any song and choose "Start radio" to play that song
  followed by similar tracks.
- **Resume where you left off**: after restarting the app, the last track continues from the minute
  you stopped at (saved every 10 seconds).
- **Queue in the player**: the full-screen player has a new "Queue" tab showing what plays next.
  Tap a song to jump to it, or remove songs with the close button. It follows shuffle and repeat.
- **Readable error messages**: playback, download, and network problems now say what happened in plain
  language (for example "No internet connection") with the technical detail in brackets.

## Fixes
- **Icons**: every icon is now drawn by the app instead of relying on font symbols, so play, pause,
  next, previous, back, close, favorite, three-dot menu, and the music-note placeholder look the same
  on every Windows and Android device and no longer show as empty boxes.
- "Play all" and "Shuffle" are now floating buttons at the bottom right instead of a bar at the top
  of the list, on favorites, playlists, albums, and artist pages.
- Home shelves now use the full screen width.
- Fixed list covers sometimes missing: starting a song cleared the whole image cache, including
  the thumbnails of the list that was still loading.
- Fixed song covers disappearing from lists: starting a track wiped the shared cover cache while the
  list thumbnails were still being saved. The playing track now uses its own cache folder.

## Notes
- Android: the app version code was raised to 2 so the APK can be installed over v0.2.0.

---

## Also included: v0.2.0 (first release)

A personal music player in the style of YouTube Music for **Windows 10/11** and **Android 8+**.
Shared Rust core, Slint UI, SQLite library, Media3/ExoPlayer on Android.

## Features

**Search**
- Search songs, albums, artists and playlists, with live search suggestions.
- Search history: recent searches, remove one, or clear all.

**Playback**
- Play, pause, next, previous, seekable and draggable progress bar.
- Shuffle, repeat (off / all / one), and a play queue that is restored after restart.
- "Play all" and "Shuffle" buttons on favorites, playlists, albums and artist pages.
- Next tracks are resolved in advance for fast track changes.
- Playback speed (0.5x to 2x), 3-band equalizer presets, and a sleep timer.
- Time-synced lyrics (LRCLIB) with a full-screen lyrics view.

**Library**
- Local playlists, favorites and play history.
- Row actions in a three-dot menu: favorite, add to playlist, queue next, download.

**Downloads and offline**
- Download queue with progress, pause/resume and quality choice (high / data saver).
- Cover and tags (title, artist, cover) embedded in downloaded MP4/M4A files.
- Offline mode: search and play only downloaded tracks.
- Download storage limit of 2 GB.
- Android: downloads keep running in the background through a foreground service.

**Home and Explore**
- Home: "Continue" card, "Listen again", "Favorites" and "My playlists" shelves with covers.
- Explore: charts with a country picker, and new albums.
- Artist pages with top songs and albums.

**Interface**
- Dark YouTube Music-style theme (light theme available), bottom navigation with icons,
  mini player, full-screen player with large cover, rounded search box.
- Cover thumbnails in lists; the thumbnail cache is capped at 300 files.

**Windows**
- Keyboard media keys and a system tray menu.
- yt-dlp is updated automatically from GitHub (daily, and once when a stream fails).
- Per-user install script with a Start Menu shortcut.

**Android**
- Background playback with notification and lock-screen controls (next/previous follow the queue).
- The Back button hides the app instead of closing it, so music keeps playing.

**Updates**
- Self-update from GitHub Releases on both platforms (checked daily, or from Settings).
  Windows replaces the executable and verifies its checksum; Android opens the system installer.

## Fixes

- Fixed streams failing with HTTP 403 on Windows: audio links are now resolved through yt-dlp
  and requested only after they become valid.
- Fixed an Android crash at launch caused by a native library built against an older C++ runtime.
- Fixed a blank screen when reopening the Android app after pressing Back.
- Fixed intermittent `IO_BAD_HTTP_STATUS` playback errors on Android: stream URLs are now verified,
  alternatives are tried, and playback is retried once with a fresh link.
- Fixed taps on the full-screen player leaking through to the list underneath.
- Fixed the mini player, seek bar, and shuffle/repeat buttons being misplaced or clipped.
- Fixed Home shelves being cut off on the right edge.
- Fixed the notification queue not following shuffle, repeat and "queue next" changes on Android.
- Faster track changes by loading upcoming tracks ahead of time.

## Known limitations

- The music sources are unofficial and can break without notice (rustypipe is no longer actively
  maintained). Only yt-dlp on Windows is auto-updated; on Android the extractor ships inside the APK.
- Windows plays AAC only (no Opus). Changing speed on Windows also shifts pitch.
- The position inside a track is not restored after restart.
- Android downloads stop if the system kills the app process.
- Crossfade and Android Auto are not available. The RAM targets (120 MB Windows, 150 MB Android)
  have not been measured yet.
- Android APKs are signed with a debug key; an update installs only if signed with the same key.
- For personal use only. Downloading from YouTube may violate its Terms of Service.
