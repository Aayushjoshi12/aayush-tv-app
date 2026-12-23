//! API layer (part 2) — async clients for every Aayush TV section.
//!
//! Hosts (updated 2026-12-23, verified live):
//! - Azure minter  `minter.balenshah.tech`            Movies + Premium
//!   (download `dlall` only works here; the Worker copy returns noSource)
//! - Cloudflare Worker `aayush-tv-minter…workers.dev` Live / Serials /
//!   Latent / channel probes (most endpoints exist on both; we pick the
//!   host that actually answers with data and fall back to the other)
//! - Site `balenshah.tech`                            static JSON
//! - Cinemeta / VM resolvers / holly worker           catalog + watch
//!
//! Rules: server labels are only ever "Server 1..N" (backend source /
//! provider names are never modelled or shown); resolved stream and
//! download URLs are never cached — resolve fresh on every play tap.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use tokio::task::JoinSet;

use crate::models::{
    ChannelGroup, ChannelVariant, CricketInfo, Detail, DownloadQuality, Episode, EpisodeRef,
    LatentEpisode, LatentStream, LiveMatch, LiveSource, MediaItem, MediaKind, ScoreGame,
    Section, SerialEpisode, SerialPlay, SerialServer, ServerKind, ServerOption, Subtitle, Title,
    TitleDetail,
};

/// Movies / Premium resolver (Azure VM).
pub const MINTER_BASE: &str = "https://minter.balenshah.tech";
/// Live / Serials / Channels endpoints (Cloudflare Worker).
pub const WORKER_BASE: &str = "https://aayush-tv-minter.aayushjoshi592.workers.dev";
/// Static site files.
pub const SITE_BASE: &str = "https://balenshah.tech";
const CINEMETA_BASE: &str = "https://v3-cinemeta.strem.io";
const VM_BASE: &str = "https://mret.balenshah.tech";
const HOLLY_BASE: &str = "https://holly-resolver.aayushjoshi592.workers.dev";
const SUBS_BASE: &str = "https://opensubtitles-v3.strem.io/subtitles";

pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Plain UA for the one upstream that bot-challenges browser headers.
const PLAIN_UA: &str = "AayushTV/3.0";

const LATENT_CATALOG_JSON: &str = include_str!("../assets/latent_catalog.json");
const PREMIUM_CHANNELS_JSON: &str = include_str!("../assets/premium_channels.json");

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
}

impl Default for ApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiClient {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::builder()
                .user_agent(BROWSER_UA)
                .connect_timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
        }
    }

    // -- low-level helpers --------------------------------------------------

    async fn get_text(
        &self,
        url: &str,
        timeout_secs: u64,
        headers: &[(&str, &str)],
    ) -> Result<String> {
        let mut req = self
            .client
            .get(url)
            .timeout(Duration::from_secs(timeout_secs));
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            bail!("HTTP {} for {}", status.as_u16(), redact(url));
        }
        Ok(body)
    }

    async fn get_json(&self, url: &str, timeout_secs: u64) -> Result<Value> {
        let body = self.get_text(url, timeout_secs, &[]).await?;
        Ok(serde_json::from_str(&body)?)
    }

    async fn get_json_ua(&self, url: &str, timeout_secs: u64, ua: &str) -> Result<Value> {
        let body = self
            .get_text(url, timeout_secs, &[("User-Agent", ua)])
            .await?;
        Ok(serde_json::from_str(&body)?)
    }
}

/// Strip query strings from URLs in error messages (signed tokens).
fn redact(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// Percent-encode a query component.
fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn vs(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn vso(v: &Value, key: &str) -> Option<String> {
    let s = vs(v, key);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn vi(v: &Value, key: &str) -> Option<i64> {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn varr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn vstrs(v: &Value, key: &str) -> Vec<String> {
    varr(v, key)
        .iter()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

fn browser_headers() -> Vec<(String, String)> {
    vec![("User-Agent".into(), BROWSER_UA.into())]
}

fn server_label(n: usize, quality: &str) -> String {
    let q = quality.trim();
    if q.is_empty() {
        format!("Server {n}")
    } else {
        format!("Server {n} · {q}")
    }
}

fn stream_option(n: usize, url: String, quality: &str) -> ServerOption {
    let mut o = ServerOption::new(server_label(n, quality), url, ServerKind::Stream);
    o.quality = if quality.trim().is_empty() {
        None
    } else {
        Some(quality.trim().to_owned())
    };
    o.headers = browser_headers();
    o
}

// ===========================================================================
// Movies: catalog / search / detail / watch race / download
// ===========================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatalogRow {
    Popular,
    MovieTop,
    SeriesTop,
}

impl CatalogRow {
    fn param(&self) -> &'static str {
        match self {
            CatalogRow::Popular => "popular",
            CatalogRow::MovieTop => "movie-top",
            CatalogRow::SeriesTop => "series-top",
        }
    }
}

fn title_from_meta(m: &Value) -> Title {
    let year_raw = vs(m, "year");
    let year = if year_raw.len() >= 4 {
        year_raw[..4].to_owned()
    } else {
        let rel = vs(m, "releaseInfo");
        if rel.len() >= 4 {
            rel[..4].to_owned()
        } else {
            String::new()
        }
    };
    Title {
        name: vs(m, "name"),
        media_type: {
            let t = vs(m, "type");
            if t.is_empty() {
                "movie".into()
            } else {
                t
            }
        },
        year,
        imdb_id: vso(m, "imdb_id").or_else(|| vso(m, "id")),
        poster: vso(m, "poster"),
        background: vso(m, "background"),
        rating: vs(m, "imdbRating"),
        genres: vstrs(m, "genres"),
        download_slug: None,
        download_site: None,
    }
}

fn title_from_catalog_item(m: &Value) -> Title {
    Title {
        name: {
            let t = vs(m, "title");
            if t.is_empty() {
                vs(m, "name")
            } else {
                t
            }
        },
        media_type: if m.get("series").and_then(Value::as_bool) == Some(true) {
            "series".into()
        } else {
            "movie".into()
        },
        year: vs(m, "year"),
        imdb_id: None,
        poster: vso(m, "poster"),
        background: None,
        rating: String::new(),
        genres: Vec::new(),
        download_slug: vso(m, "slug"),
        download_site: vso(m, "site"),
    }
}

impl ApiClient {
    /// One home row (Trending / Top movies / Top Rated TV Shows).
    pub async fn movies_catalog(&self, row: CatalogRow) -> Result<Vec<Title>> {
        let url = format!(
            "{MINTER_BASE}/api/resolve-movie?catalog={}",
            row.param()
        );
        let d = match self.get_json(&url, 25).await {
            Ok(d) => d,
            Err(_) => {
                self.get_json(
                    &format!("{WORKER_BASE}/api/resolve-movie?catalog={}", row.param()),
                    25,
                )
                .await?
            }
        };
        Ok(varr(&d, "metas")
            .iter()
            .map(title_from_meta)
            .filter(|t| !t.name.is_empty())
            .collect())
    }

    /// "New on Aayush TV" row (download-catalog item shape).
    pub async fn movies_new_row(&self) -> Result<Vec<Title>> {
        let d = self
            .get_json(&format!("{MINTER_BASE}/modlist-new.json"), 25)
            .await?;
        let items: &[Value] = match &d {
            Value::Array(a) => a,
            _ => varr(&d, "items"),
        };
        Ok(items
            .iter()
            .map(title_from_catalog_item)
            .filter(|t| !t.name.is_empty())
            .collect())
    }

    /// "Latest Added" row (movies, or TV when `tv` is true). No posters.
    pub async fn movies_latest_added(&self, tv: bool) -> Result<Vec<Title>> {
        let url = if tv {
            format!("{HOLLY_BASE}/?hollylatest=1&type=tvshows")
        } else {
            format!("{HOLLY_BASE}/?hollylatest=1")
        };
        let d = self.get_json(&url, 25).await?;
        let items: &[Value] = match &d {
            Value::Array(a) => a,
            _ => varr(&d, "items"),
        };
        Ok(items
            .iter()
            .map(title_from_catalog_item)
            .filter(|t| !t.name.is_empty())
            .collect())
    }

    /// Search, merging the same three legs as the site, deduped by
    /// normalised title+year. Download-catalog hits keep slug/site so
    /// download works without a second lookup.
    pub async fn movies_search(&self, query: &str) -> Result<Vec<Title>> {
        let q = enc(query);
        let dq_url = format!("{MINTER_BASE}/api/resolve-movie?dq={q}");
        let cm_url = format!("{CINEMETA_BASE}/catalog/movie/top/search={q}.json");
        let cs_url = format!("{CINEMETA_BASE}/catalog/series/top/search={q}.json");
        let holly_url = format!("{HOLLY_BASE}/?hollysearch={q}");
        let (dq, cm, cs, holly) = tokio::join!(
            self.get_json(&dq_url, 25),
            self.get_json(&cm_url, 25),
            self.get_json(&cs_url, 25),
            self.get_json(&holly_url, 25),
        );
        let mut out: Vec<Title> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut push = |t: Title, out: &mut Vec<Title>| {
            if !t.name.is_empty() && seen.insert(t.key()) {
                out.push(t);
            }
        };
        if let Ok(d) = dq {
            for item in varr(&d, "items") {
                push(title_from_catalog_item(item), &mut out);
            }
        }
        for (res, kind) in [(cm, "movie"), (cs, "series")] {
            if let Ok(d) = res {
                for m in varr(&d, "metas") {
                    let mut t = title_from_meta(m);
                    t.media_type = kind.into();
                    push(t, &mut out);
                }
            }
        }
        if let Ok(d) = holly {
            for item in varr(&d, "items") {
                push(title_from_catalog_item(item), &mut out);
            }
        }
        Ok(out)
    }

    /// Full detail. Titles without an IMDb id are matched by exact
    /// normalised title with year ±1 first (never first-hit blindly).
    pub async fn movie_detail(&self, title: &Title) -> Result<TitleDetail> {
        let mut imdb = title.imdb_id.clone();
        let mut media_type = title.media_type.clone();
        if imdb.as_deref().map_or(true, |i| !i.starts_with("tt")) {
            let found = self.movies_search(&title.name).await?;
            let want = norm_title(&title.name);
            let ty: i64 = title.year.parse().unwrap_or(0);
            let best = found.iter().find(|c| {
                c.imdb_id.is_some()
                    && norm_title(&c.name) == want
                    && (ty == 0 || (c.year.parse::<i64>().unwrap_or(0) - ty).abs() <= 1)
            });
            match best {
                Some(b) => {
                    imdb = b.imdb_id.clone();
                    media_type = b.media_type.clone();
                }
                None => bail!("no detail match for {}", title.name),
            }
        }
        let imdb = imdb.unwrap();
        let d = self
            .get_json(
                &format!("{CINEMETA_BASE}/meta/{media_type}/{imdb}.json"),
                25,
            )
            .await?;
        let m = d.get("meta").cloned().unwrap_or(Value::Null);
        let mut merged = title_from_meta(&m);
        merged.media_type = media_type;
        if merged.name.is_empty() {
            merged.name = title.name.clone();
        }
        if merged.year.is_empty() {
            merged.year = title.year.clone();
        }
        if merged.poster.is_none() {
            merged.poster = title.poster.clone();
        }
        if merged.background.is_none() {
            merged.background = title.background.clone();
        }
        if merged.rating.is_empty() {
            merged.rating = title.rating.clone();
        }
        merged.imdb_id = Some(imdb);
        merged.download_slug = title.download_slug.clone();
        merged.download_site = title.download_site.clone();
        // Known stale-id override carried over from the site.
        let mut tmdb_id = vi(&m, "moviedb_id");
        if norm_title(&merged.name) == "dhindora" {
            tmdb_id = Some(275204);
        }
        let episodes = varr(&m, "videos")
            .iter()
            .map(|v| EpisodeRef {
                season: vi(v, "season").unwrap_or(0),
                episode: vi(v, "episode").unwrap_or(0),
                title: vs(v, "title"),
                released: vso(v, "released"),
            })
            .collect();
        Ok(TitleDetail {
            title: merged,
            tmdb_id,
            overview: vs(&m, "description"),
            runtime: vs(&m, "runtime"),
            cast: vstrs(&m, "cast"),
            director: vstrs(&m, "director"),
            episodes,
        })
    }

    pub async fn subtitles(
        &self,
        imdb: &str,
        media_type: &str,
        season: i64,
        episode: i64,
    ) -> Result<Vec<Subtitle>> {
        let url = if media_type == "series" {
            format!("{SUBS_BASE}/series/{imdb}:{season}:{episode}.json")
        } else {
            format!("{SUBS_BASE}/movie/{imdb}.json")
        };
        let d = self.get_json(&url, 25).await?;
        let mut seen = HashSet::new();
        Ok(varr(&d, "subtitles")
            .iter()
            .filter_map(|s| {
                let url = vso(s, "url")?;
                if seen.insert(url.clone()) {
                    Some(Subtitle {
                        lang: vs(s, "lang"),
                        url,
                    })
                } else {
                    None
                }
            })
            .collect())
    }

    /// Batch poster fix for titles whose poster 404s (≤40 ids).
    pub async fn posters(&self, imdb_ids: &[String]) -> Result<HashMap<String, String>> {
        if imdb_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids = imdb_ids
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let d = self
            .get_json(
                &format!("{MINTER_BASE}/api/resolve-movie?posters={}", enc(&ids)),
                25,
            )
            .await?;
        let mut out = HashMap::new();
        if let Some(obj) = d.get("posters").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(u) = v.as_str() {
                    out.insert(k.clone(), u.to_owned());
                }
            }
        }
        Ok(out)
    }
}

fn norm_title(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// --- Watch: race every native server, first playable wins -------------------
//
// Embed-only servers from the site are skipped (no WebView). Each resolver
// returns at most one ServerOption with a placeholder label; the race
// renumbers by arrival order, so the UI only ever sees Server 1..N.

impl ApiClient {
    async fn watch_server1(&self, tmdb: i64, t: &str, se: i64, ep: i64) -> Option<ServerOption> {
        let url = format!(
            "{MINTER_BASE}/api/resolve-movie?watch={tmdb}&type={t}&se={se}&ep={ep}&hevc=0"
        );
        let body = self.get_text(&url, 35, &[]).await.ok()?;
        if body.trim_start().starts_with("#EXTM3U") {
            // Manifest text: hand the player the manifest URL form instead.
            let manifest_url = format!(
                "{MINTER_BASE}/api/resolve-movie?watch={tmdb}&type={t}&se={se}&ep={ep}&hevc=1"
            );
            return Some(stream_option(0, manifest_url, ""));
        }
        let d: Value = serde_json::from_str(&body).ok()?;
        let titan = vso(&d, "titanUrl")?;
        // Plain UA, no Referer — browser headers get bot-challenged here.
        let s = self.get_json_ua(&titan, 25, PLAIN_UA).await.ok()?;
        let first = varr(&s, "streams").first()?;
        let stream_url = vso(first, "url")?;
        Some(stream_option(0, stream_url, "720p"))
    }

    async fn watch_server2(&self, tmdb: i64, t: &str, se: i64, ep: i64) -> Option<ServerOption> {
        let url =
            format!("{VM_BASE}/nexus-api/nexus?tmdb={tmdb}&type={t}&se={se}&ep={ep}&list=1");
        let d = self.get_json(&url, 35).await.ok()?;
        for s in varr(&d, "sources") {
            if let Some(u) = vso(s, "url") {
                return Some(stream_option(0, u, &vs(s, "quality")));
            }
        }
        None
    }

    async fn watch_server3(&self, tmdb: i64, t: &str, se: i64, ep: i64) -> Option<ServerOption> {
        // Uncached mints can take 20–40 s; long timeout, race doesn't wait.
        let url = format!(
            "{VM_BASE}/cinesrc-api/cinesrc?tmdb={tmdb}&type={t}&season={se}&episode={ep}&manifest=1"
        );
        let body = self.get_text(&url, 50, &[]).await.ok()?;
        if body.trim_start().starts_with("#EXTM3U") {
            Some(stream_option(0, url, "1080p"))
        } else {
            None
        }
    }

    async fn watch_server6(&self, tmdb: i64, t: &str, se: i64, ep: i64) -> Option<ServerOption> {
        let url = format!("{MINTER_BASE}/api/resolve-movie?astra={tmdb}&type={t}&se={se}&ep={ep}");
        let d = self.get_json(&url, 35).await.ok()?;
        let first = varr(&d, "sources").first()?;
        Some(stream_option(0, vso(first, "url")?, &vs(first, "quality")))
    }

    async fn watch_server7(&self, tmdb: i64, t: &str, se: i64, ep: i64) -> Option<ServerOption> {
        let url = format!("{VM_BASE}/filix-api/filix?tmdb={tmdb}&type={t}&se={se}&ep={ep}");
        let body = self.get_text(&url, 35, &[]).await.ok()?;
        if body.trim_start().starts_with("#EXTM3U") {
            return Some(stream_option(0, url, ""));
        }
        let d: Value = serde_json::from_str(&body).ok()?;
        let first = varr(&d, "sources").first()?;
        Some(stream_option(0, vso(first, "url")?, &vs(first, "quality")))
    }

    async fn watch_server8(&self, title: &Title) -> Option<ServerOption> {
        if title.is_series() {
            return None;
        }
        let url = format!(
            "{HOLLY_BASE}/?holly={}&year={}&imdb={}",
            enc(&title.name),
            enc(&title.year),
            enc(title.imdb_id.as_deref().unwrap_or(""))
        );
        let d = self.get_json(&url, 35).await.ok()?;
        if d.get("ok").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let hls = vso(&d, "hls")?;
        let q = vs(&d, "quality");
        let quality = if q.is_empty() {
            String::new()
        } else if q.ends_with('p') {
            q
        } else {
            format!("{q}p")
        };
        Some(stream_option(0, hls, &quality))
    }

    /// Race all native watch servers. Servers are yielded on the returned
    /// channel as they resolve (labelled Server 1..N in arrival order);
    /// the channel closes when every resolver has answered or timed out.
    /// Dropping the receiver cancels interest (tasks finish in background).
    pub fn watch_race(
        &self,
        detail: &TitleDetail,
        season: i64,
        episode: i64,
    ) -> tokio::sync::mpsc::Receiver<ServerOption> {
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let Some(tmdb) = detail.tmdb_id else {
            return rx;
        };
        let client = self.clone();
        let title = detail.title.clone();
        tokio::spawn(async move {
            let t = if title.is_series() { "tv" } else { "movie" };
            let mut set: JoinSet<Option<ServerOption>> = JoinSet::new();
            {
                let c = client.clone();
                set.spawn(async move { c.watch_server3(tmdb, t, season, episode).await });
                let c = client.clone();
                set.spawn(async move { c.watch_server1(tmdb, t, season, episode).await });
                let c = client.clone();
                let title8 = title.clone();
                set.spawn(async move { c.watch_server8(&title8).await });
                let c = client.clone();
                set.spawn(async move { c.watch_server2(tmdb, t, season, episode).await });
                let c = client.clone();
                set.spawn(async move { c.watch_server6(tmdb, t, season, episode).await });
                let c = client.clone();
                set.spawn(async move { c.watch_server7(tmdb, t, season, episode).await });
            }
            let mut n = 0usize;
            let mut seen: HashSet<String> = HashSet::new();
            while let Some(joined) = set.join_next().await {
                if let Ok(Some(mut opt)) = joined {
                    if seen.insert(opt.url.clone()) {
                        n += 1;
                        opt.label = server_label(n, opt.quality.as_deref().unwrap_or(""));
                        if tx.send(opt).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
        rx
    }

    /// Collect the watch race into a list, giving up after `cap`
    /// (slow servers that arrive later are dropped).
    pub async fn watch_servers(
        &self,
        detail: &TitleDetail,
        season: i64,
        episode: i64,
        cap: Duration,
    ) -> Vec<ServerOption> {
        let mut rx = self.watch_race(detail, season, episode);
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + cap;
        loop {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(opt)) => out.push(opt),
                _ => break,
            }
        }
        out
    }

    // --- Download -----------------------------------------------------------

    /// Download qualities for a movie. Tapping one = open `download_url`
    /// externally; it 302s to the file page (no raw file URL exists).
    /// Azure minter only — the Worker copy returns noSource for dlall.
    pub async fn download_qualities(&self, title: &Title) -> Result<Vec<DownloadQuality>> {
        let mut url = format!(
            "{MINTER_BASE}/api/resolve-movie?dlall={}&year={}",
            enc(&title.name),
            enc(&title.year)
        );
        if let (Some(slug), Some(site)) = (&title.download_slug, &title.download_site) {
            url.push_str(&format!("&site={}&slug={}", enc(site), enc(slug)));
        }
        let d = self.get_json(&url, 40).await?;
        if d.get("noSource").and_then(Value::as_bool) == Some(true) {
            return Ok(Vec::new());
        }
        Ok(varr(&d, "qualities")
            .iter()
            .filter_map(|q| {
                Some(DownloadQuality {
                    quality: vs(q, "quality"),
                    size: vs(q, "size"),
                    filename: vs(q, "filename"),
                    download_url: vso(q, "downloadUrl")?,
                })
            })
            .collect())
    }

    /// Series download packs/episodes as raw JSON (shape varies by
    /// source); flatten with `series_download_options`.
    pub async fn series_download(&self, title: &Title) -> Result<Value> {
        let mut url = format!(
            "{MINTER_BASE}/api/resolve-movie?series={}&year={}",
            enc(&title.name),
            enc(&title.year)
        );
        if let (Some(slug), Some(site)) = (&title.download_slug, &title.download_site) {
            url.push_str(&format!("&site={}&slug={}", enc(site), enc(slug)));
        }
        self.get_json(&url, 40).await
    }
}

/// Flatten a series-download response into (label, quality) pairs:
/// season packs first, then per-episode qualities.
pub fn series_download_options(d: &Value) -> Vec<(String, DownloadQuality)> {
    let mut out = Vec::new();
    let take = |label: String, q: &Value, out: &mut Vec<(String, DownloadQuality)>| {
        if let Some(url) = vso(q, "downloadUrl") {
            out.push((
                label,
                DownloadQuality {
                    quality: vs(q, "quality"),
                    size: vs(q, "size"),
                    filename: vs(q, "filename"),
                    download_url: url,
                },
            ));
        }
    };
    for season in varr(d, "seasons") {
        let sn = vi(season, "season").unwrap_or(0);
        for pack in varr(season, "packs") {
            take(format!("Season {sn} pack"), pack, &mut out);
        }
        for ep in varr(season, "episodes") {
            let label = {
                let l = vs(ep, "label");
                if l.is_empty() {
                    format!("S{sn}E{}", vi(ep, "ep").unwrap_or(0))
                } else {
                    l
                }
            };
            for q in varr(ep, "qualities") {
                take(label.clone(), q, &mut out);
            }
        }
    }
    out
}

// ===========================================================================
// Channels — ported from the Flutter app's channels.dart (which ported the
// site): regular snapshot + indie NP playlist + India/Nepal health-checked
// list + Samsung TV Plus India + Premium (bundled list, native resolver) +
// free direct. Same merge/group/category/online-first rules. No source
// names are ever shown — Server 1..N only.
// ===========================================================================

pub const CHANNEL_CATEGORIES: &[&str] = &[
    "📋 All Channels",
    "⭐ Premium",
    "🇳🇵 Nepali TV",
    "📰 News",
    "🎭 Entertainment",
    "🎬 Movies",
    "🏏 Sports",
    "🧸 Kids",
    "🎵 Music",
    "🌿 Discovery",
    "🕉 Religious",
    "🌍 International",
    "📺 Other",
];
pub const PREMIUM_CATEGORY: &str = "⭐ Premium";

const YT_LIVE: &[(&str, &str)] = &[
    ("kantipur", "kantipurtvhd"),
    ("ap1", "ap1hdtelevision"),
    ("himalayatv", "himalayatvnepal"),
    ("nepaltv", "nepaltelevision"),
    ("primetimes", "PrimeTelevisionHD"),
    ("image", "imagetvchannel"),
    ("avenues", "avenueskhabar"),
    ("mountaintv", "mountaintvofficial"),
    ("news24", "news24tvchannel"),
    ("sagarmatha", "sagarmathatvnepal"),
    ("janata", "janatatelevisionn"),
    ("ntvnews", "ntvnewsnepal"),
    ("ntvplus", "ntvplusnepal"),
    ("galaxy4k", "galaxy4k"),
    ("kantipurmax", "kantipurmaxhd"),
    ("yohotv", "yohotv"),
    ("businessplus", "businessplustelevision3224"),
    ("global", "globaltvhd"),
];

const DEAD_URLS: &[&str] = &[
    "streaming.tvnepal.com:19360/",
    "truestreamz.com/broadcaster/INDIGENOUS",
    "ktvmax2025/",
    "103.148.210.190:8000/",
    "ktvhdsg.ekantipur.com:8443/high_quality_85840165/",
];

pub fn clean_channel_name(name: &str) -> String {
    name.replace("Telivision", "Television")
        .replace("Indegenous", "Indigenous")
        .replace("Sahara Shamay", "Sahara Samaya")
}

/// Strip "(1080p)"/"[HD]" style suffixes for display.
pub fn display_channel_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' || c == '[' {
            let close = if c == '(' { ')' } else { ']' };
            let mut inner = String::new();
            let mut closed = false;
            for n in chars.by_ref() {
                if n == close {
                    closed = true;
                    break;
                }
                inner.push(n);
            }
            let tag = inner.trim().to_lowercase();
            if closed
                && matches!(
                    tag.as_str(),
                    "1080p" | "720p" | "576p" | "480p" | "360p" | "4k" | "uhd" | "fhd" | "hd"
                        | "sd" | "geo-blocked"
                )
            {
                continue;
            }
            out.push(c);
            out.push_str(&inner);
            if closed {
                out.push(close);
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn channel_norm(s: &str) -> String {
    // Drop bracketed parts, split digit/letter, drop quality words,
    // keep [a-z0-9] only, then strip trailing quality tags repeatedly.
    let lower = s.to_lowercase();
    let mut no_brackets = String::new();
    let mut depth = 0i32;
    for c in lower.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => no_brackets.push(c),
            _ => {}
        }
    }
    let mut spaced = String::new();
    let mut prev: Option<char> = None;
    for c in no_brackets.chars() {
        if prev.map_or(false, |p| p.is_ascii_digit()) && c.is_ascii_alphabetic() {
            spaced.push(' ');
        }
        spaced.push(c);
        prev = Some(c);
    }
    let mut n: String = spaced
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            !matches!(
                *w,
                "1080p" | "720p" | "576p" | "480p" | "360p" | "4k" | "uhd" | "fhd" | "hd" | "sd"
            )
        })
        .collect();
    loop {
        let mut stripped = false;
        for tag in ["1080p", "720p", "576p", "480p", "360p", "4k", "uhd", "fhd", "hd", "sd"] {
            if let Some(rest) = n.strip_suffix(tag) {
                n = rest.to_owned();
                stripped = true;
            }
        }
        if !stripped {
            break;
        }
    }
    n
}

fn yt_key(name: &str) -> String {
    let mut k: String = name
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    for suffix in ["television", "channel", "hd", "tv"] {
        if let Some(rest) = k.strip_suffix(suffix) {
            k = rest.to_owned();
            break;
        }
    }
    k
}

fn yt_handle(key: &str) -> Option<&'static str> {
    YT_LIVE.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn is_dead_regular(v: &ChannelVariant) -> bool {
    if matches!(v.origin.as_str(), "premium" | "indie" | "free") {
        return false;
    }
    if v.url.is_some() || !v.alt_urls.is_empty() {
        return false;
    }
    yt_handle(&yt_key(&v.name)).is_none()
}

pub fn classify_channel(name: &str) -> &'static str {
    let n = clean_channel_name(name).to_lowercase();
    let n = n.trim();
    if n.contains("france 24") {
        return "📰 News";
    }
    if ["kantipur", "national gold", "indigenous television"]
        .iter()
        .any(|w| n.contains(w))
    {
        return "🇳🇵 Nepali TV";
    }
    if n.contains("disney international") {
        return "🎭 Entertainment";
    }
    if n == "wow" || n == "smile" || n.contains("wwe") {
        return "🎭 Entertainment";
    }
    let has = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    if has(&[
        "sport", "espn", "ten 1", "ten 2", "ten 3", "ten 5", "1 sport", "setanta", "dd sports",
        "ptv sports", "action sports", "a sports", "npl live",
    ]) {
        return "🏏 Sports";
    }
    if has(&[
        "cbeebies", "baby tv", "nick", "cartoon", "pogo", "disney", "hungama", "discovery kids",
        "lolly kids", "sonic",
    ]) {
        return "🧸 Kids";
    }
    if has(&[
        "music", "mtv", "vh1", "9x", "mastii", "sangeet", "b4u music", "sony mix", "zoom",
        "zing", "etc bollywood", "e 24", "ary musik", "insync", "bindass", "m tunes", "i love",
    ]) {
        return "🎵 Music";
    }
    if has(&[
        "discovery", "nat geo", "national geographic", "animal planet", "tlc", "history tv",
        "bbc earth", "cgtn doc", "investigation", "kangba",
    ]) {
        return "🌿 Discovery";
    }
    if has(&[
        "bhakti", "darshan", "deep tv", "dharma", "omkar", "satsang", "shadhna", "aastha",
        "sanskar", "peace tv", "peace of mind", "madani", "daystar", "tbn", "angel tv", "god tv",
        "ary qtv", "divya", "siddhababa",
    ]) {
        return "🕉 Religious";
    }
    if has(&[
        "hbo", "cinemax", "cinema", " movies", "movie ", "max hd", "sony pix", "pix ", "wb",
        "filmy", "lotus", "pictures", "gold", "cineplex", "manoranjan", "house full",
        "utv movies", "dabangg", "bhojpuri cinema", "b4u", "sony max", "zee bollywood",
        "zee classic", "zee action", "and pictures", "cinemaworld", "star utsav movies",
        "star gold",
    ]) {
        return "🎬 Movies";
    }
    if has(&[
        "news", "samachar", "tv today", "abc news", "cnn", "bbc news", "ndtv", "aajtak",
        "republic", "ary news", "ptv world", "trt", "al jazeera", "france 24", "dw-tv",
        "rt english", "times now", "cgtn", "voa", "earth news", "satya tathya", "sarokar",
        "news x", "abp", "zee news", "india news", "india tv", "dd news", "ntv news", "araniko",
        "rapti darpan", "capital tv", "global tv", "business plus", "btv business",
        "zee business", "good times", "samaya", "dd kishan",
    ]) {
        return "📰 News";
    }
    if has(&[
        "nhk", "arirang", "tv 5 monde", "cuba", "tve", "kbs korea", "abc australia", "xizang",
        "ua tv", "ary digital", "ary family", "ary zindagi", "hum sitaray", "akash bangla",
        "fashion tv", "cinemachi", "wow ", "smile ", "go to luxe", "gtv",
    ]) {
        return "🌍 International";
    }
    if has(&[
        "colors", "zee tv", "zee anmol", "zee cafe", "star plus", "star bharat", "star world",
        "star life", "star jalsha", "star utsav", "sony entertainment", "sony sab", "sony pal",
        "and tv", "rishtey", "anjan", "hum masala", "sahara", "dangal", "dd national",
        "dd bharati", "ptc punjabi", "disney international", "comedy central", "axn",
        "and pictures hd",
    ]) {
        return "🎭 Entertainment";
    }
    if has(&[
        "nepal", "kantipur", "ap1", "himalaya", "sagarmatha", "avenues", "mountain tv",
        "galaxy 4k", "prime times", "janata", "makalu", "metv", "yoho", "ntv", "image hd",
        "gandaki", "itv nepal", "trishuli", "nice television", "bagmati", "everest tv",
        "mithila", "deuti", "kisan tv", "paryawaran", "rajya", "kalika", "fewa", "kastamandap",
        "indigenous", "education tv", "krishi", "newa", "bhadgaun", "channel 4 nepal", "tharu",
        "sajha tv", "team tv", "moonlight", "namaste tv", "buddha", "bhairahawa", "tv 1 hd",
        "lumbini", "tv birgunj", "janakpur", "zee nepal", "bhojpuri", "suryodaya", "aam nepali",
        "gnnhd", "akash television", "a1 tv", "subhayatra", "saptarangi", "red tv", "yes tv",
        "gorkha", "indreni", "prithivi", "m star", "bijaykilla", "janaki", "tilotamma",
        "devdaha", "city one", "samata", "pokhara", "channel ace", "arena", "birat", "appan",
        "my tv", "mukundasen", "national gold", "jansanchar", "him shikhar", "space 4k",
        "himalaya premium", "bm hd", "health television", "vidyalaya", "bodhi", "mega tv",
        "universal tv", "life ok nepal", "nepal mandal", "nari", "sanghu", "buddha awaaz",
        "news 24",
    ]) {
        return "🇳🇵 Nepali TV";
    }
    "📺 Other"
}

fn group_category(group: &str) -> Option<&'static str> {
    let t = group.to_lowercase();
    if t.contains("news") || t.contains("business") {
        Some("📰 News")
    } else if t.contains("movie") || t.contains("cinema") {
        Some("🎬 Movies")
    } else if t.contains("music") {
        Some("🎵 Music")
    } else if t.contains("sport") {
        Some("🏏 Sports")
    } else if t.contains("kids") || t.contains("children") {
        Some("🧸 Kids")
    } else if t.contains("relig") || t.contains("devotion") {
        Some("🕉 Religious")
    } else if t.contains("documentary") || t.contains("infotainment") || t.contains("discovery") {
        Some("🌿 Discovery")
    } else if t.contains("entertainment") || t.contains("lifestyle") {
        Some("🎭 Entertainment")
    } else {
        None
    }
}

struct RawChannel {
    id: String,
    name: String,
    logo: String,
    group: String,
    url: String,
    needs_headers: bool,
}

fn playlist_attr(line: &str, attr: &str) -> String {
    let needle = format!("{attr}=\"");
    match line.find(&needle) {
        Some(i) => {
            let rest = &line[i + needle.len()..];
            match rest.find('"') {
                Some(j) => rest[..j].to_owned(),
                None => String::new(),
            }
        }
        None => String::new(),
    }
}

fn parse_playlist(text: &str, prefix: &str) -> Vec<RawChannel> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for i in 0..lines.len() {
        let line = lines[i].trim();
        if !line.starts_with("#EXTINF:") {
            continue;
        }
        let logo = playlist_attr(line, "tvg-logo");
        let group = playlist_attr(line, "group-title");
        let name = line
            .rsplit(',')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        let mut url: Option<String> = None;
        let mut needs_headers = false;
        for next_raw in &lines[i + 1..] {
            let next = next_raw.trim();
            if next.is_empty() {
                continue;
            }
            if next.starts_with("#EXTINF:") {
                break;
            }
            if next.starts_with('#') {
                let up = next.to_uppercase();
                if (up.starts_with("#EXTVLCOPT:")
                    && (up.contains("HTTP-REFERRER") || up.contains("HTTP-USER-AGENT")))
                    || up.starts_with("#EXTHTTP")
                {
                    needs_headers = true;
                }
                continue;
            }
            url = Some(next.to_owned());
            break;
        }
        if !name.is_empty() {
            if let Some(url) = url {
                out.push(RawChannel {
                    id: format!("{prefix}-{}", out.len()),
                    name,
                    logo,
                    group,
                    url,
                    needs_headers,
                });
            }
        }
    }
    out
}

fn usable_extra(ch: &RawChannel) -> bool {
    let u = &ch.url;
    if !u.starts_with("https://") {
        return false;
    }
    // Bare-IP hosts are unreliable / blocked.
    let host = u[8..].split(['/', ':']).next().unwrap_or("");
    if host.starts_with('[')
        || (!host.is_empty()
            && host
                .split('.')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())))
    {
        return false;
    }
    if ch.needs_headers {
        return false;
    }
    let lower = u.to_lowercase();
    let path = lower.split('?').next().unwrap_or("");
    if path.ends_with(".mpd") || path.ends_with(".ts") {
        return false;
    }
    let name_lower = ch.name.to_lowercase();
    if name_lower.contains("geo-blocked") || name_lower.contains("geo blocked") {
        return false;
    }
    true
}

impl ApiClient {
    /// Full merged channel list, grouped into cards, sorted by category
    /// priority then name (call `sort_channels_online_first` for the
    /// site's online-on-top order). Any single source failing is fine.
    pub async fn channels(&self) -> Result<Vec<ChannelGroup>> {
        let tech_url = format!("{SITE_BASE}/channels-cache.json?v=3");
        let (tech, indie, extra1, extra2) = tokio::join!(
            self.get_json(&tech_url, 15),
            self.get_text("https://iptv-org.github.io/iptv/countries/np.m3u", 15, &[]),
            self.get_text(
                "https://iptv-nexus-xtream.bulutworks.workers.dev/m3u?country=in,np&online=1",
                20,
                &[],
            ),
            self.get_text(
                "https://raw.githubusercontent.com/BuddyChewChew/app-m3u-generator/main/playlists/samsungtvplus_in.m3u",
                20,
                &[],
            ),
        );

        let mut merged: Vec<ChannelVariant> = Vec::new();
        let mut by_norm: HashMap<String, usize> = HashMap::new();
        let mut preset_cat: HashMap<String, &'static str> = HashMap::new();

        if let Ok(tech) = tech {
            for e in varr(&tech, "channels") {
                let v = ChannelVariant {
                    id: vs(e, "id"),
                    name: vs(e, "name"),
                    logo: vs(e, "logo"),
                    origin: "regular".into(),
                    url: None,
                    alt_urls: Vec::new(),
                    premium_key: None,
                };
                by_norm.entry(channel_norm(&v.name)).or_insert(merged.len());
                merged.push(v);
            }
        }

        fn attach_or_add(
            merged: &mut Vec<ChannelVariant>,
            by_norm: &mut HashMap<String, usize>,
            preset_cat: &mut HashMap<String, &'static str>,
            ch: RawChannel,
            extra: bool,
        ) {
            if DEAD_URLS.iter().any(|d| ch.url.contains(d)) {
                return;
            }
            let norm = channel_norm(&ch.name);
            let key = if norm == "kantipurtv" {
                "kantipur".to_owned()
            } else {
                norm.clone()
            };
            if let Some(&idx) = by_norm.get(&key) {
                let hit = &mut merged[idx];
                if !hit.alt_urls.contains(&ch.url) && (!extra || hit.alt_urls.len() < 4) {
                    hit.alt_urls.push(ch.url);
                }
            } else {
                let v = ChannelVariant {
                    id: ch.id,
                    name: ch.name.clone(),
                    logo: ch.logo,
                    origin: "indie".into(),
                    url: Some(ch.url),
                    alt_urls: Vec::new(),
                    premium_key: None,
                };
                if extra {
                    let by_name = classify_channel(&ch.name);
                    let cat = if by_name == "🇳🇵 Nepali TV" {
                        Some(by_name)
                    } else {
                        group_category(&ch.group)
                    };
                    if let Some(cat) = cat {
                        preset_cat.insert(v.id.clone(), cat);
                    }
                }
                by_norm.entry(norm).or_insert(merged.len());
                merged.push(v);
            }
        }

        if let Ok(text) = indie {
            for ch in parse_playlist(&text, "indie") {
                attach_or_add(&mut merged, &mut by_norm, &mut preset_cat, ch, false);
            }
        }
        for (res, prefix) in [(extra1, "ch2"), (extra2, "ch3")] {
            if let Ok(text) = res {
                for mut ch in parse_playlist(&text, prefix) {
                    if !usable_extra(&ch) {
                        continue;
                    }
                    if !ch.logo.starts_with("https://") {
                        ch.logo = String::new();
                    }
                    attach_or_add(&mut merged, &mut by_norm, &mut preset_cat, ch, true);
                }
            }
        }

        // Bundled Premium list (163 channels at bundle time).
        if let Ok(list) = serde_json::from_str::<Value>(PREMIUM_CHANNELS_JSON) {
            if let Value::Array(items) = list {
                for e in &items {
                    let v = ChannelVariant {
                        id: vs(e, "id"),
                        name: vs(e, "name"),
                        logo: vs(e, "logo"),
                        origin: "premium".into(),
                        url: None,
                        alt_urls: Vec::new(),
                        premium_key: vso(e, "key"),
                    };
                    preset_cat.insert(v.id.clone(), PREMIUM_CATEGORY);
                    by_norm.entry(channel_norm(&v.name)).or_insert(merged.len());
                    merged.push(v);
                }
            }
        }

        let free = ChannelVariant {
            id: "free-speed-sport-1".into(),
            name: "Speed Sport 1".into(),
            logo: "https://thumb.wikimedia.org/wikipedia/commons/thumb/d/d1/Speed_Channel.svg/500px-Speed_Channel.svg.png".into(),
            origin: "free".into(),
            url: Some(
                "https://linear-599.frequency.stream/dist/stirr/599/hls/master/playlist.m3u8"
                    .into(),
            ),
            alt_urls: Vec::new(),
            premium_key: None,
        };
        if !by_norm.contains_key(&channel_norm(&free.name)) {
            merged.push(free);
        }

        // Clean names, classify, drop test entries, exact dedupe.
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut seen_urls: HashSet<String> = HashSet::new();
        let mut seen_names: HashSet<String> = HashSet::new();
        let mut entries: Vec<(ChannelVariant, &'static str)> = Vec::new();
        for mut v in merged {
            let name = clean_channel_name(&v.name);
            let trimmed = name.trim().to_lowercase();
            if trimmed == "test"
                || (trimmed.starts_with("test")
                    && trimmed[4..].chars().all(|c| c.is_ascii_digit())
                    && trimmed.len() > 4)
            {
                continue;
            }
            let cat = preset_cat
                .get(&v.id)
                .copied()
                .unwrap_or_else(|| classify_channel(&name));
            let name_key = format!(
                "{cat}|{}",
                name.to_lowercase()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '+')
                    .collect::<String>()
            );
            if seen_ids.contains(&v.id) {
                continue;
            }
            if let Some(u) = &v.url {
                if seen_urls.contains(u) {
                    continue;
                }
            }
            if seen_names.contains(&name_key) {
                continue;
            }
            seen_ids.insert(v.id.clone());
            if let Some(u) = &v.url {
                seen_urls.insert(u.clone());
            }
            seen_names.insert(name_key);
            v.name = name;
            entries.push((v, cat));
        }

        // Group same-name variants into one card (Server options).
        let mut group_order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<(ChannelVariant, &'static str)>> = HashMap::new();
        for e in entries {
            let norm = channel_norm(&e.0.name);
            let key = if norm.is_empty() { e.0.id.clone() } else { norm };
            if !groups.contains_key(&key) {
                group_order.push(key.clone());
            }
            groups.entry(key).or_default().push(e);
        }

        fn variant_score(v: &ChannelVariant) -> i32 {
            let hd = v
                .name
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|w| w.eq_ignore_ascii_case("hd"));
            (if hd { 0 } else { 2 }) + (if v.origin == "premium" { 1 } else { 0 })
        }

        let mut out: Vec<ChannelGroup> = Vec::new();
        for key in group_order {
            let mut variants = groups.remove(&key).unwrap_or_default();
            // Stable sort: HD first, premium after regular, site order kept.
            variants.sort_by_key(|(v, _)| variant_score(v));
            let (main, main_cat) = variants[0].clone();
            let mut cats: Vec<String> = Vec::new();
            for (v, cat) in &variants {
                if !cats.iter().any(|c| c == cat) {
                    cats.push((*cat).to_owned());
                }
                if v.origin == "premium" {
                    let c = classify_channel(&v.name);
                    if !cats.iter().any(|x| x == c) {
                        cats.push(c.to_owned());
                    }
                }
            }
            let mut g = ChannelGroup {
                name: main.name.clone(),
                logo: if main.name.trim().eq_ignore_ascii_case("npl live") {
                    String::new()
                } else {
                    main.logo.clone()
                },
                category: main_cat.to_owned(),
                categories: cats,
                variants: variants.into_iter().map(|(v, _)| v).collect(),
                tier: 0,
                yt_key: String::new(),
                yt_video_id: None,
            };
            // Online tier: dead group = offline; official-live-only =
            // checking until probed.
            if g.variants.iter().all(is_dead_regular) {
                g.tier = 2;
            } else {
                let mut key = String::new();
                let mut only = true;
                for v in &g.variants {
                    if is_dead_regular(v) {
                        continue;
                    }
                    let k = yt_key(&v.name);
                    if matches!(v.origin.as_str(), "premium" | "indie" | "free")
                        || v.url.is_some()
                        || !v.alt_urls.is_empty()
                        || yt_handle(&k).is_none()
                    {
                        only = false;
                        break;
                    }
                    key = k;
                }
                if only && !key.is_empty() {
                    g.yt_key = key;
                    g.tier = 1;
                }
            }
            out.push(g);
        }

        const PRIO: &[&str] = &[
            "🇳🇵 Nepali TV",
            "🏏 Sports",
            "⭐ Premium",
            "📰 News",
            "🎭 Entertainment",
            "🎬 Movies",
            "🧸 Kids",
            "🎵 Music",
            "🌿 Discovery",
            "🕉 Religious",
            "🌍 International",
            "📺 Other",
        ];
        out.sort_by(|a, b| {
            let pa = PRIO.iter().position(|c| *c == a.category).unwrap_or(99);
            let pb = PRIO.iter().position(|c| *c == b.category).unwrap_or(99);
            pa.cmp(&pb).then_with(|| {
                display_channel_name(&a.name)
                    .to_lowercase()
                    .cmp(&display_channel_name(&b.name).to_lowercase())
            })
        });
        Ok(out)
    }

    /// Probe an official-live-only group; sets tier 0 (live) or 2.
    pub async fn probe_channel_yt(&self, g: &mut ChannelGroup) {
        if g.yt_key.is_empty() {
            return;
        }
        let Some(handle) = yt_handle(&g.yt_key) else {
            g.tier = 2;
            return;
        };
        let url = format!("{WORKER_BASE}/api/stream?ytlive={}", enc(handle));
        let Ok(d) = self.get_json(&url, 12).await else {
            g.tier = 2;
            return;
        };
        if d.get("live").and_then(Value::as_bool) != Some(true) {
            g.tier = 2;
            return;
        }
        let Some(video_id) = vso(&d, "videoId") else {
            g.tier = 2;
            return;
        };
        // Verify the live video really belongs to the official channel.
        let oembed = format!(
            "https://www.youtube.com/oembed?url={}&format=json",
            enc(&format!("https://www.youtube.com/watch?v={video_id}"))
        );
        match self.get_json(&oembed, 12).await {
            Ok(o) => {
                let author = vs(&o, "author_url").to_lowercase();
                if author.ends_with(&format!("/@{}", handle.to_lowercase())) {
                    g.yt_video_id = Some(video_id);
                    g.tier = 0;
                } else {
                    g.tier = 2;
                }
            }
            Err(_) => g.tier = 2,
        }
    }

    async fn ch_resolve(&self, u: &str) -> Option<String> {
        let url = format!("{WORKER_BASE}/api/stream?chresolve={}", enc(u));
        let d = self.get_json(&url, 8).await.ok()?;
        let resolved = vso(&d, "url")?;
        if resolved.starts_with("https://") {
            Some(resolved)
        } else {
            None
        }
    }

    /// Premium resolve: native (hls/dash/direct) servers only, best
    /// first, labelled Server 1..N. Azure minter first (Premium native
    /// fails from Worker egress for some channels), Worker fallback.
    /// Embed-only results are skipped — no WebView in the app.
    pub async fn premium_resolve(&self, key: &str) -> Vec<ServerOption> {
        for base in [MINTER_BASE, WORKER_BASE] {
            let url = format!("{base}/api/resolve?ch={}", enc(key));
            if let Ok(d) = self.get_json(&url, 15).await {
                let mut out: Vec<ServerOption> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                let sources: Vec<Value> = if varr(&d, "sources").is_empty() {
                    match vso(&d, "url") {
                        Some(u) => vec![serde_json::json!({"kind": "hls", "url": u})],
                        None => Vec::new(),
                    }
                } else {
                    varr(&d, "sources").to_vec()
                };
                for s in &sources {
                    let kind = vs(s, "kind");
                    if matches!(kind.as_str(), "hls" | "dash" | "direct") {
                        if let Some(u) = vso(s, "url") {
                            if seen.insert(u.clone()) {
                                let n = out.len() + 1;
                                out.push(stream_option(n, u, ""));
                            }
                        }
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
        Vec::new()
    }

    /// Resolve every native-playable server for a channel group, in
    /// order, labelled Server 1..N (max 6).
    pub async fn channel_servers(&self, g: &ChannelGroup) -> Vec<ServerOption> {
        let mut out: Vec<ServerOption> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut add = |url: String, out: &mut Vec<ServerOption>| {
            if seen.insert(url.clone()) {
                let n = out.len() + 1;
                out.push(stream_option(n, url, ""));
            }
        };
        for v in &g.variants {
            if is_dead_regular(v) {
                continue;
            }
            if v.origin == "premium" {
                if let Some(key) = &v.premium_key {
                    for opt in self.premium_resolve(key).await {
                        add(opt.url, &mut out);
                    }
                }
            } else if let Some(u) = &v.url {
                let resolved = if u.to_lowercase().contains(".m3u8") {
                    u.clone()
                } else {
                    self.ch_resolve(u).await.unwrap_or_else(|| u.clone())
                };
                add(resolved, &mut out);
            }
            for alt in &v.alt_urls {
                let resolved = if alt.to_lowercase().contains(".m3u8") {
                    alt.clone()
                } else {
                    self.ch_resolve(alt).await.unwrap_or_else(|| alt.clone())
                };
                add(resolved, &mut out);
            }
            if out.len() >= 6 {
                break;
            }
        }
        out.truncate(6);
        // Renumber after truncation/dedupe.
        for (i, opt) in out.iter_mut().enumerate() {
            opt.label = server_label(i + 1, opt.quality.as_deref().unwrap_or(""));
        }
        out
    }
}

/// Online channels first (tier 0, then checking, then offline),
/// preserving the category/name order inside each tier.
pub fn sort_channels_online_first(groups: &mut [ChannelGroup]) {
    groups.sort_by_key(|g| g.tier);
}

// ===========================================================================
// Live sports: match sources + scoreboard
// ===========================================================================

fn live_match_from(m: &Value) -> LiveMatch {
    LiveMatch {
        home: vs(m, "home"),
        away: vs(m, "away"),
        league: vs(m, "league"),
        sport: vs(m, "sport"),
        start_ts: vi(m, "startTs").unwrap_or(0),
        status: vs(m, "status"),
        sources: varr(m, "sources")
            .iter()
            .map(|s| LiveSource {
                kind: vs(s, "kind"),
                reference: vs(s, "ref"),
                quality: vs(s, "quality"),
                iframe: vso(s, "iframe"),
            })
            .collect(),
    }
}

impl ApiClient {
    /// Live/upcoming matches with pre-ranked sources. The two hosts
    /// serve different subsets (verified 2026-12-23: minter had the big
    /// list, Worker a small native set), so both are fetched and merged.
    pub async fn live_matches(&self, limit: u32) -> Result<Vec<LiveMatch>> {
        let m_url = format!("{MINTER_BASE}/api/sources?list=1&limit={limit}");
        let w_url = format!("{WORKER_BASE}/api/sources?list=1&limit={limit}");
        let (m_res, w_res) = tokio::join!(
            self.get_json(&m_url, 30),
            self.get_json(&w_url, 30),
        );
        let mut out: Vec<LiveMatch> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut any_ok = false;
        for res in [m_res, w_res] {
            if let Ok(d) = res {
                any_ok = true;
                for m in varr(&d, "matches") {
                    let lm = live_match_from(m);
                    let key = format!(
                        "{}|{}|{}",
                        norm_title(&lm.home),
                        norm_title(&lm.away),
                        lm.start_ts
                    );
                    match index.get(&key) {
                        Some(&i) => {
                            let existing = &mut out[i];
                            if existing.status != "live" && lm.status == "live" {
                                existing.status = lm.status.clone();
                            }
                            for s in lm.sources {
                                if !existing
                                    .sources
                                    .iter()
                                    .any(|e| e.kind == s.kind && e.reference == s.reference)
                                {
                                    existing.sources.push(s);
                                }
                            }
                        }
                        None => {
                            index.insert(key, out.len());
                            out.push(lm);
                        }
                    }
                }
            }
        }
        if !any_ok {
            bail!("live sources unavailable");
        }
        // Live first, then soonest kickoff.
        out.sort_by(|a, b| {
            let rank = |m: &LiveMatch| if m.status == "live" { 0 } else { 1 };
            rank(a).cmp(&rank(b)).then(a.start_ts.cmp(&b.start_ts))
        });
        Ok(out)
    }

    /// Single-match lookup (returns the match object directly).
    pub async fn live_match(
        &self,
        home: &str,
        away: &str,
        league: &str,
        sport: &str,
        start_ts: i64,
    ) -> Result<LiveMatch> {
        let q = format!(
            "home={}&away={}&league={}&sport={}&startTs={start_ts}",
            enc(home),
            enc(away),
            enc(league),
            enc(sport)
        );
        for base in [MINTER_BASE, WORKER_BASE] {
            if let Ok(d) = self.get_json(&format!("{base}/api/sources?{q}"), 30).await {
                if d.get("home").is_some() {
                    return Ok(live_match_from(&d));
                }
            }
        }
        bail!("match not found")
    }

    /// Resolve one live source at tap time. `Ok(None)` = embed-only /
    /// dead — skip it and try the next server. Label is a placeholder;
    /// callers renumber Server 1..N over the playable ones.
    pub async fn resolve_live_source(&self, source: &LiveSource) -> Result<Option<ServerOption>> {
        match source.kind.as_str() {
            "hls" | "dash" => {
                return Ok(Some(stream_option(
                    0,
                    source.reference.clone(),
                    &source.quality,
                )))
            }
            "tvapp" => {
                let url = format!("{VM_BASE}/tvapp-api/stream?id={}", enc(&source.reference));
                return Ok(Some(stream_option(0, url, &source.quality)));
            }
            "footybite" => {
                let url = format!("{VM_BASE}/fb-api/playlist?id={}", enc(&source.reference));
                return Ok(Some(stream_option(0, url, &source.quality)));
            }
            _ => {}
        }
        if !source.is_native() {
            return Ok(None);
        }
        let mut q = format!(
            "resolve=1&kind={}&ref={}",
            enc(&source.kind),
            enc(&source.reference)
        );
        if let Some(iframe) = &source.iframe {
            q.push_str(&format!("&iframe={}", enc(iframe)));
        }
        for base in [MINTER_BASE, WORKER_BASE] {
            if let Ok(d) = self.get_json(&format!("{base}/api/sources?{q}"), 30).await {
                let kind = vs(&d, "kind");
                if matches!(kind.as_str(), "hls" | "dash") {
                    if let Some(url) = vso(&d, "url") {
                        let mut opt = stream_option(0, url, &source.quality);
                        // DASH ClearKey arrives as key: [kid, key].
                        if let Some(pair) = d.get("key").and_then(Value::as_array) {
                            if pair.len() == 2 {
                                if let (Some(kid), Some(key)) =
                                    (pair[0].as_str(), pair[1].as_str())
                                {
                                    opt.clear_key = Some(format!("{kid}:{key}"));
                                }
                            }
                        }
                        return Ok(Some(opt));
                    }
                }
                // iframe result = embed-only from this host; try the other.
            }
        }
        Ok(None)
    }

    /// Resolve a match's native sources in parallel, labelled
    /// Server 1..N in the backend's pre-ranked order (max `max`).
    pub async fn live_servers(&self, m: &LiveMatch, max: usize) -> Vec<ServerOption> {
        let mut set: JoinSet<(usize, Option<ServerOption>)> = JoinSet::new();
        for (i, s) in m.native_sources().into_iter().take(max * 2).enumerate() {
            let c = self.clone();
            let s = s.clone();
            set.spawn(async move {
                let r = c.resolve_live_source(&s).await.ok().flatten();
                (i, r)
            });
        }
        let mut found: Vec<(usize, ServerOption)> = Vec::new();
        while let Some(joined) = set.join_next().await {
            if let Ok((i, Some(opt))) = joined {
                found.push((i, opt));
            }
        }
        found.sort_by_key(|(i, _)| *i);
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<ServerOption> = Vec::new();
        for (_, mut opt) in found {
            if seen.insert(opt.url.clone()) {
                let n = out.len() + 1;
                opt.label = server_label(n, opt.quality.as_deref().unwrap_or(""));
                out.push(opt);
                if out.len() >= max {
                    break;
                }
            }
        }
        out
    }

    // --- Scoreboard ---------------------------------------------------------

    async fn scoreboard(&self, query: &str) -> Result<Vec<ScoreGame>> {
        // Azure minter first, Worker, then VM fallback leg.
        let urls = [
            format!("{MINTER_BASE}/api/onexbet?{query}"),
            format!("{WORKER_BASE}/api/onexbet?{query}"),
        ];
        let mut last_err: Option<anyhow::Error> = None;
        for url in urls {
            match self.get_json(&url, 20).await {
                Ok(d) => return Ok(parse_score_games(&d)),
                Err(e) => last_err = Some(e),
            }
        }
        if query == "mode=featured" {
            if let Ok(d) = self
                .get_json(&format!("{VM_BASE}/onexbet-api/featured"), 20)
                .await
            {
                return Ok(parse_score_games(&d));
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("scoreboard unavailable")))
    }

    /// Featured games (poll ~5 s in UI; discard stale `fetchedAt`).
    pub async fn scoreboard_featured(&self) -> Result<Vec<ScoreGame>> {
        self.scoreboard("mode=featured").await
    }

    /// Search by team name or game id. "Barcelona" = main team only —
    /// reserve/II results are filtered out here.
    pub async fn scoreboard_search(&self, q: &str) -> Result<Vec<ScoreGame>> {
        let games = self.scoreboard(&format!("mode=search&q={}", enc(q))).await?;
        Ok(games
            .into_iter()
            .filter(|g| !is_reserve_team(&g.home) && !is_reserve_team(&g.away))
            .collect())
    }

    /// Default mode = NPL fixtures.
    pub async fn scoreboard_npl(&self) -> Result<Vec<ScoreGame>> {
        self.scoreboard("").await
    }
}

fn is_reserve_team(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("barcelona ii")
        || n.contains("barcelona b")
        || n.ends_with(" ii")
        || n.contains("reserve")
}

fn parse_score_games(d: &Value) -> Vec<ScoreGame> {
    varr(d, "games")
        .iter()
        .map(|g| ScoreGame {
            id: vs(g, "id"),
            league: vs(g, "league"),
            home: vs(g, "home"),
            away: vs(g, "away"),
            home_score: vs(g, "homeScore"),
            away_score: vs(g, "awayScore"),
            status: vs(g, "status"),
            sport: vs(g, "sport"),
            clock: vso(g, "clock"),
            minute: vi(g, "minute"),
            period: vso(g, "period"),
            start_ts: vi(g, "startTs").unwrap_or(0),
            cricket: g.get("cricket").and_then(|c| {
                if c.is_null() {
                    None
                } else {
                    Some(CricketInfo {
                        is_break: c.get("isBreak").and_then(Value::as_bool).unwrap_or(false),
                        over_str: vs(c, "overStr"),
                        run_rate: c.get("runRate").and_then(Value::as_f64),
                    })
                }
            }),
        })
        .collect()
}

// ===========================================================================
// TV serials
// ===========================================================================

impl ApiClient {
    /// Latest episodes across shows (Worker; static site JSON fallback).
    pub async fn serials_latest(&self) -> Result<Vec<SerialEpisode>> {
        let d = match self
            .get_json(&format!("{WORKER_BASE}/api/entertainment?latest=1"), 25)
            .await
        {
            Ok(d) if !varr(&d, "episodes").is_empty() => d,
            _ => {
                self.get_json(&format!("{SITE_BASE}/episodes.json?v=1"), 25)
                    .await?
            }
        };
        Ok(varr(&d, "episodes")
            .iter()
            .map(|e| SerialEpisode {
                show: vs(e, "show"),
                channel: vs(e, "channel"),
                date: vs(e, "date"),
                title: {
                    let t = vs(e, "title");
                    if t.is_empty() {
                        vs(e, "show")
                    } else {
                        t
                    }
                },
                link: vs(e, "link"),
                poster: vso(e, "poster"),
                episode: vso(e, "episode"),
            })
            .filter(|e| !e.link.is_empty())
            .collect())
    }

    /// Episodes for one show slug (e.g. "star-plus/anupama"), 30/page.
    /// Returns (episodes, has_more).
    pub async fn serials_show(
        &self,
        slug: &str,
        page: u32,
    ) -> Result<(Vec<SerialEpisode>, bool)> {
        let url = format!(
            "{WORKER_BASE}/api/entertainment?show={}&page={page}",
            enc(slug)
        );
        let d = self.get_json(&url, 25).await?;
        let eps = varr(&d, "episodes")
            .iter()
            .map(|e| SerialEpisode {
                show: slug.to_owned(),
                channel: String::new(),
                date: vs(e, "date"),
                title: vs(e, "title"),
                link: vs(e, "url"),
                poster: vso(e, "poster"),
                episode: vso(e, "episode"),
            })
            .filter(|e| !e.link.is_empty())
            .collect();
        Ok((eps, d.get("hasMore").and_then(Value::as_bool).unwrap_or(false)))
    }

    /// Server list for an episode part. Returns (servers, parts).
    /// Label servers by position: Server 1..N · quality.
    pub async fn serial_servers(
        &self,
        episode_link: &str,
        part: i64,
    ) -> Result<(Vec<SerialServer>, Vec<i64>)> {
        let url = format!(
            "{WORKER_BASE}/api/entertainment?servers=1&part={part}&url={}",
            enc(episode_link)
        );
        let d = self.get_json(&url, 30).await?;
        let servers = varr(&d, "servers")
            .iter()
            .map(|s| SerialServer {
                code: vs(s, "code"),
                quality: vs(s, "quality"),
                embed: s.get("embed").and_then(Value::as_bool).unwrap_or(false),
                parts: varr(s, "parts")
                    .iter()
                    .filter_map(Value::as_i64)
                    .collect(),
            })
            .collect();
        let parts = varr(&d, "parts")
            .iter()
            .filter_map(Value::as_i64)
            .collect();
        Ok((servers, parts))
    }

    /// Resolve playback for an episode part, optionally on a specific
    /// server code from `serial_servers`. Video host 403s on ANY
    /// Referer — the returned ServerOptions carry no Referer header.
    pub async fn serial_play(
        &self,
        episode_link: &str,
        part: i64,
        server_code: Option<&str>,
    ) -> Result<SerialPlay> {
        let mut url = format!(
            "{WORKER_BASE}/api/entertainment?part={part}&url={}",
            enc(episode_link)
        );
        if let Some(code) = server_code {
            url.push_str(&format!("&server={}", enc(code)));
        }
        let d = self.get_json(&url, 30).await?;
        Ok(SerialPlay {
            title: vs(&d, "title"),
            video_url: vso(&d, "video").or_else(|| vso(&d, "playUrl")),
            alt_video_url: vso(&d, "altVideo"),
            quality: vs(&d, "quality"),
            part: vi(&d, "part").unwrap_or(part),
            parts: varr(&d, "parts")
                .iter()
                .filter_map(Value::as_i64)
                .collect(),
            subtitles: varr(&d, "subtitles")
                .iter()
                .filter_map(|s| {
                    Some(Subtitle {
                        lang: vs(s, "label"),
                        url: vso(s, "url")?,
                    })
                })
                .collect(),
        })
    }

    /// All playable servers for an episode part, resolved in parallel
    /// and labelled Server 1..N · quality. Embed servers come back as
    /// ServerKind::Embed (open externally).
    pub async fn serial_server_options(
        &self,
        episode_link: &str,
        part: i64,
    ) -> Result<(Vec<ServerOption>, Vec<i64>)> {
        let (servers, parts) = self.serial_servers(episode_link, part).await?;
        if servers.is_empty() {
            // Fall back to the default resolve.
            let play = self.serial_play(episode_link, part, None).await?;
            let mut out = Vec::new();
            if let Some(u) = play.video_url {
                let mut o = stream_option(1, u, &play.quality);
                o.headers = Vec::new(); // no Referer, player defaults
                out.push(o);
            }
            return Ok((out, if parts.is_empty() { play.parts } else { parts }));
        }
        let mut set: JoinSet<(usize, Option<ServerOption>)> = JoinSet::new();
        for (i, s) in servers.iter().enumerate() {
            let c = self.clone();
            let link = episode_link.to_owned();
            let s = s.clone();
            set.spawn(async move {
                let opt = match c.serial_play(&link, part, Some(&s.code)).await {
                    Ok(play) => play.video_url.map(|u| {
                        let kind = if s.embed {
                            ServerKind::Embed
                        } else {
                            ServerKind::Stream
                        };
                        let quality = if s.quality.is_empty() {
                            play.quality.clone()
                        } else {
                            s.quality.clone()
                        };
                        let mut o = ServerOption::new("", u, kind);
                        o.quality = if quality.is_empty() {
                            None
                        } else {
                            Some(quality)
                        };
                        o.headers = Vec::new(); // serials: never send Referer
                        o
                    }),
                    Err(_) => None,
                };
                (i, opt)
            });
        }
        let mut found: Vec<(usize, ServerOption)> = Vec::new();
        while let Some(joined) = set.join_next().await {
            if let Ok((i, Some(opt))) = joined {
                found.push((i, opt));
            }
        }
        found.sort_by_key(|(i, _)| *i);
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<ServerOption> = Vec::new();
        for (_, mut opt) in found {
            if seen.insert(opt.url.clone()) {
                let n = out.len() + 1;
                opt.label = server_label(n, opt.quality.as_deref().unwrap_or(""));
                out.push(opt);
            }
        }
        Ok((out, parts))
    }
}

// ===========================================================================
// India's Got Latent
// ===========================================================================

/// Bundled catalog extracted from the site's india.html (44 episodes:
/// Bonus → Specials → Season 2 → Season 1, newest first in each group).
pub fn latent_catalog() -> Vec<LatentEpisode> {
    serde_json::from_str(LATENT_CATALOG_JSON).unwrap_or_default()
}

impl ApiClient {
    /// Resolve a direct episode to MP4 streams, highest quality first.
    /// Start playback at `latent_start_index` (best ≤1080p).
    pub async fn latent_resolve(&self, episode: &LatentEpisode) -> Result<Vec<LatentStream>> {
        if !episode.direct {
            bail!("episode plays from the official channel");
        }
        // Worker is the site's resolver; minter also answers.
        let mut last_err: Option<anyhow::Error> = None;
        for base in [WORKER_BASE, MINTER_BASE] {
            let url = format!("{base}/api/latent?id={}", enc(&episode.id));
            match self.get_json(&url, 30).await {
                Ok(d) => {
                    let mut streams: Vec<LatentStream> = varr(&d, "streams")
                        .iter()
                        .filter_map(|s| {
                            Some(LatentStream {
                                quality: vs(s, "type"),
                                url: vso(s, "url")?,
                            })
                        })
                        .collect();
                    if streams.is_empty() {
                        if let Some(best) = d.get("best") {
                            if let Some(u) = vso(best, "url") {
                                streams.push(LatentStream {
                                    quality: vs(best, "type"),
                                    url: u,
                                });
                            }
                        }
                    }
                    if !streams.is_empty() {
                        streams.sort_by_key(|s| std::cmp::Reverse(s.quality_value()));
                        return Ok(streams);
                    }
                    last_err = Some(anyhow!("no streams"));
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("latent resolve failed")))
    }
}

/// Index of the stream to start on: best quality ≤1080p.
pub fn latent_start_index(streams: &[LatentStream]) -> usize {
    streams
        .iter()
        .position(|s| s.quality_value() <= 1080)
        .unwrap_or(0)
}

// ===========================================================================
// UI-facing contract (INTERFACES.md): fetch_section / fetch_detail
// ===========================================================================

fn payload<T: serde::Serialize>(prefix: &str, v: &T) -> Option<String> {
    serde_json::to_string(v).ok().map(|j| format!("{prefix}{j}"))
}

fn title_item(t: &Title) -> MediaItem {
    let mut item = MediaItem::new(
        t.imdb_id.clone().unwrap_or_else(|| t.key()),
        t.name.clone(),
    );
    item.kind = if t.is_series() {
        MediaKind::Series
    } else {
        MediaKind::Movie
    };
    item.poster_url = t.poster.clone();
    item.year = if t.year.is_empty() {
        None
    } else {
        Some(t.year.clone())
    };
    item.rating = t.rating.parse().ok();
    let mut sub = Vec::new();
    if !t.year.is_empty() {
        sub.push(t.year.clone());
    }
    if !t.genres.is_empty() {
        sub.push(t.genres.join(", "));
    }
    if t.is_series() {
        sub.push("Series".into());
    }
    item.subtitle = sub.join(" · ");
    if !t.rating.is_empty() {
        item.badge = Some(format!("★ {}", t.rating));
    }
    item.detail_url = payload("title:", t);
    item
}

fn dedupe_titles(rows: Vec<Vec<Title>>) -> Vec<Title> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for row in rows {
        for t in row {
            if seen.insert(t.key()) {
                out.push(t);
            }
        }
    }
    out
}

impl ApiClient {
    /// Browse (empty `query`) or search within a section.
    pub async fn fetch_section(
        &self,
        section: Section,
        query: &str,
    ) -> Result<Vec<MediaItem>> {
        let query = query.trim();
        match section {
            Section::Downloads | Section::Settings => Ok(Vec::new()),
            Section::Home => {
                if !query.is_empty() {
                    let titles = self.movies_search(query).await?;
                    return Ok(titles.iter().map(title_item).collect());
                }
                let (popular, series_top, new_row) = tokio::join!(
                    self.movies_catalog(CatalogRow::Popular),
                    self.movies_catalog(CatalogRow::SeriesTop),
                    self.movies_new_row(),
                );
                let titles = dedupe_titles(vec![
                    popular.unwrap_or_default(),
                    new_row.unwrap_or_default(),
                    series_top.unwrap_or_default(),
                ]);
                Ok(titles.iter().take(120).map(title_item).collect())
            }
            Section::Movies => {
                if !query.is_empty() {
                    let titles = self.movies_search(query).await?;
                    return Ok(titles.iter().map(title_item).collect());
                }
                let (new_row, popular, movie_top, series_top) = tokio::join!(
                    self.movies_new_row(),
                    self.movies_catalog(CatalogRow::Popular),
                    self.movies_catalog(CatalogRow::MovieTop),
                    self.movies_catalog(CatalogRow::SeriesTop),
                );
                let titles = dedupe_titles(vec![
                    new_row.unwrap_or_default(),
                    popular.unwrap_or_default(),
                    movie_top.unwrap_or_default(),
                    series_top.unwrap_or_default(),
                ]);
                Ok(titles.iter().map(title_item).collect())
            }
            Section::LiveStreams => {
                let matches = self.live_matches(600).await?;
                let q = query.to_lowercase();
                Ok(matches
                    .iter()
                    .filter(|m| {
                        q.is_empty()
                            || m.home.to_lowercase().contains(&q)
                            || m.away.to_lowercase().contains(&q)
                            || m.league.to_lowercase().contains(&q)
                    })
                    .map(|m| {
                        let mut item = MediaItem::new(
                            format!("{}|{}|{}", m.home, m.away, m.start_ts),
                            format!("{} vs {}", m.home, m.away),
                        );
                        item.kind = MediaKind::LiveMatch;
                        item.subtitle = format!("{} · {}", m.league, m.sport);
                        item.badge = Some(if m.status == "live" {
                            "LIVE".into()
                        } else {
                            "Upcoming".into()
                        });
                        item.detail_url = payload("live:", m);
                        item
                    })
                    .collect())
            }
            Section::Scoreboard => {
                let games = if query.is_empty() {
                    self.scoreboard_featured().await?
                } else {
                    self.scoreboard_search(query).await?
                };
                Ok(games
                    .iter()
                    .map(|g| {
                        let mut item = MediaItem::new(
                            g.id.clone(),
                            format!("{} vs {}", g.home, g.away),
                        );
                        item.kind = MediaKind::LiveMatch;
                        item.subtitle = format!(
                            "{} {} - {} {} · {}",
                            g.home, g.home_score, g.away_score, g.away, g.league
                        );
                        item.badge = Some(match g.status.as_str() {
                            "live" => match &g.clock {
                                Some(c) if !c.is_empty() => format!("LIVE {c}"),
                                _ => "LIVE".into(),
                            },
                            "FT" => "FT".into(),
                            _ => "Upcoming".into(),
                        });
                        item.detail_url = payload("score:", g);
                        item
                    })
                    .collect())
            }
            Section::Channels => {
                let mut groups = self.channels().await?;
                sort_channels_online_first(&mut groups);
                let q = query.to_lowercase();
                Ok(groups
                    .iter()
                    .filter(|g| {
                        q.is_empty()
                            || g.name.to_lowercase().contains(&q)
                            || g.category.to_lowercase().contains(&q)
                            || g.categories.iter().any(|c| c.to_lowercase().contains(&q))
                    })
                    .map(|g| {
                        let mut item =
                            MediaItem::new(g.name.clone(), display_channel_name(&g.name));
                        item.kind = MediaKind::Channel;
                        item.poster_url = if g.logo.is_empty() {
                            None
                        } else {
                            Some(g.logo.clone())
                        };
                        item.subtitle = g.category.clone();
                        item.badge = if g.offline() {
                            Some("Offline".into())
                        } else if g.is_premium() {
                            Some("Premium".into())
                        } else if g.tier == 1 {
                            Some("Checking".into())
                        } else {
                            None
                        };
                        item.detail_url = payload("channel:", g);
                        item
                    })
                    .collect())
            }
            Section::TvSerials => {
                // A slug-like query ("star-plus/anupama") opens that show.
                if query.contains('/') {
                    let (eps, _more) = self.serials_show(query, 1).await?;
                    return Ok(eps.iter().map(serial_item).collect());
                }
                let eps = self.serials_latest().await?;
                let q = query.to_lowercase();
                Ok(eps
                    .iter()
                    .filter(|e| {
                        q.is_empty()
                            || e.show.to_lowercase().contains(&q)
                            || e.channel.to_lowercase().contains(&q)
                            || e.title.to_lowercase().contains(&q)
                    })
                    .map(serial_item)
                    .collect())
            }
            Section::Latent => {
                let q = query.to_lowercase();
                Ok(latent_catalog()
                    .iter()
                    .filter(|e| {
                        q.is_empty()
                            || e.title.to_lowercase().contains(&q)
                            || e.group.contains(&q)
                    })
                    .map(|e| {
                        let mut item = MediaItem::new(e.id.clone(), e.title.clone());
                        item.kind = MediaKind::LatentEpisode;
                        item.poster_url = e.poster.clone();
                        item.subtitle = match e.group.as_str() {
                            "bonus" => "Bonus".into(),
                            "specials" => "Specials".into(),
                            "season2" => "Season 2".into(),
                            _ => "Season 1".into(),
                        };
                        item.badge = Some(if e.direct {
                            "Direct".into()
                        } else {
                            "Official".into()
                        });
                        item.detail_url = payload("latent:", e);
                        item
                    })
                    .collect())
            }
        }
    }

    /// Full detail (overview, servers, episodes) for a tapped item.
    /// Servers are labelled "Server 1/2/3…" only.
    pub async fn fetch_detail(&self, item: &MediaItem) -> Result<Detail> {
        let payload_str = item.detail_url.clone().unwrap_or_default();
        let mut detail = Detail {
            item: item.clone(),
            overview: String::new(),
            meta: Vec::new(),
            servers: Vec::new(),
            episodes: Vec::new(),
        };

        if let Some(json) = payload_str.strip_prefix("title:") {
            let title: Title = serde_json::from_str(json)?;
            let td = self.movie_detail(&title).await?;
            detail.item = title_item(&td.title);
            detail.overview = td.overview.clone();
            if !td.title.year.is_empty() {
                detail.meta.push(("Year".into(), td.title.year.clone()));
            }
            if !td.runtime.is_empty() {
                detail.meta.push(("Runtime".into(), td.runtime.clone()));
            }
            if !td.title.genres.is_empty() {
                detail
                    .meta
                    .push(("Genre".into(), td.title.genres.join(", ")));
            }
            if !td.cast.is_empty() {
                detail.meta.push(("Cast".into(), td.cast.join(", ")));
            }
            // Watch race (cap so a slow server can't hang the detail
            // page), then download options.
            let (season, episode) = td
                .episodes
                .first()
                .map(|e| (e.season.max(1), e.episode.max(1)))
                .unwrap_or((1, 1));
            detail.servers = self
                .watch_servers(&td, season, episode, Duration::from_secs(40))
                .await;
            if td.title.is_series() {
                detail.episodes = td
                    .episodes
                    .iter()
                    .map(|e| Episode {
                        id: format!("{}x{}", e.season, e.episode),
                        title: if e.title.is_empty() {
                            format!("S{} E{}", e.season, e.episode)
                        } else {
                            format!("S{} E{} — {}", e.season, e.episode, e.title)
                        },
                        subtitle: e.released.clone().unwrap_or_default(),
                        // Servers above are for the first episode; other
                        // episodes resolve via watch_race on demand.
                        servers: Vec::new(),
                    })
                    .collect();
                if let Ok(d) = self.series_download(&td.title).await {
                    for (label, q) in series_download_options(&d).into_iter().take(12) {
                        let mut o = ServerOption::new(
                            format!("Download · {label} · {}", q.quality),
                            q.download_url,
                            ServerKind::Download,
                        );
                        o.quality = Some(q.quality);
                        detail.servers.push(o);
                    }
                }
            } else if let Ok(qualities) = self.download_qualities(&td.title).await {
                for q in qualities {
                    let size = if q.size.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", q.size)
                    };
                    let mut o = ServerOption::new(
                        format!("Download · {}{size}", q.quality),
                        q.download_url,
                        ServerKind::Download,
                    );
                    o.quality = Some(q.quality);
                    detail.servers.push(o);
                }
            }
            return Ok(detail);
        }

        if let Some(json) = payload_str.strip_prefix("channel:") {
            let mut group: ChannelGroup = serde_json::from_str(json)?;
            detail.meta.push(("Category".into(), group.category.clone()));
            if group.tier == 1 {
                self.probe_channel_yt(&mut group).await;
            }
            detail.servers = self.channel_servers(&group).await;
            if let Some(video_id) = &group.yt_video_id {
                let n = detail.servers.len() + 1;
                detail.servers.push(ServerOption::new(
                    server_label(n, ""),
                    format!("https://www.youtube.com/watch?v={video_id}"),
                    ServerKind::Embed,
                ));
            }
            if detail.servers.is_empty() {
                detail.overview = if group.offline() {
                    "This channel is offline right now.".into()
                } else {
                    "No playable server right now — try again in a bit.".into()
                };
            }
            return Ok(detail);
        }

        if let Some(json) = payload_str.strip_prefix("live:") {
            let m: LiveMatch = serde_json::from_str(json)?;
            detail.meta.push(("League".into(), m.league.clone()));
            detail.meta.push(("Sport".into(), m.sport.clone()));
            detail.meta.push(("Status".into(), m.status.clone()));
            detail.servers = self.live_servers(&m, 6).await;
            if detail.servers.is_empty() {
                detail.overview = "No playable server for this match yet.".into();
            }
            return Ok(detail);
        }

        if let Some(json) = payload_str.strip_prefix("score:") {
            let g: ScoreGame = serde_json::from_str(json)?;
            detail.meta.push(("League".into(), g.league.clone()));
            detail.meta.push((
                "Score".into(),
                format!("{} {} - {} {}", g.home, g.home_score, g.away_score, g.away),
            ));
            detail.meta.push(("Status".into(), g.status.clone()));
            if let Some(c) = &g.cricket {
                if !c.over_str.is_empty() {
                    detail.meta.push(("Overs".into(), c.over_str.clone()));
                }
            }
            // Attach watch servers when a live-sources match confidently
            // matches both team names.
            if let Ok(matches) = self.live_matches(600).await {
                let home = norm_title(&g.home);
                let away = norm_title(&g.away);
                if let Some(m) = matches.iter().find(|m| {
                    norm_title(&m.home) == home && norm_title(&m.away) == away
                }) {
                    detail.servers = self.live_servers(m, 6).await;
                }
            }
            return Ok(detail);
        }

        if let Some(json) = payload_str.strip_prefix("serial:") {
            let ep: SerialEpisode = serde_json::from_str(json)?;
            if !ep.channel.is_empty() {
                detail.meta.push(("Channel".into(), ep.channel.clone()));
            }
            if !ep.date.is_empty() {
                detail.meta.push(("Date".into(), ep.date.clone()));
            }
            let (servers, parts) = self.serial_server_options(&ep.link, 1).await?;
            detail.servers = servers;
            // Extra parts as episodes, each with its default server.
            for part in parts.iter().filter(|p| **p > 1) {
                let mut ep_servers = Vec::new();
                if let Ok((opts, _)) = self.serial_server_options(&ep.link, *part).await {
                    ep_servers = opts;
                }
                detail.episodes.push(Episode {
                    id: format!("part-{part}"),
                    title: format!("Part {part}"),
                    subtitle: String::new(),
                    servers: ep_servers,
                });
            }
            return Ok(detail);
        }

        if let Some(json) = payload_str.strip_prefix("latent:") {
            let ep: LatentEpisode = serde_json::from_str(json)?;
            detail.meta.push(("Group".into(), item.subtitle.clone()));
            if ep.direct {
                let streams = self.latent_resolve(&ep).await?;
                let start = latent_start_index(&streams);
                // Start quality first, then the rest highest-first.
                let mut ordered: Vec<&LatentStream> = Vec::new();
                if let Some(s) = streams.get(start) {
                    ordered.push(s);
                }
                for (i, s) in streams.iter().enumerate() {
                    if i != start {
                        ordered.push(s);
                    }
                }
                detail.servers = ordered
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let mut o = stream_option(i + 1, s.url.clone(), &s.quality);
                        o.headers = browser_headers();
                        o
                    })
                    .collect();
            } else if let Some(yt) = &ep.youtube_id {
                detail.overview = "Plays from the show's official channel.".into();
                detail.servers.push(ServerOption::new(
                    "Server 1",
                    format!("https://www.youtube.com/watch?v={yt}"),
                    ServerKind::Embed,
                ));
            }
            return Ok(detail);
        }

        Ok(detail)
    }
}

fn serial_item(e: &SerialEpisode) -> MediaItem {
    let title = if e.show.is_empty() {
        e.title.clone()
    } else {
        e.show.clone()
    };
    let mut item = MediaItem::new(e.link.clone(), title);
    item.kind = MediaKind::Episode;
    item.poster_url = e.poster.clone();
    let mut sub = Vec::new();
    if !e.date.is_empty() {
        sub.push(e.date.clone());
    }
    if !e.channel.is_empty() {
        sub.push(e.channel.clone());
    }
    item.subtitle = sub.join(" · ");
    item.detail_url = payload("serial:", e);
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latent_catalog_bundled() {
        let eps = latent_catalog();
        assert_eq!(eps.len(), 44);
        assert_eq!(eps.iter().filter(|e| e.direct).count(), 38);
        assert_eq!(eps[0].group, "bonus");
    }

    #[test]
    fn channel_helpers() {
        assert_eq!(display_channel_name("Kantipur HD (1080p)"), "Kantipur HD");
        assert_eq!(channel_norm("Kantipur HD"), "kantipur");
        assert_eq!(classify_channel("AajTak"), "📰 News");
        assert_eq!(classify_channel("Star Sports 1 HD"), "🏏 Sports");
        let raw = parse_playlist(
            "#EXTM3U\n#EXTINF:-1 tvg-logo=\"http://x/y.png\" group-title=\"News\",Test TV (720p)\nhttps://example.com/a.m3u8\n",
            "t",
        );
        assert_eq!(raw.len(), 1);
        assert_eq!(raw[0].group, "News");
        assert!(usable_extra(&raw[0]));
    }

    #[test]
    fn labels_are_generic() {
        assert_eq!(server_label(1, ""), "Server 1");
        assert_eq!(server_label(2, "HD"), "Server 2 · HD");
    }

    /// Live smoke test — run with:
    /// cargo test -- --ignored live_smoke --nocapture
    #[tokio::test]
    #[ignore]
    async fn live_smoke() {
        let api = ApiClient::new();
        let popular = api.movies_catalog(CatalogRow::Popular).await.unwrap();
        println!("catalog popular: {}", popular.len());
        assert!(!popular.is_empty());

        let search = api.movies_search("The Dark Knight").await.unwrap();
        println!("search: {}", search.len());
        assert!(search.iter().any(|t| t.name.contains("Dark Knight")));

        let dk = Title {
            name: "The Dark Knight".into(),
            media_type: "movie".into(),
            year: "2008".into(),
            imdb_id: Some("tt0468569".into()),
            ..Default::default()
        };
        let detail = api.movie_detail(&dk).await.unwrap();
        println!("detail tmdb: {:?}", detail.tmdb_id);
        assert_eq!(detail.tmdb_id, Some(155));

        let servers = api
            .watch_servers(&detail, 1, 1, Duration::from_secs(45))
            .await;
        println!(
            "watch servers: {:?}",
            servers.iter().map(|s| &s.label).collect::<Vec<_>>()
        );
        assert!(!servers.is_empty());

        let qualities = api.download_qualities(&dk).await.unwrap();
        println!("download qualities: {}", qualities.len());
        assert!(!qualities.is_empty());

        let channels = api.channels().await.unwrap();
        println!("channel groups: {}", channels.len());
        assert!(channels.len() > 300);

        let premium = api.premium_resolve("star-sports-1").await;
        println!("premium servers: {}", premium.len());

        let matches = api.live_matches(600).await.unwrap();
        println!("live matches: {}", matches.len());

        let featured = api.scoreboard_featured().await.unwrap();
        println!("featured games: {}", featured.len());
        assert!(!featured.is_empty());

        let barca = api.scoreboard_search("Barcelona").await.unwrap();
        println!("barcelona games: {}", barca.len());

        let latest = api.serials_latest().await.unwrap();
        println!("serial latest: {}", latest.len());
        assert!(!latest.is_empty());
        let (show_eps, more) = api.serials_show("star-plus/anupama", 1).await.unwrap();
        println!("anupama eps: {} more={more}", show_eps.len());
        assert!(!show_eps.is_empty());
        let (opts, parts) = api
            .serial_server_options(&latest[0].link, 1)
            .await
            .unwrap();
        println!("serial servers: {} parts={parts:?}", opts.len());

        let latent = latent_catalog();
        let streams = api.latent_resolve(&latent[0]).await.unwrap();
        println!(
            "latent streams: {:?}",
            streams.iter().map(|s| &s.quality).collect::<Vec<_>>()
        );
        assert!(!streams.is_empty());
    }
    /// UI-contract smoke: cargo test -- --ignored section_smoke --nocapture
    #[tokio::test]
    #[ignore]
    async fn section_smoke() {
        let api = ApiClient::new();
        let latent = api.fetch_section(Section::Latent, "").await.unwrap();
        println!("latent items: {}", latent.len());
        assert_eq!(latent.len(), 44);
        let d = api.fetch_detail(&latent[0]).await.unwrap();
        println!("latent detail servers: {:?}", d.servers.iter().map(|s| &s.label).collect::<Vec<_>>());
        assert!(!d.servers.is_empty());
        assert!(d.servers[0].label.contains("1080p"));

        let scores = api.fetch_section(Section::Scoreboard, "").await.unwrap();
        println!("scoreboard items: {}", scores.len());
        assert!(!scores.is_empty());

        let serials = api.fetch_section(Section::TvSerials, "").await.unwrap();
        println!("serial items: {}", serials.len());
        assert!(!serials.is_empty());
        let d = api.fetch_detail(&serials[0]).await.unwrap();
        println!("serial detail servers: {:?}", d.servers.iter().map(|s| &s.label).collect::<Vec<_>>());

        let live = api.fetch_section(Section::LiveStreams, "").await.unwrap();
        println!("live items: {}", live.len());
        if let Some(first) = live.first() {
            let d = api.fetch_detail(first).await.unwrap();
            println!("live detail servers: {:?}", d.servers.iter().map(|s| &s.label).collect::<Vec<_>>());
        }
    }
}
