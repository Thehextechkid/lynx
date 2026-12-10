<img width="1919" height="1079" alt="Screenshot 2026-12-10 151251" src="https://github.com/user-attachments/assets/3e34d081-989d-4739-91e1-bd4b5c0f07da" /># Lynx
<img width="1919" height="1079" alt="Screenshot 2026-12-10 151251" src="https://github.com/user-attachments/assets/3fdb5cdf-60a4-48ba-b2de-205353e8496d" />


A native Windows desktop client for a local Plex Media Server, written in Rust
(`egui`/`eframe`). No WebView, no Electron.


## What works today

- Auto-connects to `http://127.0.0.1:32400` using the token already stored by the
  local Plex Media Server in the registry (`HKCU\Software\Plex, Inc.\Plex Media Server`).
  The token is read at launch and never written to disk by this app.
- Library sidebar (Movies / TV Shows / Music / Photos) with item counts and spinner.
- **Full drill-down**: Shows → Seasons → Episodes, Artists → Albums → Tracks,
  Collections → contents. Breadcrumb bar with clickable back-navigation, `Esc`
  to go up one level, and an entry count per view.
- **Continue watching** row (server `onDeck`) at the top of each library root.
- **Sorting** at library roots: Title A–Z, Recently added, Year, Rating, Recently released.
- Poster grid with lazy artwork loading (throttled to 8 concurrent image requests),
  watch-progress bars, and hover cards showing year, rating, runtime and summary.
- Right-hand detail panel: art, metadata, summary, media info (resolution/container/
  bitrate/file path), `Browse seasons/albums →` for container items, and
  `Season` / `Show` jump buttons from an episode.
- Search across the whole server.
- **Dashboard** (sidebar → 📊 Dashboard):
  - Stat chips: libraries, active sessions, total bandwidth, server claimed state.
  - **Now playing** cards per session: artwork, title/episode context, user and device,
    PLAYING/PAUSED badge, bandwidth, DIRECT PLAY vs TRANSCODE, progress with time,
    plus remote **Pause / Resume**, **Stop**, **⏪ 30s**, **⏩ 30s** controls.
  - **Recently added** row across all libraries.
  - **Server activity graphs**: bandwidth, Plex process CPU and memory, sampled every
    second with a 2-minute window.
  - Auto-refresh every 2 s while the dashboard is open (toggleable), manual ⟳ Refresh.
- **Server** (sidebar → ⚙ Server):
  - **Library actions** per section: Scan, Force scan, Analyze, Empty trash
    (with a confirmation dialog — irreversible).
  - **Preferences editor** for all 184 server settings: grouped by Plex group,
    live filter box, "Advanced" toggle (hidden/advanced settings), proper bool
    checkboxes vs text fields, dirty markers, and a single **Save N changes** /
    **Discard** action. Changes are only written to the server when you press Save.
- **Editing and organisation**:
  - **Metadata editor** on any item: title, sort title, summary, year, content rating,
    studio. Only changed fields are sent (`PUT /library/metadata/{key}`).
  - **Playlists** (sidebar → 🎞 Playlists): open any playlist, add the current item
    to an existing playlist or create a new playlist containing it, delete a
    playlist (with confirmation).
  - **Collections** (library header → Collections): create a collection, open one,
    add items from any item's detail panel, delete with confirmation.
- **Embedded playback** (▶ Play here on any item):
  - mpv renders into a native child window inside the app, driven over its JSON IPC.
  - Play/pause (button or `Space`), seek slider, ±10 s / +30 s, volume, mute.
  - **Audio, subtitle and quality** pickers expand inline in the control bar, so the
    native video surface can never cover them.
  - **Albums and artists** get a Play album / Play artist button that starts the
    first playable track.
  - **Quality**: Direct play, or HLS transcode at 8 / 4 / 2 / 1 Mbps through Plex's
    universal transcoder; switching reloads at the current position.
  - `Esc` or ← Back stops playback and returns to the library.
  - **Copy stream URL** remains available for external players.
  - **Open in Plex Web** fallback.

## Run

```powershell
cargo run            # debug
cargo build --release
.\target\release\Lynx.exe
```

The first build downloads the egui/winit dependency tree and takes a few minutes.

## Requirements

- Rust stable, MSVC toolchain (`x86_64-pc-windows-msvc`)
- Visual Studio Build Tools with the C++ workload (linker)
- A reachable Plex Media Server
- Optional: `mpv` for embedded playback (`winget install mpv-player.mpv-CI.MSVC`).
  The app looks on `PATH`, in common install folders, and in the winget package
  cache, so a freshly installed copy is picked up without a shell restart.

## Layout

```
src/main.rs    screens, app state, message pump
src/plex.rs    typed Plex HTTP client (tolerant JSON deserialization)
src/player.rs  embedded mpv playback (Win32 child window + JSON IPC)
src/theme.rs   palette, typography and shared UI primitives
```







