# Aayush TV (Rust) — API layer (part 2)

`src/api.rs` + typed models appended to `src/models.rs` + bundled assets.
Implements the `INTERFACES.md` contract (`ApiClient::new`,
`fetch_section`, `fetch_detail`) plus a richer typed API underneath.
Server labels are only ever `Server 1..N` (quality suffix allowed);
backend source/provider names are never modelled or shown. Resolved
stream/download URLs are never cached — resolve fresh per play tap.

## Hosts (verified live 2026-12-23)

| Base | Used for | Notes |
|---|---|---|
| `https://minter.balenshah.tech` | Movies catalog/search/watch/download, Premium, scoreboard, live sources | `dlall` **only** works here (Worker returns `noSource`) |
| `https://aayush-tv-minter.aayushjoshi592.workers.dev` | Live sources, serials, latent, channel probes (`ytlive`/`chresolve`) | Most endpoints exist on both hosts; code picks the one that answers with data and falls back |
| `https://balenshah.tech` | `channels-cache.json`, `episodes.json` fallback | |
| `https://v3-cinemeta.strem.io` | Movie detail/search leg | |
| `https://mret.balenshah.tech` | Watch servers 2/3/7, tvapp/footybite live, scoreboard fallback | |
| `https://holly-resolver.aayushjoshi592.workers.dev` | Watch server 8, Latest Added, search leg | |

Live-source lists differ per host (minter had ~68 matches, Worker a
small native set at probe time) — `live_matches` merges both and
unions sources per match. Premium resolve tries minter first, then
Worker, native kinds only (embed-only channels yield no servers;
e.g. beIN Sports was embed-only at probe time, Star Sports 1 native).

## Typed API surface

- Movies: `movies_catalog(row)`, `movies_new_row()`,
  `movies_latest_added(tv)`, `movies_search(q)` (3 legs merged),
  `movie_detail(&Title)`, `subtitles(...)`, `posters(ids)`
- Watch: `watch_race(&detail, se, ep) -> mpsc::Receiver<ServerOption>`
  (servers arrive labelled in arrival order), `watch_servers(..., cap)`
- Download: `download_qualities(&Title)`, `series_download(&Title)` +
  `series_download_options(&Value)` — open `download_url` externally
- Channels: `channels()` (full Dart/site merge+group+classify port),
  `sort_channels_online_first(&mut groups)`, `probe_channel_yt(&mut g)`,
  `channel_servers(&g)`, `premium_resolve(key)`,
  `classify_channel`, `display_channel_name`, `CHANNEL_CATEGORIES`
- Live: `live_matches(limit)`, `live_match(...)`,
  `resolve_live_source(&src)`, `live_servers(&match, max)`
  (DASH ClearKey in `ServerOption.clear_key` as `kid:key`)
- Scoreboard: `scoreboard_featured()`, `scoreboard_search(q)`
  (reserve/II teams filtered — Barcelona = main team only),
  `scoreboard_npl()`
- Serials: `serials_latest()`, `serials_show(slug, page)`,
  `serial_servers(link, part)`, `serial_play(link, part, code)`,
  `serial_server_options(link, part)`
- Latent: `latent_catalog()` (bundled), `latent_resolve(&ep)`,
  `latent_start_index(&streams)` (best ≤1080p)

## Bundled assets

- `assets/latent_catalog.json` — 44 episodes extracted from the live
  site `india.html` on 2026-12-23 (Bonus 9 → Specials 3 → Season 2 10
  → Season 1 22; 38 direct, 6 official-YouTube).
- `assets/premium_channels.json` — 163 premium channels copied from
  the Flutter app (`app-update/repo/app/assets/`).

Both are `include_str!`-embedded; no runtime file dependency.

## Integration notes for parts 1/3

- `ServerOption` gained two additive fields (serde-defaulted):
  `headers: Vec<(String,String)>` and `clear_key: Option<String>`.
  Player should apply headers per server (browser UA generally;
  serials deliberately have **empty** headers = send no Referer) and
  pass `clear_key` to mpv/FFmpeg for DASH.
- `fetch_detail` for a series resolves watch servers for the first
  episode and lists all episodes (empty `servers`); resolving another
  episode = `movie_detail` + `watch_race(detail, season, episode)`.
- Scoreboard detail attaches watch servers only on an exact
  normalised home+away match against live sources.
- Poll guidance: scoreboard ~5 s, live list ~15 s (site levels).

## Tests

```sh
cargo test --bin aayush-tv                      # unit tests
cargo test --bin aayush-tv -- --ignored live_smoke --nocapture
```
