//! Shared data types. See INTERFACES.md — other modules depend on these
//! exact names/fields, so treat them as a stable contract.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    Home,
    LiveStreams,
    Scoreboard,
    Movies,
    TvSerials,
    Channels,
    Latent,
    Downloads,
    Settings,
}

impl Section {
    pub fn all() -> &'static [Section] {
        &[
            Section::Home,
            Section::LiveStreams,
            Section::Scoreboard,
            Section::Movies,
            Section::TvSerials,
            Section::Channels,
            Section::Latent,
            Section::Downloads,
            Section::Settings,
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::LiveStreams => "Live Streams",
            Section::Scoreboard => "Scoreboard",
            Section::Movies => "Movies",
            Section::TvSerials => "TV Serials",
            Section::Channels => "Channels",
            Section::Latent => "India's Got Latent",
            Section::Downloads => "Downloads",
            Section::Settings => "Settings",
        }
    }

    /// Simple geometric glyphs that render in egui's default font.
    pub fn icon(&self) -> &'static str {
        match self {
            Section::Home => "⌂",
            Section::LiveStreams => "▶",
            Section::Scoreboard => "⚽",
            Section::Movies => "🎬",
            Section::TvSerials => "📺",
            Section::Channels => "▦",
            Section::Latent => "★",
            Section::Downloads => "⬇",
            Section::Settings => "⚙",
        }
    }

    /// Whether this section shows a search bar / fetches from the API.
    pub fn is_browsable(&self) -> bool {
        !matches!(self, Section::Downloads | Section::Settings)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MediaKind {
    Movie,
    Series,
    Episode,
    Channel,
    LiveMatch,
    LatentEpisode,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub title: String,
    /// Secondary line: year/genre, score line, channel group, episode date…
    pub subtitle: String,
    pub poster_url: Option<String>,
    pub year: Option<String>,
    pub rating: Option<f32>,
    pub kind: MediaKind,
    /// Small pill on the card, e.g. "LIVE", "HD", "LIVE 67'".
    pub badge: Option<String>,
    /// Opaque backend id/URL the API layer uses to fetch the detail view.
    pub detail_url: Option<String>,
}

impl MediaItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            poster_url: None,
            year: None,
            rating: None,
            kind: MediaKind::Other,
            badge: None,
            detail_url: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ServerKind {
    /// Direct stream URL the player can play.
    Stream,
    /// Embed page — player opens it (browser / webview) instead.
    Embed,
    /// Download link.
    Download,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerOption {
    /// Generic label only: "Server 1", "Server 2 · HD". Never a source name.
    pub label: String,
    pub url: String,
    pub kind: ServerKind,
    pub quality: Option<String>,
    /// Per-server HTTP headers for the player (added by API part; some
    /// servers need a browser UA, serials need *no* Referer — an empty
    /// vec means "player defaults"). Never shown in UI.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// ClearKey for DASH servers, "kid:key" hex (added by API part).
    #[serde(default)]
    pub clear_key: Option<String>,
}

impl ServerOption {
    pub fn new(label: impl Into<String>, url: impl Into<String>, kind: ServerKind) -> Self {
        Self {
            label: label.into(),
            url: url.into(),
            kind,
            quality: None,
            headers: Vec::new(),
            clear_key: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Episode {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub servers: Vec<ServerOption>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Detail {
    pub item: MediaItem,
    pub overview: String,
    /// Label/value pairs shown under the title (Genre, Released, League…).
    pub meta: Vec<(String, String)>,
    pub servers: Vec<ServerOption>,
    pub episodes: Vec<Episode>,
}

// ---------------------------------------------------------------------------
// Typed API models (part 2). The UI-facing types above stay the contract;
// these carry the richer backend shapes inside api.rs. Source/provider
// names from backend JSON are deliberately NOT modelled — labels are
// always "Server 1..N".
// ---------------------------------------------------------------------------

/// A movie/series title from catalog, search, or the new-releases row.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Title {
    pub name: String,
    /// "movie" | "series"
    pub media_type: String,
    pub year: String,
    pub imdb_id: Option<String>,
    pub poster: Option<String>,
    pub background: Option<String>,
    /// IMDb rating as delivered (string, may be empty).
    pub rating: String,
    pub genres: Vec<String>,
    /// Download-catalog keys (internal only, never displayed).
    pub download_slug: Option<String>,
    pub download_site: Option<String>,
}

impl Title {
    pub fn is_series(&self) -> bool {
        self.media_type == "series"
    }
    /// Dedupe key: normalised title + year.
    pub fn key(&self) -> String {
        format!("{}|{}", self.name.to_lowercase(), self.year)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EpisodeRef {
    pub season: i64,
    pub episode: i64,
    pub title: String,
    pub released: Option<String>,
}

/// Full title detail; `tmdb_id` is what the watch servers need.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TitleDetail {
    pub title: Title,
    pub tmdb_id: Option<i64>,
    pub overview: String,
    pub runtime: String,
    pub cast: Vec<String>,
    pub director: Vec<String>,
    pub episodes: Vec<EpisodeRef>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DownloadQuality {
    pub quality: String,
    /// Display size string, may be empty.
    pub size: String,
    pub filename: String,
    /// Open externally (302s to the file page); not a raw file URL.
    pub download_url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Subtitle {
    pub lang: String,
    pub url: String,
}

// --- Channels ---------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChannelVariant {
    pub id: String,
    pub name: String,
    pub logo: String,
    /// Internal origin bucket: regular | indie | premium | free.
    /// Never displayed.
    pub origin: String,
    pub url: Option<String>,
    pub alt_urls: Vec<String>,
    /// Premium resolver key (internal only).
    pub premium_key: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChannelGroup {
    pub name: String,
    pub logo: String,
    pub category: String,
    pub categories: Vec<String>,
    pub variants: Vec<ChannelVariant>,
    /// 0 online, 1 checking (official-live only), 2 offline.
    pub tier: u8,
    /// Official-live lookup key (internal); empty when not applicable.
    pub yt_key: String,
    pub yt_video_id: Option<String>,
}

impl ChannelGroup {
    pub fn offline(&self) -> bool {
        self.tier == 2
    }
    pub fn is_premium(&self) -> bool {
        self.variants.iter().any(|v| v.origin == "premium")
    }
}

// --- Live sports ------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LiveSource {
    /// Internal resolver kind (never displayed; label servers 1..N).
    pub kind: String,
    pub reference: String,
    pub quality: String,
    pub iframe: Option<String>,
}

impl LiveSource {
    /// Kinds the native player can use (embed-only kinds excluded).
    pub fn is_native(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "hls" | "dash" | "cdnlivetv" | "livetv" | "bintv" | "taifood" | "zico" | "tvapp"
                | "footybite"
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LiveMatch {
    pub home: String,
    pub away: String,
    pub league: String,
    pub sport: String,
    pub start_ts: i64,
    /// "live" | "upcoming"
    pub status: String,
    pub sources: Vec<LiveSource>,
}

impl LiveMatch {
    pub fn native_sources(&self) -> Vec<&LiveSource> {
        self.sources.iter().filter(|s| s.is_native()).collect()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CricketInfo {
    pub is_break: bool,
    pub over_str: String,
    pub run_rate: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScoreGame {
    pub id: String,
    pub league: String,
    pub home: String,
    pub away: String,
    pub home_score: String,
    pub away_score: String,
    /// "upcoming" | "live" | "FT"
    pub status: String,
    pub sport: String,
    pub clock: Option<String>,
    pub minute: Option<i64>,
    pub period: Option<String>,
    pub start_ts: i64,
    pub cricket: Option<CricketInfo>,
}

// --- TV serials -------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SerialEpisode {
    pub show: String,
    pub channel: String,
    pub date: String,
    pub title: String,
    pub link: String,
    pub poster: Option<String>,
    pub episode: Option<String>,
}

/// One playable server for a serial episode (label assigned by position).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SerialServer {
    /// Opaque backend code passed back as `&server=` (never displayed).
    pub code: String,
    pub quality: String,
    pub embed: bool,
    pub parts: Vec<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SerialPlay {
    pub title: String,
    pub video_url: Option<String>,
    pub alt_video_url: Option<String>,
    pub quality: String,
    pub part: i64,
    pub parts: Vec<i64>,
    pub subtitles: Vec<Subtitle>,
}

// --- India's Got Latent -----------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LatentEpisode {
    /// Resolver id (direct) or YouTube video id (when `direct` is false).
    pub id: String,
    pub title: String,
    /// bonus | specials | season2 | season1
    pub group: String,
    pub poster: Option<String>,
    pub youtube_id: Option<String>,
    pub direct: bool,
    #[serde(default)]
    pub sub: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LatentStream {
    /// e.g. "1080p", "2K"
    pub quality: String,
    pub url: String,
}

impl LatentStream {
    pub fn quality_value(&self) -> i64 {
        let q = self.quality.to_lowercase();
        let num: String = q.chars().take_while(|c| c.is_ascii_digit()).collect();
        let n: i64 = num.parse().unwrap_or(0);
        if q.contains('k') {
            n * 1000
        } else {
            n
        }
    }
}
