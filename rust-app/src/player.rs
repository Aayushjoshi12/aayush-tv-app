//! Aayush TV playback via a bundled mpv subprocess controlled over JSON IPC.
//!
//! The mpv engine below is deliberately **std-only** (no new Cargo
//! dependencies); the small amount of JSON it needs (escaping strings
//! out, reading `error` / `request_id` / scalar `data` back) is
//! hand-rolled. The app-facing [`Player`] wrapper near the bottom of
//! this file adapts it to the `INTERFACES.md` contract
//! (`play(title, &ServerOption)`, `stop`, `is_playing`, `now_playing`,
//! `ui`), mapping `ServerOption::{url, kind, headers, clear_key}` onto
//! the engine. Embed/download servers open in the system browser and
//! say so in a notice bar instead of pretending to play in-app.
//!
//! How playback works
//! ------------------
//! * mpv is *not* linked (no libmpv) and *not* embedded in the app window.
//!   It runs as its own window/process: `mpv/mpv.exe` next to the app exe
//!   on Windows (bundled by CI), `mpv` from PATH elsewhere, or
//!   `$AAYUSHTV_MPV` if set. The app drives it over mpv's JSON IPC:
//!   a Windows named pipe (`\\.\pipe\aayushtv-mpv-<pid>-<n>`) or a unix
//!   socket (`$TMPDIR/aayushtv-mpv-<pid>-<n>.sock`), selected with `cfg`.
//! * HLS (`.m3u8`), DASH (`.mpd`) and MP4 (and anything else ffmpeg's
//!   demuxer understands) are handed to mpv with `loadfile`. Embed-only
//!   pages (an HTML player page, not a stream) cannot play in mpv, so
//!   [`Mpv::play`] opens those in the system browser instead and says
//!   so via [`PlayOutcome::OpenedInBrowser`] — the UI must not pretend
//!   in-app playback started.
//! * Per-server headers (User-Agent / Referer / Origin / extras) and
//!   ClearKey keys are applied *before every* `loadfile` and explicitly
//!   reset when a server does not set them, so one server's headers never
//!   leak into the next (a real mpv footgun: these are global options).
//! * Server switching keeps position / paused / volume / fullscreen.
//!
//! Honest limits (also in README): Widevine/PlayReady are not supported
//! (ClearKey only); CBCS-pattern DASH may fail depending on the bundled
//! FFmpeg; fullscreen is mpv's window, not the app's; the IPC pipe name
//! is guessable by other local processes (mpv IPC has no auth — that is
//! upstream's design, the random suffix only avoids collisions).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::models::{ServerKind, ServerOption};
use crate::theme;
use crate::widgets;
use egui::RichText;

// ---------------------------------------------------------------- types ---

/// What a URL actually is, as far as playback is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Hls,
    Dash,
    Mp4,
    /// A web page with an embedded player; mpv cannot play it.
    Embed,
    /// Unknown extension — let mpv/ffmpeg try anyway.
    Unknown,
}

impl StreamKind {
    /// Classify by URL path extension (query/fragment ignored). Callers
    /// that already know (e.g. the API said "embed") should set the kind
    /// explicitly on [`Server`] instead of trusting this.
    pub fn detect(url: &str) -> StreamKind {
        let path = url
            .split(['?', '#'])
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase();
        if path.ends_with(".m3u8") || path.contains(".m3u8/") {
            StreamKind::Hls
        } else if path.ends_with(".mpd") {
            StreamKind::Dash
        } else if path.ends_with(".mp4") || path.ends_with(".m4v") || path.ends_with(".mov") {
            StreamKind::Mp4
        } else if path.ends_with(".html")
            || path.ends_with(".htm")
            || path.ends_with("/embed")
            || path.contains("/embed/")
            || path.contains("/e/")
            || path.ends_with('/')
            || !path.rsplit('/').next().unwrap_or("").contains('.')
        {
            // Extensionless URLs are usually player pages in this app's
            // sources, but plenty of CDNs serve extensionless HLS too.
            // Treat only page-looking ones as embed; a bare extensionless
            // URL stays Unknown and mpv gets a chance.
            if path.ends_with(".html")
                || path.ends_with(".htm")
                || path.contains("/embed")
                || path.contains("/e/")
            {
                StreamKind::Embed
            } else {
                StreamKind::Unknown
            }
        } else {
            StreamKind::Unknown
        }
    }

    pub fn is_direct(self) -> bool {
        !matches!(self, StreamKind::Embed)
    }
}

/// Header behaviour for one server. Resolved to concrete values by
/// [`HeaderProfile::resolve`] right before each `loadfile`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // Browser/NoReferer profiles kept for future servers
pub enum HeaderProfile {
    /// Send nothing special; mpv defaults (its own UA, no referrer).
    Default,
    /// Look like a desktop browser. `referer: None` uses the stream's own
    /// origin, which is what most referer-gated CDNs expect.
    Browser { referer: Option<String> },
    /// Explicitly send *no* Referer (some CDNs 403 when one is present)
    /// while still looking like a browser otherwise.
    NoReferer,
    /// Fully caller-specified. `referer: None` = send none.
    Custom {
        user_agent: Option<String>,
        referer: Option<String>,
        origin: Option<String>,
        extra: Vec<(String, String)>,
    },
}

/// Concrete headers after profile resolution. Empty `referer`/`origin`
/// means "clear it", which is how no-referer is enforced on reuse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedHeaders {
    pub user_agent: String,
    pub referer: String,
    pub origin: String,
    pub extra: Vec<(String, String)>,
}

/// A current desktop-Chrome UA. CDNs that gate on UA generally only check
/// that it looks like a browser, not the exact version.
pub const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// mpv's own default UA, restored for [`HeaderProfile::Default`] so a
/// previous server's browser UA does not stick.
pub const MPV_UA: &str = "libmpv";

impl HeaderProfile {
    pub fn resolve(&self, stream_url: &str) -> ResolvedHeaders {
        match self {
            HeaderProfile::Default => ResolvedHeaders {
                user_agent: MPV_UA.to_string(),
                ..Default::default()
            },
            HeaderProfile::Browser { referer } => {
                let referer = referer
                    .clone()
                    .unwrap_or_else(|| origin_of(stream_url).unwrap_or_default());
                ResolvedHeaders {
                    user_agent: BROWSER_UA.to_string(),
                    origin: origin_of(&referer).unwrap_or_default(),
                    referer,
                    extra: Vec::new(),
                }
            }
            HeaderProfile::NoReferer => ResolvedHeaders {
                user_agent: BROWSER_UA.to_string(),
                ..Default::default()
            },
            HeaderProfile::Custom {
                user_agent,
                referer,
                origin,
                extra,
            } => ResolvedHeaders {
                user_agent: user_agent.clone().unwrap_or_else(|| BROWSER_UA.to_string()),
                referer: referer.clone().unwrap_or_default(),
                origin: origin.clone().unwrap_or_default(),
                extra: extra.clone(),
            },
        }
    }
}

/// `https://host[:port]` of a URL, or `None` if it does not parse that far.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() || rest.is_empty() {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// One ClearKey pair. Stored normalised as lowercase hex (32 chars each).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearKey {
    pub kid_hex: String,
    pub key_hex: String,
}

impl ClearKey {
    /// Parse the shapes sources actually hand out:
    /// `kid:key`, `kid=key`, or a bare `key` (kid empty), where each side
    /// may be hex (with or without dashes) or base64url (JWK style).
    pub fn parse(s: &str) -> Result<ClearKey> {
        let s = s.trim();
        let (kid, key) = match s.split_once([':', '=']) {
            Some((k, v)) => (k.trim(), v.trim()),
            None => ("", s),
        };
        Ok(ClearKey {
            kid_hex: if kid.is_empty() {
                String::new()
            } else {
                normalize_key_material(kid)?
            },
            key_hex: normalize_key_material(key)?,
        })
    }
}

/// Hex-or-base64url 16-byte value -> lowercase hex.
fn normalize_key_material(s: &str) -> Result<String> {
    // Dashes mean UUID-style hex here, but '-' is also a base64url
    // character — only strip them when what remains is 32 hex chars.
    let no_dashes: String = s
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .collect();
    if no_dashes.len() == 32 && no_dashes.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(no_dashes.to_ascii_lowercase());
    }
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64url_decode(&compact)
        .ok_or_else(|| PlayerError::Invalid(format!("bad ClearKey value: {s:?}")))?;
    if bytes.len() != 16 {
        return Err(PlayerError::Invalid(format!(
            "ClearKey value must be 16 bytes, got {}: {s:?}",
            bytes.len()
        )));
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn base64url_decode(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for &c in s.as_bytes() {
        if c == b'=' {
            break;
        }
        acc = (acc << 6) | val(c)?;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}

/// One playable server for a title. The UI shows `label` only
/// ("Server 1", "Server 2", ...) — never a source-site name.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Server {
    pub label: String,
    pub url: String,
    pub kind: StreamKind,
    pub headers: HeaderProfile,
    pub clearkey: Vec<ClearKey>,
}

#[allow(dead_code)]
impl Server {
    pub fn new(label: impl Into<String>, url: impl Into<String>) -> Server {
        let url = url.into();
        let kind = StreamKind::detect(&url);
        Server {
            label: label.into(),
            url,
            kind,
            headers: HeaderProfile::Browser { referer: None },
            clearkey: Vec::new(),
        }
    }
    pub fn embed(label: impl Into<String>, url: impl Into<String>) -> Server {
        let mut s = Server::new(label, url);
        s.kind = StreamKind::Embed;
        s
    }
    pub fn with_headers(mut self, headers: HeaderProfile) -> Server {
        self.headers = headers;
        self
    }
    pub fn with_clearkey(mut self, keys: Vec<ClearKey>) -> Server {
        self.clearkey = keys;
        self
    }
}

/// What [`Player::play`] actually did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayOutcome {
    /// mpv accepted the stream (it may still fail to load; watch events /
    /// [`Mpv::poll_event`] and offer the next server on `end-file`).
    Playing { server_index: usize, kind: StreamKind },
    /// Embed-only: opened in the system browser instead of mpv.
    OpenedInBrowser { url: String },
}

/// Snapshot of mpv state for the app's own controls / progress bar.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct PlaybackState {
    pub paused: bool,
    pub time_pos: Option<f64>,
    pub duration: Option<f64>,
    pub volume: f64,
    pub muted: bool,
    pub fullscreen: bool,
    pub speed: f64,
    pub eof_reached: bool,
    pub title: Option<String>,
}

/// An unsolicited mpv event (`file-loaded`, `end-file`, `pause`, ...).
/// `raw` is the full JSON line for anything this struct does not model.
#[derive(Debug, Clone)]
pub struct PlayerEvent {
    pub name: String,
    pub raw: String,
}

#[derive(Debug)]
pub enum PlayerError {
    /// mpv binary not found (message says where we looked).
    MpvNotFound(String),
    Io(std::io::Error),
    /// mpv answered a command with an error string.
    Mpv(String),
    /// No reply within the deadline, or the IPC stream closed.
    Timeout(String),
    Invalid(String),
}

impl std::fmt::Display for PlayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlayerError::MpvNotFound(m) => write!(f, "mpv not found: {m}"),
            PlayerError::Io(e) => write!(f, "io error: {e}"),
            PlayerError::Mpv(m) => write!(f, "mpv error: {m}"),
            PlayerError::Timeout(m) => write!(f, "mpv IPC timeout: {m}"),
            PlayerError::Invalid(m) => write!(f, "invalid request: {m}"),
        }
    }
}
impl std::error::Error for PlayerError {}
impl From<std::io::Error> for PlayerError {
    fn from(e: std::io::Error) -> Self {
        PlayerError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, PlayerError>;

// ------------------------------------------------------------ mpv lookup ---

/// Locate the bundled mpv. Order: `$AAYUSHTV_MPV`, `mpv/mpv.exe` beside
/// the app exe (the CI bundle layout), `mpv.exe` beside the exe,
/// `./mpv/…` relative to the working dir (dev runs), then bare `mpv`
/// from PATH (Linux/macOS dev).
pub fn find_mpv() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("AAYUSHTV_MPV") {
        if !p.trim().is_empty() {
            let p = PathBuf::from(p);
            if p.is_file() {
                return Ok(p);
            }
            return Err(PlayerError::MpvNotFound(format!(
                "AAYUSHTV_MPV={} does not exist",
                p.display()
            )));
        }
    }
    let exe_name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("mpv").join(exe_name));
            candidates.push(dir.join(exe_name));
        }
    }
    candidates.push(PathBuf::from("mpv").join(exe_name));
    for c in &candidates {
        if c.is_file() {
            return Ok(c.clone());
        }
    }
    // PATH lookup (also the normal case on Linux/macOS).
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let c = dir.join(exe_name);
            if c.is_file() {
                return Ok(c);
            }
        }
    }
    Err(PlayerError::MpvNotFound(format!(
        "looked in {} and PATH; keep the mpv folder next to the app exe",
        candidates
            .iter()
            .map(|c| c.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

// -------------------------------------------------------------- transport ---

static IPC_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique IPC endpoint for this player instance.
fn ipc_endpoint() -> String {
    let n = IPC_COUNTER.fetch_add(1, Ordering::Relaxed);
    // Not a security boundary (mpv IPC has no auth); just collision-free.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32);
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\aayushtv-mpv-{}-{n}-{nonce:x}", std::process::id())
    }
    #[cfg(not(windows))]
    {
        std::env::temp_dir()
            .join(format!(
                "aayushtv-mpv-{}-{n}-{nonce:x}.sock",
                std::process::id()
            ))
            .to_string_lossy()
            .into_owned()
    }
}

/// One duplex IPC stream. Windows named pipes and unix sockets both
/// reduce to a readable+writable handle we can clone for the reader
/// thread; that is the whole platform difference.
#[cfg(windows)]
type IpcStream = std::fs::File;
#[cfg(unix)]
type IpcStream = std::os::unix::net::UnixStream;

fn connect_ipc(endpoint: &str) -> std::io::Result<IpcStream> {
    #[cfg(windows)]
    {
        // Opening a named pipe read+write gives a duplex client handle.
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(endpoint)
    }
    #[cfg(unix)]
    {
        std::os::unix::net::UnixStream::connect(endpoint)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = endpoint;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "mpv IPC unsupported on this platform",
        ))
    }
}

fn clone_ipc(s: &IpcStream) -> std::io::Result<IpcStream> {
    s.try_clone()
}

// ---------------------------------------------------------------- player ---

/// A running mpv subprocess plus its IPC connection. One per app; reuse
/// it across titles/servers instead of respawning (respawn only via
/// [`Mpv::restart`] if mpv died).
struct Mpv {
    child: Child,
    writer: IpcStream,
    lines: Receiver<String>,
    endpoint: String,
    next_id: u64,
    pending_events: VecDeque<PlayerEvent>,
    servers: Vec<Server>,
    current: Option<usize>,
    title: String,
}

#[allow(dead_code)] // switch/next_server failover kept for multi-server play
impl Mpv {
    /// Spawn bundled mpv (idle, own window, OSC on so the user also has
    /// mpv's native controls) and connect IPC. Waits up to ~5 s for the
    /// pipe/socket to appear.
    pub fn spawn() -> Result<Mpv> {
        Self::spawn_with(&find_mpv()?)
    }

    pub fn spawn_with(mpv: &Path) -> Result<Mpv> {
        let endpoint = ipc_endpoint();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&endpoint);
        let mut child = Command::new(mpv)
            .args([
                "--no-config",
                "--idle=yes",
                "--force-window=yes",
                "--osc=yes",
                "--input-default-bindings=yes",
                "--keep-open=yes",
                "--cache=yes",
                "--demuxer-max-bytes=64MiB",
                "--demuxer-max-back-bytes=16MiB",
                "--ytdl=no",
                &format!("--input-ipc-server={endpoint}"),
                "--title=Aayush TV",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                PlayerError::MpvNotFound(format!("cannot start {}: {e}", mpv.display()))
            })?;

        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match connect_ipc(&endpoint) {
                Ok(s) => break s,
                Err(e) => {
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(PlayerError::Mpv(format!(
                            "mpv exited immediately ({status}); check the bundled mpv folder is complete"
                        )));
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        return Err(PlayerError::Timeout(format!(
                            "mpv IPC {endpoint} never appeared: {e}"
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };

        let reader = clone_ipc(&stream)?;
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut reader: Box<dyn Read + Send> = Box::new(reader);
            let mut buf = BufReader::new(&mut *reader);
            let mut line = String::new();
            loop {
                line.clear();
                match buf.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.trim_end().to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let mut player = Mpv {
            child,
            writer: stream,
            lines: rx,
            endpoint,
            next_id: 1,
            pending_events: VecDeque::new(),
            servers: Vec::new(),
            current: None,
            title: String::new(),
        };
        // Observe the properties a UI progress bar / failover logic needs.
        for (id, prop) in [
            (1, "pause"),
            (2, "time-pos"),
            (3, "duration"),
            (4, "eof-reached"),
            (5, "fullscreen"),
            (6, "volume"),
        ] {
            let _ = player.command(&format!(
                r#"["observe_property",{id},{}]"#,
                json_string(prop)
            ));
        }
        Ok(player)
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Kill and respawn mpv (e.g. after the user closed its window),
    /// keeping the server list. Position is *not* preserved.
    pub fn restart(&mut self) -> Result<()> {
        let servers = std::mem::take(&mut self.servers);
        let current = self.current;
        let title = std::mem::take(&mut self.title);
        self.shutdown();
        *self = Mpv::spawn()?;
        self.servers = servers;
        self.current = current;
        self.title = title;
        Ok(())
    }

    /// Quit mpv and clean up the unix socket (named pipes clean
    /// themselves up when the last handle closes).
    pub fn shutdown(&mut self) {
        let _ = self.command(r#"["quit"]"#);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                _ if Instant::now() >= deadline => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.endpoint);
    }

    // ------------------------------------------------------------ playing ---

    /// Play `servers[index]` under `title`. Embed-only servers open in
    /// the browser instead (see [`PlayOutcome`]). Replaces the server
    /// list, so [`Player::switch_server`] / [`Mpv::next_server`]
    /// afterwards refer to this title's servers.
    pub fn play(
        &mut self,
        title: &str,
        servers: Vec<Server>,
        index: usize,
    ) -> Result<PlayOutcome> {
        if servers.is_empty() {
            return Err(PlayerError::Invalid("no servers to play".into()));
        }
        if index >= servers.len() {
            return Err(PlayerError::Invalid(format!(
                "server index {index} out of range ({} servers)",
                servers.len()
            )));
        }
        self.title = title.to_string();
        self.servers = servers;
        self.load_current(index, None)
    }

    /// Switch to another server of the current title, keeping playback
    /// position, paused state, volume and fullscreen.
    pub fn switch_server(&mut self, index: usize) -> Result<PlayOutcome> {
        if index >= self.servers.len() {
            return Err(PlayerError::Invalid(format!(
                "server index {index} out of range ({} servers)",
                self.servers.len()
            )));
        }
        let resume = self.state().ok();
        self.load_current(index, resume.as_ref())
    }

    /// Failover: advance to the next server (wrapping is *not* done —
    /// `Ok(None)` means every server has been tried; surface that).
    pub fn next_server(&mut self) -> Result<Option<PlayOutcome>> {
        let next = self.current.map(|c| c + 1).unwrap_or(0);
        if next >= self.servers.len() {
            return Ok(None);
        }
        Ok(Some(self.switch_server(next)?))
    }

    pub fn servers(&self) -> &[Server] {
        &self.servers
    }
    pub fn current_server(&self) -> Option<usize> {
        self.current
    }
    pub fn current_label(&self) -> Option<&str> {
        self.current
            .and_then(|i| self.servers.get(i))
            .map(|s| s.label.as_str())
    }

    fn load_current(
        &mut self,
        index: usize,
        resume: Option<&PlaybackState>,
    ) -> Result<PlayOutcome> {
        let server = self.servers[index].clone();
        if !server.kind.is_direct() {
            open_in_browser(&server.url)?;
            self.current = Some(index);
            return Ok(PlayOutcome::OpenedInBrowser { url: server.url });
        }
        if !self.is_alive() {
            self.restart()?;
        }
        self.apply_headers_and_keys(&server)?;
        // Per-file options object (mpv >= 0.38): title + start position
        // without touching global options. Older mpv rejects the 4th
        // argument; fall back to a plain loadfile + explicit seek.
        let start = resume.and_then(|r| r.time_pos).filter(|t| *t > 1.0);
        let mut opts = format!(r#""force-media-title":{}"#, json_string(&self.title));
        if let Some(t) = start {
            opts.push_str(&format!(r#","start":{t:.3}"#));
        }
        let cmd = format!(
            r#"["loadfile",{},"replace",-1,{{{opts}}}]"#,
            json_string(&server.url)
        );
        if self.command(&cmd).is_err() {
            self.command(&format!(
                r#"["loadfile",{},"replace"]"#,
                json_string(&server.url)
            ))?;
            if let Some(t) = start {
                // The file may not be seekable yet; best effort only.
                let _ = self.seek_absolute(t);
            }
        }
        if let Some(r) = resume {
            let _ = self.set_volume(r.volume);
            let _ = self.set_fullscreen(r.fullscreen);
            let _ = self.set_paused(r.paused);
        } else {
            let _ = self.set_paused(false);
        }
        self.current = Some(index);
        Ok(PlayOutcome::Playing {
            server_index: index,
            kind: server.kind,
        })
    }

    /// Reset every header/key option for this server, every time.
    /// mpv options are global: skipping a field here is exactly how a
    /// previous server's Referer leaks into the next stream.
    fn apply_headers_and_keys(&mut self, server: &Server) -> Result<()> {
        let h = server.headers.resolve(&server.url);
        self.set_property_str("user-agent", &h.user_agent)?;
        // Empty string clears the referrer (no Referer header sent).
        self.set_property_str("referrer", &h.referer)?;
        let mut fields: Vec<String> = Vec::new();
        if !h.origin.is_empty() {
            fields.push(format!("Origin: {}", h.origin));
        }
        for (k, v) in &h.extra {
            fields.push(format!("{k}: {v}"));
        }
        let fields_json = fields
            .iter()
            .map(|f| json_string(f))
            .collect::<Vec<_>>()
            .join(",");
        self.command(&format!(
            r#"["set_property","http-header-fields",[{fields_json}]]"#
        ))?;
        // ClearKey via FFmpeg's DASH/MOV demuxer options. Single key:
        // cenc_decryption_key=<hex>. Multiple: cenc_decryption_keys as a
        // kid=key dict (':'-separated; ',' would split mpv's own list).
        let lavf = if server.clearkey.is_empty() {
            String::new()
        } else if server.clearkey.len() == 1 && server.clearkey[0].kid_hex.is_empty() {
            format!("cenc_decryption_key={}", server.clearkey[0].key_hex)
        } else if server.clearkey.len() == 1 {
            // One kid:key pair: still give FFmpeg the default key too, so
            // single-key streams whose KID differs still decrypt.
            format!(
                "cenc_decryption_key={},cenc_decryption_keys={}={}",
                server.clearkey[0].key_hex, server.clearkey[0].kid_hex, server.clearkey[0].key_hex
            )
        } else {
            let dict = server
                .clearkey
                .iter()
                .filter(|k| !k.kid_hex.is_empty())
                .map(|k| format!("{}={}", k.kid_hex, k.key_hex))
                .collect::<Vec<_>>()
                .join(":");
            format!("cenc_decryption_keys={dict}")
        };
        // demuxer-lavf-o is a key=value list option; set it as an array
        // of "k=v" strings, empty array = cleared.
        let items = if lavf.is_empty() {
            String::new()
        } else {
            lavf.split(',')
                .map(json_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        // A failure here (very old mpv) must not block plain playback.
        let _ = self.command(&format!(
            r#"["set_property","demuxer-lavf-o",[{items}]]"#
        ));
        Ok(())
    }

    // ------------------------------------------------------------ controls ---

    pub fn set_paused(&mut self, paused: bool) -> Result<()> {
        self.command(&format!(r#"["set_property","pause",{paused}]"#))
            .map(|_| ())
    }
    pub fn pause(&mut self) -> Result<()> {
        self.set_paused(true)
    }
    pub fn resume(&mut self) -> Result<()> {
        self.set_paused(false)
    }
    pub fn toggle_pause(&mut self) -> Result<()> {
        self.command(r#"["cycle","pause"]"#).map(|_| ())
    }
    /// Relative seek in seconds (negative = back). Exact-ish for VOD;
    /// live HLS/DASH seeks within the available window only.
    pub fn seek_relative(&mut self, secs: f64) -> Result<()> {
        self.command(&format!(r#"["seek",{secs:.3},"relative"]"#))
            .map(|_| ())
    }
    pub fn seek_absolute(&mut self, secs: f64) -> Result<()> {
        self.command(&format!(r#"["seek",{:.3},"absolute"]"#, secs.max(0.0)))
            .map(|_| ())
    }
    /// Volume 0..=100 (mpv allows boosting to 130; the UI slider should
    /// stay in 0..=100, so clamp there).
    pub fn set_volume(&mut self, volume: f64) -> Result<()> {
        let v = volume.clamp(0.0, 100.0);
        self.command(&format!(r#"["set_property","volume",{v:.1}]"#))
            .map(|_| ())
    }
    pub fn toggle_mute(&mut self) -> Result<()> {
        self.command(r#"["cycle","mute"]"#).map(|_| ())
    }
    pub fn set_speed(&mut self, speed: f64) -> Result<()> {
        let s = speed.clamp(0.25, 3.0);
        self.command(&format!(r#"["set_property","speed",{s:.2}]"#))
            .map(|_| ())
    }
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<()> {
        self.command(&format!(
            r#"["set_property","fullscreen",{fullscreen}]"#
        ))
        .map(|_| ())
    }
    pub fn toggle_fullscreen(&mut self) -> Result<()> {
        self.command(r#"["cycle","fullscreen"]"#).map(|_| ())
    }
    /// Stop playback but keep mpv (and its window) alive for reuse.
    pub fn stop(&mut self) -> Result<()> {
        self.command(r#"["stop"]"#).map(|_| ())
    }
    /// Show a short message in mpv's window (e.g. "Server 2").
    pub fn show_text(&mut self, text: &str) -> Result<()> {
        self.command(&format!(
            r#"["show-text",{},2000]"#,
            json_string(text)
        ))
        .map(|_| ())
    }

    /// Current state; individual properties that are unavailable right
    /// now (no file loaded yet) come back as defaults/`None`, not errors.
    pub fn state(&mut self) -> Result<PlaybackState> {
        Ok(PlaybackState {
            paused: self.get_bool("pause").unwrap_or(false),
            time_pos: self.get_f64("time-pos").ok(),
            duration: self.get_f64("duration").ok().filter(|d| *d > 0.0),
            volume: self.get_f64("volume").unwrap_or(100.0),
            muted: self.get_bool("mute").unwrap_or(false),
            fullscreen: self.get_bool("fullscreen").unwrap_or(false),
            speed: self.get_f64("speed").unwrap_or(1.0),
            eof_reached: self.get_bool("eof-reached").unwrap_or(false),
            title: self.get_string("media-title").ok(),
        })
    }

    /// Drain one pending mpv event without blocking. Call in the UI
    /// loop; on `end-file` with an error reason, offer/try
    /// [`Mpv::next_server`].
    pub fn poll_event(&mut self) -> Option<PlayerEvent> {
        if let Some(e) = self.pending_events.pop_front() {
            return Some(e);
        }
        loop {
            match self.lines.try_recv() {
                Ok(line) => {
                    if let Some(e) = parse_event(&line) {
                        return Some(e);
                    }
                    // A stray reply with no waiter: ignore.
                }
                Err(_) => return None,
            }
        }
    }

    // ---------------------------------------------------------------- IPC ---

    fn set_property_str(&mut self, name: &str, value: &str) -> Result<()> {
        self.command(&format!(
            r#"["set_property",{},{}]"#,
            json_string(name),
            json_string(value)
        ))
        .map(|_| ())
    }
    fn get_bool(&mut self, name: &str) -> Result<bool> {
        let data = self.command(&format!(r#"["get_property",{}]"#, json_string(name)))?;
        parse_bool_data(&data)
            .ok_or_else(|| PlayerError::Mpv(format!("{name}: unexpected reply {data}")))
    }
    fn get_f64(&mut self, name: &str) -> Result<f64> {
        let data = self.command(&format!(r#"["get_property",{}]"#, json_string(name)))?;
        parse_f64_data(&data)
            .ok_or_else(|| PlayerError::Mpv(format!("{name}: unexpected reply {data}")))
    }
    fn get_string(&mut self, name: &str) -> Result<String> {
        let data = self.command(&format!(r#"["get_property",{}]"#, json_string(name)))?;
        parse_string_data(&data)
            .ok_or_else(|| PlayerError::Mpv(format!("{name}: unexpected reply {data}")))
    }

    /// Send one JSON IPC command (already-serialised array) and wait for
    /// its reply, queueing any events that arrive meanwhile. Returns the
    /// reply's raw `data` JSON (`"null"` when absent).
    fn command(&mut self, command_json: &str) -> Result<String> {
        let id = self.next_id;
        self.next_id += 1;
        let line = format!(r#"{{"command":{command_json},"request_id":{id}}}"#);
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()?;

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(PlayerError::Timeout(format!("command {command_json}")));
            }
            match self.lines.recv_timeout(remaining) {
                Ok(reply) => {
                    if let Some(event) = parse_event(&reply) {
                        self.pending_events.push_back(event);
                        continue;
                    }
                    if reply_request_id(&reply) != Some(id) {
                        continue; // reply to an earlier fire-and-forget
                    }
                    let err = reply_error(&reply).unwrap_or_else(|| "success".into());
                    if err != "success" {
                        return Err(PlayerError::Mpv(err));
                    }
                    return Ok(reply_data(&reply).unwrap_or_else(|| "null".into()));
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(PlayerError::Timeout(format!("command {command_json}")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(PlayerError::Timeout(
                        "mpv IPC closed (mpv exited?)".into(),
                    ));
                }
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // Best effort: do not leave an orphan mpv window behind.
        let _ = self.child.kill();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.endpoint);
    }
}

// ------------------------------------------------------- browser fallback ---

/// Open an embed-only page in the system browser. Only http(s) URLs,
/// no quotes/control characters (the Windows `start` path goes through
/// cmd, so this validation is load-bearing, not decoration).
pub fn open_in_browser(url: &str) -> Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_control() || c == '"' || c == ' ')
    {
        return Err(PlayerError::Invalid(format!(
            "refusing to open non-http(s) or unsafe URL in browser: {url:?}"
        )));
    }
    #[cfg(windows)]
    {
        // `start` is a cmd builtin; empty title arg first so a quoted
        // URL is not taken as the window title.
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(url).spawn()?;
    }
    Ok(())
}

// ------------------------------------------------------------ mini JSON ---
// Just enough for mpv IPC: escape strings on the way out; pull `error`,
// `request_id`, `event` and scalar `data` out of replies. Not a general
// JSON parser — if parts 1/2 already depend on serde_json, these helpers
// can be swapped for it without changing the public API.

/// JSON-escape a string, including the surrounding quotes.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Value of a top-level `"key":"..."` string field, unescaped.
fn json_str_field<'a>(json: &'a str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut i = json.find(&needle)? + needle.len();
    let bytes = json.as_bytes();
    while i < bytes.len() && (bytes[i] == b':' || bytes[i].is_ascii_whitespace()) {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'"' {
        return None;
    }
    parse_json_string_at(json, i).map(|(s, _)| s)
}

/// Parse a JSON string starting at byte `start` (the opening quote).
/// Returns the unescaped string and the index just past the close quote.
fn parse_json_string_at(json: &str, start: usize) -> Option<(String, usize)> {
    let bytes = json.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                i += 1;
                match *bytes.get(i)? {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        let hex = json.get(i + 1..i + 5)?;
                        let mut cp = u32::from_str_radix(hex, 16).ok()?;
                        i += 4;
                        // Surrogate pair.
                        if (0xD800..0xDC00).contains(&cp)
                            && json.get(i + 1..i + 3) == Some("\\u")
                        {
                            if let Ok(lo) =
                                u32::from_str_radix(json.get(i + 3..i + 7)?, 16)
                            {
                                if (0xDC00..0xE000).contains(&lo) {
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    i += 6;
                                }
                            }
                        }
                        out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    }
                    _ => return None,
                }
                i += 1;
            }
            _ => {
                // Copy one UTF-8 char.
                let ch_len = utf8_len(bytes[i]);
                out.push_str(json.get(i..i + ch_len)?);
                i += ch_len;
            }
        }
    }
    None
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

fn parse_event(line: &str) -> Option<PlayerEvent> {
    let name = json_str_field(line, "event")?;
    Some(PlayerEvent {
        name,
        raw: line.to_string(),
    })
}

fn reply_error(line: &str) -> Option<String> {
    json_str_field(line, "error")
}

fn reply_request_id(line: &str) -> Option<u64> {
    let needle = "\"request_id\"";
    let mut i = line.find(needle)? + needle.len();
    let bytes = line.as_bytes();
    while i < bytes.len() && (bytes[i] == b':' || bytes[i].is_ascii_whitespace()) {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    line.get(start..i)?.parse().ok()
}

/// Raw JSON of the reply's `data` field (scalar or object/array, balanced).
fn reply_data(line: &str) -> Option<String> {
    let needle = "\"data\"";
    let mut i = line.find(needle)? + needle.len();
    let bytes = line.as_bytes();
    while i < bytes.len() && (bytes[i] == b':' || bytes[i].is_ascii_whitespace()) {
        i += 1;
    }
    let start = i;
    match *bytes.get(i)? {
        b'"' => {
            let (_, end) = parse_json_string_at(line, i)?;
            Some(line[start..end].to_string())
        }
        b'{' | b'[' => {
            let mut depth = 0i32;
            let mut in_str = false;
            let mut esc = false;
            while i < bytes.len() {
                let b = bytes[i];
                if in_str {
                    if esc {
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else {
                    match b {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(line[start..=i].to_string());
                            }
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            None
        }
        _ => {
            while i < bytes.len() && bytes[i] != b',' && bytes[i] != b'}' {
                i += 1;
            }
            Some(line[start..i].trim().to_string())
        }
    }
}

fn parse_bool_data(data: &str) -> Option<bool> {
    match data.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
fn parse_f64_data(data: &str) -> Option<f64> {
    data.trim().parse().ok()
}
fn parse_string_data(data: &str) -> Option<String> {
    parse_json_string_at(data.trim(), 0).map(|(s, _)| s)
}


// ------------------------------------------------------- app-facing API ---
// INTERFACES.md contract: `Player::new`, `play(title, &ServerOption)`,
// `stop`, `is_playing`, `now_playing`, `ui`. The mpv subprocess is
// spawned lazily on the first Stream play (never at app start, so a
// missing mpv folder only surfaces when the user actually plays
// something) and shut down on `stop()` so its window closes too.

/// Map API headers onto an engine header profile.
///
/// Contract from models.rs/API.md: an **empty** vec means player
/// defaults and *no Referer* (TV serials rely on this). A non-empty
/// vec is applied exactly as given — `User-Agent` / `Referer` (or
/// `Referrer`) / `Origin` go to their mpv options, everything else to
/// `http-header-fields`; no Referer is invented when the API did not
/// supply one. An explicit empty Referer value also means "send none".
fn header_profile(headers: &[(String, String)]) -> HeaderProfile {
    if headers.is_empty() {
        return HeaderProfile::Default;
    }
    let mut user_agent = None;
    let mut referer = None;
    let mut origin = None;
    let mut extra = Vec::new();
    for (k, v) in headers {
        match k.trim().to_ascii_lowercase().as_str() {
            "user-agent" => user_agent = Some(v.clone()),
            "referer" | "referrer" => {
                referer = if v.trim().is_empty() { None } else { Some(v.clone()) };
            }
            "origin" => {
                origin = if v.trim().is_empty() { None } else { Some(v.clone()) };
            }
            _ => extra.push((k.clone(), v.clone())),
        }
    }
    HeaderProfile::Custom { user_agent, referer, origin, extra }
}

/// Build the engine server for one API `ServerOption` (Stream kind).
/// The API's kind wins over URL sniffing: a Stream whose URL merely
/// *looks* like an embed page is still handed to mpv (`Unknown`).
fn engine_server(server: &ServerOption) -> std::result::Result<Server, String> {
    let mut kind = StreamKind::detect(&server.url);
    if kind == StreamKind::Embed {
        kind = StreamKind::Unknown;
    }
    let clearkey = match &server.clear_key {
        Some(raw) if !raw.trim().is_empty() => {
            vec![ClearKey::parse(raw).map_err(|e| format!("Bad ClearKey from server: {e}"))?]
        }
        _ => Vec::new(),
    };
    Ok(Server {
        label: server.label.clone(),
        url: server.url.clone(),
        kind,
        headers: header_profile(&server.headers),
        clearkey,
    })
}

fn fmt_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// App-facing player. `is_playing()` is honest: true only while mpv is
/// actually playing/paused on a stream. Browser hand-offs and errors
/// are reported via [`Player::has_notice`] + a notice bar in `ui()`,
/// never by pretending playback started.
pub struct Player {
    mpv: Option<Mpv>,
    now_playing: Option<String>,
    server_label: Option<String>,
    notice: Option<String>,
    state: PlaybackState,
    seek_pos: f64,
    seeking: bool,
    volume: f64,
    last_poll: Option<Instant>,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        Self {
            mpv: None,
            now_playing: None,
            server_label: None,
            notice: None,
            state: PlaybackState::default(),
            seek_pos: 0.0,
            seeking: false,
            volume: 100.0,
            last_poll: None,
        }
    }

    /// Play `server` for `title`. Stream -> bundled mpv (own window);
    /// Embed/Download -> system browser + notice. Errors (mpv missing,
    /// bad ClearKey, unsafe URL) land in the notice bar, not a panic.
    pub fn play(&mut self, title: &str, server: &ServerOption) {
        self.notice = None;
        if server.url.trim().is_empty() {
            self.notice = Some(format!("{title}: this server has no playable URL."));
            return;
        }
        match server.kind {
            ServerKind::Embed | ServerKind::Download => {
                let what = if server.kind == ServerKind::Embed {
                    "this server plays in the browser"
                } else {
                    "download opened in the browser"
                };
                match open_in_browser(&server.url) {
                    Ok(()) => {
                        self.notice = Some(format!("{title} — {what} ({})", server.label));
                    }
                    Err(e) => {
                        self.notice = Some(format!("Could not open browser for {title}: {e}"));
                    }
                }
            }
            ServerKind::Stream => {
                let engine = match engine_server(server) {
                    Ok(e) => e,
                    Err(e) => {
                        self.notice = Some(format!("{title}: {e}"));
                        return;
                    }
                };
                if self.mpv.is_none() {
                    match Mpv::spawn() {
                        Ok(m) => self.mpv = Some(m),
                        Err(e) => {
                            self.notice = Some(format!(
                                "Could not start the player for {title}: {e}"
                            ));
                            return;
                        }
                    }
                }
                let mpv = self.mpv.as_mut().expect("mpv just spawned");
                match mpv.play(title, vec![engine], 0) {
                    Ok(PlayOutcome::Playing { .. }) => {
                        self.now_playing = Some(title.to_owned());
                        self.server_label = Some(server.label.clone());
                        self.state = PlaybackState { volume: self.volume, ..Default::default() };
                        self.seek_pos = 0.0;
                        self.last_poll = None;
                    }
                    Ok(PlayOutcome::OpenedInBrowser { .. }) => {
                        // engine_server forces Stream kinds direct, so
                        // this is unreachable in practice; stay honest.
                        self.notice =
                            Some(format!("{title} — opened in the browser ({})", server.label));
                    }
                    Err(e) => {
                        self.now_playing = None;
                        self.server_label = None;
                        self.notice = Some(format!(
                            "Could not play {title} ({}): {e} — try another server.",
                            server.label
                        ));
                    }
                }
            }
        }
    }

    /// Stop playback and close the mpv window; also dismisses any notice.
    pub fn stop(&mut self) {
        if let Some(mut mpv) = self.mpv.take() {
            mpv.shutdown();
        }
        self.now_playing = None;
        self.server_label = None;
        self.notice = None;
        self.state = PlaybackState::default();
        self.seek_pos = 0.0;
        self.seeking = false;
    }

    pub fn is_playing(&self) -> bool {
        self.now_playing.is_some() && self.mpv.is_some()
    }

    pub fn now_playing(&self) -> Option<&str> {
        self.now_playing.as_deref()
    }

    /// True when `ui()` has a notice bar to show (browser hand-off,
    /// error, player closed). app.rs draws `ui()` when this or
    /// `is_playing()` is true.
    pub fn has_notice(&self) -> bool {
        self.notice.is_some()
    }

    /// Drain mpv events + refresh cached state (throttled to ~2 Hz;
    /// `state()` is several IPC round-trips). Detects the user closing
    /// the mpv window and stream errors so the bar never lies.
    fn poll(&mut self) {
        let Some(mpv) = self.mpv.as_mut() else { return };
        if self.now_playing.is_none() {
            return;
        }
        while let Some(ev) = mpv.poll_event() {
            if ev.name == "end-file" && ev.raw.contains("\"reason\":\"error\"") {
                self.notice = Some(
                    "Stream stopped or could not load — try another server.".to_string(),
                );
            }
        }
        if !mpv.is_alive() {
            self.mpv = None;
            self.now_playing = None;
            self.server_label = None;
            if self.notice.is_none() {
                self.notice = Some("Player window closed.".to_string());
            }
            return;
        }
        let due = self
            .last_poll
            .map(|t| t.elapsed() >= Duration::from_millis(500))
            .unwrap_or(true);
        if due {
            self.last_poll = Some(Instant::now());
            if let Ok(state) = mpv.state() {
                if !self.seeking {
                    self.seek_pos = state.time_pos.unwrap_or(self.seek_pos);
                }
                self.volume = state.volume;
                self.state = state;
            }
        }
    }

    /// Controls bar (title, pause, seek, volume, fullscreen, stop) plus
    /// any notice bar. mpv itself plays in its own window; this bar is
    /// the in-app remote control. No-op when idle with no notice.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.poll();
        if self.is_playing() {
            // Keep progress/state fresh without busy repainting.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if let Some(notice) = self.notice.clone() {
            egui::Frame::default()
                .fill(theme::SURFACE)
                .rounding(egui::Rounding::same(theme::RADIUS))
                .inner_margin(14.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("ℹ").color(theme::ACCENT_BRIGHT).size(16.0));
                        ui.label(RichText::new(&notice).color(theme::TEXT).size(14.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("✕ Close").clicked() {
                                self.notice = None;
                            }
                        });
                    });
                });
            ui.add_space(12.0);
        }
        if !self.is_playing() {
            return;
        }
        let title = self.now_playing.clone().unwrap_or_default();
        let label = self.server_label.clone().unwrap_or_default();
        let paused = self.state.paused;
        let duration = self.state.duration;
        let mut stop = false;
        egui::Frame::default()
            .fill(theme::SURFACE)
            .rounding(egui::Rounding::same(theme::RADIUS))
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if paused { "⏸" } else { "▶" })
                            .color(theme::ACCENT_BRIGHT)
                            .size(18.0),
                    );
                    ui.label(
                        RichText::new(format!("Now playing: {}", widgets::truncate(&title, 64)))
                            .color(theme::TEXT)
                            .size(16.0),
                    );
                    if !label.is_empty() {
                        ui.label(RichText::new(label).color(theme::MUTED).size(13.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("■ Stop").clicked() {
                            stop = true;
                        }
                        if ui
                            .button("⛶ Fullscreen")
                            .on_hover_text("Fullscreen the player window")
                            .clicked()
                        {
                            if let Some(mpv) = self.mpv.as_mut() {
                                let _ = mpv.toggle_fullscreen();
                            }
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("⏪ 10s").on_hover_text("Back 10 seconds").clicked() {
                        if let Some(mpv) = self.mpv.as_mut() {
                            let _ = mpv.seek_relative(-10.0);
                        }
                        self.last_poll = None;
                    }
                    let pause_label = if paused { "▶ Play" } else { "⏸ Pause" };
                    if ui.button(pause_label).clicked() {
                        if let Some(mpv) = self.mpv.as_mut() {
                            let _ = mpv.toggle_pause();
                        }
                        self.state.paused = !paused;
                        self.last_poll = None;
                    }
                    if ui.button("10s ⏩").on_hover_text("Forward 10 seconds").clicked() {
                        if let Some(mpv) = self.mpv.as_mut() {
                            let _ = mpv.seek_relative(10.0);
                        }
                        self.last_poll = None;
                    }
                    ui.label(
                        RichText::new(fmt_time(self.seek_pos)).color(theme::MUTED).size(13.0),
                    );
                    if let Some(dur) = duration.filter(|d| *d > 0.0) {
                        let slider = egui::Slider::new(&mut self.seek_pos, 0.0..=dur)
                            .show_value(false);
                        let resp = ui.add_sized(
                            egui::Vec2::new((ui.available_width() - 320.0).max(120.0), 20.0),
                            slider,
                        );
                        self.seeking = resp.dragged();
                        if resp.drag_stopped() {
                            if let Some(mpv) = self.mpv.as_mut() {
                                let _ = mpv.seek_absolute(self.seek_pos);
                            }
                            self.last_poll = None;
                        }
                        ui.label(
                            RichText::new(fmt_time(dur)).color(theme::MUTED).size(13.0),
                        );
                    } else {
                        ui.label(RichText::new("LIVE").color(theme::ACCENT_BRIGHT).size(13.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let vol_slider =
                            egui::Slider::new(&mut self.volume, 0.0..=100.0).show_value(false);
                        let resp = ui.add_sized(egui::Vec2::new(110.0, 20.0), vol_slider);
                        if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                            if let Some(mpv) = self.mpv.as_mut() {
                                let _ = mpv.set_volume(self.volume);
                            }
                        }
                        let mute_label = if self.state.muted { "🔇" } else { "🔊" };
                        if ui.button(mute_label).on_hover_text("Mute / unmute").clicked() {
                            if let Some(mpv) = self.mpv.as_mut() {
                                let _ = mpv.toggle_mute();
                            }
                            self.state.muted = !self.state.muted;
                            self.last_poll = None;
                        }
                    });
                });
            });
        ui.add_space(12.0);
        if stop {
            self.stop();
        }
    }
}

// ------------------------------------------------------------------ tests ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kinds() {
        assert_eq!(StreamKind::detect("https://x/y.m3u8?token=1"), StreamKind::Hls);
        assert_eq!(StreamKind::detect("https://x/y.mpd"), StreamKind::Dash);
        assert_eq!(StreamKind::detect("https://x/y.mp4"), StreamKind::Mp4);
        assert_eq!(StreamKind::detect("https://x/embed/abc"), StreamKind::Embed);
        assert_eq!(StreamKind::detect("https://x/watch.html"), StreamKind::Embed);
        assert_eq!(StreamKind::detect("https://x/live/stream"), StreamKind::Unknown);
    }

    #[test]
    fn header_profiles_resolve_and_clear() {
        let b = HeaderProfile::Browser { referer: None }
            .resolve("https://cdn.example.com/a/b.m3u8");
        assert_eq!(b.referer, "https://cdn.example.com");
        assert_eq!(b.origin, "https://cdn.example.com");
        assert!(b.user_agent.contains("Chrome"));
        let n = HeaderProfile::NoReferer.resolve("https://cdn.example.com/a.m3u8");
        assert_eq!(n.referer, "");
        assert_eq!(n.origin, "");
        let d = HeaderProfile::Default.resolve("https://cdn.example.com/a.m3u8");
        assert_eq!(d.user_agent, MPV_UA);
        assert_eq!(d.referer, "");
    }

    #[test]
    fn clearkey_hex_and_base64url() {
        let k = ClearKey::parse(
            "00112233445566778899aabbccddeeff:ffeeddccbbaa99887766554433221100",
        )
        .unwrap();
        assert_eq!(k.kid_hex, "00112233445566778899aabbccddeeff");
        // Same bytes, base64url (JWK) form.
        let k2 = ClearKey::parse("ABEiM0RVZneImaq7zN3u_w:_-7dzLuqmYh3ZlVEMyIRAA").unwrap();
        assert_eq!(k2, k);
        let bare = ClearKey::parse("ffeeddccbbaa99887766554433221100").unwrap();
        assert_eq!(bare.kid_hex, "");
        assert!(ClearKey::parse("not-a-key").is_err());
    }

    #[test]
    fn json_round_trip_and_reply_parsing() {
        assert_eq!(json_string("a\"b\\c\n"), r#""a\"b\\c\n""#);
        let reply = r#"{"data":12.5,"request_id":7,"error":"success"}"#;
        assert_eq!(reply_request_id(reply), Some(7));
        assert_eq!(reply_error(reply).as_deref(), Some("success"));
        assert_eq!(reply_data(reply).as_deref(), Some("12.5"));
        let ev = parse_event(r#"{"event":"end-file","reason":"error"}"#).unwrap();
        assert_eq!(ev.name, "end-file");
        assert_eq!(
            parse_string_data(r#""Aayush \"TV\"""#).as_deref(),
            Some("Aayush \"TV\"")
        );
    }

    #[test]
    fn browser_fallback_rejects_unsafe() {
        assert!(open_in_browser("file:///etc/passwd").is_err());
        assert!(open_in_browser("https://x/\";calc").is_err());
        assert!(open_in_browser("javascript:alert(1)").is_err());
    }

    #[test]
    fn api_headers_map_exactly() {
        // Empty = defaults, no Referer (serials).
        let d = header_profile(&[]).resolve("https://cdn.example.com/ep.mp4");
        assert_eq!(d.referer, "");
        assert_eq!(d.user_agent, MPV_UA);
        // UA-only (most API stream servers): UA applied, no Referer invented.
        let ua_only = vec![("User-Agent".to_string(), "TestUA/1.0".to_string())];
        let r = header_profile(&ua_only).resolve("https://cdn.example.com/a.m3u8");
        assert_eq!(r.user_agent, "TestUA/1.0");
        assert_eq!(r.referer, "");
        assert_eq!(r.origin, "");
        // Explicit Referer/Origin/extras pass through (case-insensitive).
        let full = vec![
            ("user-agent".to_string(), "UA".to_string()),
            ("Referer".to_string(), "https://example.com/".to_string()),
            ("Origin".to_string(), "https://example.com".to_string()),
            ("X-Token".to_string(), "abc".to_string()),
        ];
        let r = header_profile(&full).resolve("https://cdn.example.com/a.m3u8");
        assert_eq!(r.referer, "https://example.com/");
        assert_eq!(r.origin, "https://example.com");
        assert_eq!(r.extra, vec![("X-Token".to_string(), "abc".to_string())]);
    }

    #[test]
    fn api_server_option_maps_kind_and_clearkey() {
        let mut opt = ServerOption::new("Server 1", "https://x/embed/abc", ServerKind::Stream);
        // API says Stream: URL sniffing must not demote it to browser.
        assert_eq!(engine_server(&opt).unwrap().kind, StreamKind::Unknown);
        opt.url = "https://x/live.mpd".to_string();
        opt.clear_key = Some(
            "00112233445566778899aabbccddeeff:ffeeddccbbaa99887766554433221100".to_string(),
        );
        let e = engine_server(&opt).unwrap();
        assert_eq!(e.kind, StreamKind::Dash);
        assert_eq!(e.clearkey.len(), 1);
        opt.clear_key = Some("junk".to_string());
        assert!(engine_server(&opt).is_err());
    }

    #[test]
    fn fmt_time_shapes() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(65.0), "1:05");
        assert_eq!(fmt_time(3661.0), "1:01:01");
        assert_eq!(fmt_time(f64::NAN), "0:00");
    }
}
