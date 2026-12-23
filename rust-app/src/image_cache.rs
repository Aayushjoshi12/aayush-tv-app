//! Async poster/logo cache.
//!
//! `texture()` never blocks: on a miss it spawns a tokio task that fetches
//! (reqwest) and decodes (`image` crate) the picture, then sends raw RGBA
//! back over a channel. `poll()` (once per frame, UI thread) uploads
//! finished images as egui textures. LRU-capped so long browsing sessions
//! don't grow GPU memory without bound.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};

const MAX_TEXTURES: usize = 400;
const MAX_DIMENSION: u32 = 512; // posters don't need to be bigger than this

struct Decoded {
    url: String,
    size: [usize; 2],
    rgba: Vec<u8>,
}

pub struct ImageCache {
    runtime: tokio::runtime::Handle,
    client: reqwest::Client,
    textures: HashMap<String, egui::TextureHandle>,
    order: VecDeque<String>, // LRU order, oldest at front
    pending: HashSet<String>,
    failed: HashSet<String>,
    tx: Sender<Option<Decoded>>, // None payload = fetch/decode failed (url in `failed_tx`)
    rx: Receiver<Option<Decoded>>,
    failed_tx: Sender<String>,
    failed_rx: Receiver<String>,
}

impl ImageCache {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        let (tx, rx) = channel();
        let (failed_tx, failed_rx) = channel();
        Self {
            runtime,
            client: reqwest::Client::builder()
                .user_agent("AayushTV/3.0 (Windows)")
                .build()
                .unwrap_or_default(),
            textures: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            tx,
            rx,
            failed_tx,
            failed_rx,
        }
    }

    /// Drain finished downloads and upload them as textures. Call per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            if let Some(decoded) = msg {
                self.pending.remove(&decoded.url);
                let image = egui::ColorImage::from_rgba_unmultiplied(decoded.size, &decoded.rgba);
                let handle = ctx.load_texture(
                    format!("img:{}", decoded.url),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.order.push_back(decoded.url.clone());
                self.textures.insert(decoded.url, handle);
                while self.textures.len() > MAX_TEXTURES {
                    if let Some(old) = self.order.pop_front() {
                        self.textures.remove(&old);
                    } else {
                        break;
                    }
                }
                ctx.request_repaint();
            }
        }
        while let Ok(url) = self.failed_rx.try_recv() {
            self.pending.remove(&url);
            self.failed.insert(url);
        }
    }

    /// Returns the texture if ready; otherwise kicks off a background fetch
    /// (once) and returns `None` so the caller draws a placeholder.
    pub fn texture(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if let Some(handle) = self.textures.get(url) {
            // Touch LRU position (cheap enough at poster-grid scale).
            if let Some(pos) = self.order.iter().position(|u| u == url) {
                self.order.remove(pos);
                self.order.push_back(url.to_owned());
            }
            return Some(handle.clone());
        }
        if self.pending.contains(url) || self.failed.contains(url) {
            return None;
        }
        self.pending.insert(url.to_owned());
        let url_owned = url.to_owned();
        let client = self.client.clone();
        let tx = self.tx.clone();
        let failed_tx = self.failed_tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn(async move {
            match fetch_and_decode(&client, &url_owned).await {
                Some(decoded) => {
                    let _ = tx.send(Some(decoded));
                }
                None => {
                    let _ = failed_tx.send(url_owned);
                }
            }
            ctx.request_repaint();
        });
        None
    }
}

async fn fetch_and_decode(client: &reqwest::Client, url: &str) -> Option<Decoded> {
    let bytes = client
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    // Decoding is CPU work; keep it off the async worker threads.
    let url_owned = url.to_owned();
    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&bytes).ok()?;
        let img = if img.width() > MAX_DIMENSION || img.height() > MAX_DIMENSION {
            img.thumbnail(MAX_DIMENSION, MAX_DIMENSION)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        Some(Decoded { url: url_owned, size, rgba: rgba.into_raw() })
    })
    .await
    .ok()
    .flatten()
}
