# Aayush TV (Rust) — Shared Interfaces

Status: **integrated** — app shell, API client and mpv player are all
implemented against the signatures below (`cargo check` + `cargo test`
pass). Keep these public signatures stable; additive items are OK.

## models.rs (shared types — do not rename fields)

```rust
pub enum Section { Home, LiveStreams, Scoreboard, Movies, TvSerials,
                   Channels, Latent, Downloads, Settings }
impl Section { pub fn all() -> &'static [Section]; pub fn title(&self) -> &'static str;
               pub fn icon(&self) -> &'static str; }

pub enum MediaKind { Movie, Series, Episode, Channel, LiveMatch, LatentEpisode, Other }

pub struct MediaItem {
    pub id: String, pub title: String, pub subtitle: String,
    pub poster_url: Option<String>, pub year: Option<String>,
    pub rating: Option<f32>, pub kind: MediaKind,
    pub badge: Option<String>,          // e.g. "LIVE", "HD", "720p", score line
    pub detail_url: Option<String>,     // opaque backend id/url for fetch_detail
}
impl MediaItem { pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self; }

pub enum ServerKind { Stream, Embed, Download }
pub struct ServerOption { pub label: String,   // "Server 1", "Server 2 · HD" — NEVER a source-site name
                          pub url: String, pub kind: ServerKind, pub quality: Option<String>,
                          pub headers: Vec<(String, String)>, // empty = defaults, NO Referer
                          pub clear_key: Option<String> }     // "kid:key" hex, DASH

pub struct Episode { pub id: String, pub title: String, pub subtitle: String,
                     pub servers: Vec<ServerOption> }

pub struct Detail {
    pub item: MediaItem, pub overview: String, pub meta: Vec<(String, String)>,
    pub servers: Vec<ServerOption>, pub episodes: Vec<Episode>,
}
```

Rules from the user that apply to API/player work too:
- Visible UI must never name source websites; label servers `Server 1/2/3…`
  (quality suffix like `· HD` is fine).
- "Barcelona" = main FC Barcelona only, never reserve/II teams.

## api.rs — implemented (see API.md)

```rust
pub struct ApiClient { /* private */ }
impl ApiClient {
    pub fn new() -> Self;                       // reads base URLs from constants in api.rs
    pub async fn fetch_section(&self, section: Section, query: &str)
        -> anyhow::Result<Vec<MediaItem>>;      // empty query = browse/home listing for that section
    pub async fn fetch_detail(&self, item: &MediaItem) -> anyhow::Result<Detail>;
}
```

- `fetch_section` is called on a tokio task whenever a section opens, the
  user presses Refresh, or search text settles (debounced ~350 ms in app.rs).
  It must be cancellation-safe (a newer call may supersede; app.rs drops
  stale results by generation counter) and must not block.
- Home: return a mixed "trending/featured" list; first item is used as hero.
- Scoreboard/LiveStreams items: put the live score / clock text in
  `subtitle` or `badge` (e.g. badge `"LIVE 67'"`, subtitle `"2 - 1"`).
- Channels: `poster_url` = channel logo; `detail_url` may carry the stream
  URL so `fetch_detail` can return it as a single `ServerOption`.
- Backend endpoints (from the site, re-verify): Azure minter
  `https://minter.balenshah.tech` (Movies/Premium) and Cloudflare Worker
  `https://aayush-tv-minter.aayushjoshi592.workers.dev` (Live/Serials/Channels).
- Downloads/Settings sections are handled locally in app.rs; `fetch_section`
  may return `Ok(vec![])` for them.

## player.rs — implemented (bundled mpv subprocess, JSON IPC)

```rust
pub struct Player { /* private */ }
impl Player {
    pub fn new() -> Self;
    pub fn play(&mut self, title: &str, server: &ServerOption); // Stream: play; Embed/Download: open browser or download
    pub fn stop(&mut self);
    pub fn is_playing(&self) -> bool;
    pub fn now_playing(&self) -> Option<&str>;
    pub fn ui(&mut self, ui: &mut egui::Ui);  // controls + notice bar; no-op when idle
    pub fn has_notice(&self) -> bool;         // additive: browser/error notice to show
}
```

- `app.rs` calls `player.ui(ui)` at the top of the central panel when
  `is_playing() || has_notice()`, and `play()` when a server button is
  clicked. Escape stops playback / dismisses the notice.
- mpv plays in its own window (not embedded); `ui()` is the in-app
  remote control (pause/seek/volume/fullscreen/stop). `is_playing()`
  is honest — browser hand-offs and errors surface via `has_notice()`,
  never as fake playback. Headers are applied exactly as given
  (empty = defaults, no Referer); `clear_key` goes to FFmpeg.

## image_cache.rs (done, for reference)

```rust
pub struct ImageCache { /* private */ }
impl ImageCache {
    pub fn new(runtime: tokio::runtime::Handle) -> Self;
    pub fn poll(&mut self, ctx: &egui::Context);                    // call once per frame
    pub fn texture(&mut self, ctx: &egui::Context, url: &str)
        -> Option<egui::TextureHandle>;                             // None while loading/failed
}
```
Async fetch (reqwest) + decode (`image` crate) on tokio, texture upload on
the UI thread in `poll`. LRU-capped (~400 textures). Widgets fall back to a
gradient + initials placeholder while `None`.
