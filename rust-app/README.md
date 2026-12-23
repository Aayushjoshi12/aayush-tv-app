# Aayush TV — Rust app (Windows)

Native Rust desktop app for Aayush TV: egui/eframe (glow renderer) UI,
tokio + reqwest API client, and playback handled by a bundled
[mpv](https://mpv.io) player driven over its JSON IPC — the app itself
never links libmpv. Dark theme (#050508) with red accent.

Sections: Home, Live Streams, Scoreboard, Movies, TV Serials, Channels,
India's Got Latent, Downloads, Settings. Server labels are always
generic ("Server 1", "Server 2 · HD") — source websites are never named
in the UI.

## Download & run (Windows)

1. Get `AayushTV-Rust-Windows.zip` from the **v3.0.0** GitHub release
   (built by `.github/workflows/build-rust.yml`).
2. Unzip anywhere and run `AayushTV.exe`.
3. Keep the layout intact — playback needs the bundled player:

   ```
   AayushTV/
     AayushTV.exe
     README.md
     mpv/
       mpv.exe          <- bundled player (+ any DLLs it shipped with)
       MPV-VERSION.txt  <- exact mpv build + SHA-256 used
   ```

No installer; delete the folder to uninstall. The exe is **unsigned**,
so Windows SmartScreen may warn on first run (*More info → Run anyway*).
That is expected for now, same as the Flutter v2 Windows build.

## How it works

- **UI** (`src/app.rs`, `src/theme.rs`, `src/widgets.rs`): sidebar
  navigation, hero + trending row on Home, virtualized poster grids
  (`ScrollArea::show_rows` — only visible rows render, so 1,000+
  channel/movie lists stay smooth), scoreboard rows, detail view with
  server buttons and episode lists. Sections start in a loading state;
  there is no sample/seed content.
- **Search** is debounced (350 ms) and applied by the API layer
  (fuzzy movie search, channel categories, serial channel names,
  Latent groups, scoreboard teams). API results for the current query
  are shown exactly as returned — never re-filtered locally by
  title/subtitle, which used to hide valid hits. Local filtering only
  narrows the previous list while a newer query is in flight. Stale
  API responses are dropped by generation counter.
- **API** (`src/api.rs`, see `API.md`): talks to the same backends as
  the website (Azure minter + Cloudflare Worker + VM resolvers).
  Returns UI types from `src/models.rs` (`MediaItem`, `Detail`,
  `ServerOption` with `url` / `kind` / `headers` / `clear_key`).
- **Posters** (`src/image_cache.rs`): async fetch + decode on tokio,
  texture upload on the UI thread, LRU-capped; gradient + initials
  placeholder while loading.

## Player (`src/player.rs`)

mpv runs as a **separate window/process**, controlled over JSON IPC:
a Windows named pipe (`\\.\pipe\aayushtv-mpv-…`) on Windows, a unix
socket in `$TMPDIR` elsewhere (`cfg`-selected). It is spawned lazily on
the first Stream play and shut down on Stop (its window closes too).
The in-app controls bar is the remote control: play/pause, −10s/+10s,
seek slider (elapsed/duration, or LIVE), volume + mute, fullscreen
(mpv's window), stop. mpv's own window + OSC also work, so
keyboard/mouse control in the player window is free. Closing the mpv
window or a stream error is detected and shown in a notice bar —
`is_playing()` never pretends.

App-facing contract (see `INTERFACES.md`):

```rust
let mut player = Player::new();
player.play(title, &server_option); // Stream: mpv; Embed/Download: browser + notice
player.is_playing();                // honest: mpv actually playing/paused
player.now_playing();               // Option<&str>
player.has_notice();                // browser hand-off / error bar to show
player.ui(ui);                      // controls + notice bar
player.stop();                      // stops playback, closes mpv, clears notice
```

What it does:

- **Formats:** HLS (`.m3u8`), DASH (`.mpd`), MP4 — anything FFmpeg's
  demuxer handles. The API's `ServerKind` wins over URL sniffing.
- **Embed/download servers** cannot play in mpv: `play()` opens them
  in the system browser and shows a notice saying so.
- **Headers per server** (`ServerOption.headers`), applied and
  explicitly reset before every load so one server's headers never
  leak into the next:
  - empty vec = player defaults, **no Referer** (TV serials need this);
  - non-empty = applied exactly as given (`User-Agent` / `Referer` /
    `Origin` to their mpv options, the rest as extra header fields);
    no Referer is invented when the API did not supply one.
  - The engine also has Browser (referer = stream origin) and
    NoReferer profiles for future servers.
- **ClearKey** (DASH, `ServerOption.clear_key` as `kid:key`): hex or
  base64url/JWK on either side, or a bare key. Passed to FFmpeg via
  `demuxer-lavf-o` (`cenc_decryption_key` / `cenc_decryption_keys`).
  Widevine/PlayReady are **not** supported — no CDM.
- **Finding mpv:** `$AAYUSHTV_MPV`, then `mpv/mpv.exe` beside the app
  exe (the bundle layout), `mpv.exe` beside the exe, `./mpv/…`, then
  PATH (Linux/macOS dev).
- The engine keeps server-switch/failover helpers
  (`switch_server` / `next_server`, position/volume/fullscreen carry
  over) for future multi-server playback; the current UI plays the
  one server the user tapped, and on a stream error says to try
  another server.

### Player limits (honest list)

- mpv is a **separate window**, not embedded in the app window.
  Embedding (libmpv render API) is a much bigger job and is not done.
- ClearKey only; no Widevine/PlayReady. CBCS-pattern DASH may fail
  depending on the bundled FFmpeg build.
- Live HLS/DASH seeking only works inside the available live window.
- Starting mpv / loading a stream is synchronous IPC on the UI thread:
  first play can pause the UI briefly (usually well under a second;
  up to ~5 s if mpv fails to start, then an error notice).
- Headers/ClearKey are mpv-global options reset before each load; do
  not load files outside `Player` or that guarantee breaks.
- mpv IPC has no authentication (upstream design). The pipe/socket
  name has a random suffix to avoid collisions, not as a security
  boundary.
- If the user closes the mpv window, playback position is lost; the
  app shows "Player window closed" and the next play respawns mpv.

## Layout

- `src/main.rs` — entry point, window setup
- `src/app.rs` — app state, navigation, all section + detail views
- `src/theme.rs` — colours/typography
- `src/widgets.rs` — nav items, poster cards, server buttons, search bar
- `src/image_cache.rs` — async poster fetch/decode + LRU texture cache
- `src/models.rs` — shared types (see `INTERFACES.md`)
- `src/api.rs` — backend client (see `API.md`)
- `src/player.rs` — mpv engine + app-facing `Player` wrapper
- `assets/` — bundled Latent catalog + Premium channel lists
  (`include_str!`, must be committed with the crate)
- `build-rust.yml` — copy of the CI workflow; the live copy belongs in
  `.github/workflows/build-rust.yml` at the repo root

## Build

Local (any OS with Rust; mpv from PATH for dev runs):

```sh
cargo check
cargo test            # unit tests incl. player mapping; live API
                      # smoke tests are #[ignore]d, run explicitly with
                      # cargo test -- --ignored --nocapture
cargo build --release # -> target/release/aayush-tv(.exe)
```

Windows bundle + release are CI's job — do not hand-zip releases.

## CI / release (`.github/workflows/build-rust.yml`)

- Runs on `windows-latest`: checkout → stable Rust (MSVC) → cargo cache
  → `cargo test --release` → `cargo build --release`. The crate may sit
  at the repo root or in `rust-app/`; CI detects which.
- Downloads the Windows mpv player build. Source, verified 2026-12-23
  against <https://mpv.io/installation/>: **shinchiro's builds**,
  <https://github.com/shinchiro/mpv-winbuild-cmake/releases>, asset
  `mpv-x86_64-<yyyymmdd>-git-<hash>.7z` (plain x86_64 — not `mpv-dev-*`
  which is libmpv for developers, not `*-v3` which needs AVX2).
  Asset names contain a date+hash so there is no stable direct URL; CI
  resolves the latest release through the GitHub API, with
  `zhongfly/mpv-winbuild` (also listed on mpv.io) as fallback. A manual
  run can pin an mpv tag via the `mpv_tag` input. The exact asset,
  URL and SHA-256 are written to `mpv/MPV-VERSION.txt` in the zip
  (upstream deletes old releases, so this record matters).
- Verifies the bundled `mpv --version` actually runs on the runner.
- Stages `AayushTV.exe` + `mpv/` (mpv.exe, mpv.com if present, all
  DLLs, licence/doc files) + this README, zips as
  **`AayushTV-Rust-Windows.zip`**, uploads it as a workflow artifact.
- **Release v3.0.0:** push tag `v3.0.0`, or run the workflow manually
  (defaults `release_tag` to `v3.0.0`); the zip is published to that
  GitHub release. Plain pushes to `main` only produce an artifact.

### CI limits

- The exe is unsigned (SmartScreen warning expected). Code signing is a
  separate decision/cost, not wired up.
- mpv is "latest at build time" unless pinned — a rebuild of the same
  app tag later can bundle a newer mpv. `MPV-VERSION.txt` records what
  actually shipped; pin `mpv_tag` for a reproducible rebuild.
- mpv/FFmpeg Windows builds are GPLv3; licence files from the mpv
  archive are bundled in `mpv/` and must stay in the zip.
- x86_64 only. No ARM64/32-bit bundle.
- CI cannot test real playback (no display/streams on the runner);
  `mpv --version` + unit tests only. Playback must be verified on a
  real Windows PC before calling a release good.
