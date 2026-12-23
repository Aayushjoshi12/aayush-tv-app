//! App state, navigation and section views.
//!
//! Data flow: opening a section / refreshing / search-settling spawns a
//! tokio task calling `ApiClient::fetch_section`; results come back over a
//! channel and are applied in `poll_events` (stale generations dropped).
//! Sections start in a loading state — no sample/seed items, so nothing
//! fake is ever shown as if it were real content.

use crate::api::ApiClient;
use crate::image_cache::ImageCache;
use crate::models::{Detail, MediaItem, Section};
use crate::player::Player;
use crate::theme;
use crate::widgets;
use egui::{Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

enum LoadState {
    Loading,
    Ready(Vec<MediaItem>),
    Error(String),
}

enum AppEvent {
    SectionLoaded {
        generation: u64,
        section: Section,
        /// Query this result answers; `visible_items` must not re-filter
        /// API hits for the exact query they were fetched with.
        query: String,
        result: Result<Vec<MediaItem>, String>,
    },
    DetailLoaded { result: Result<Detail, String> },
}

pub struct AayushTvApp {
    runtime: tokio::runtime::Runtime,
    api: Arc<ApiClient>,
    cache: ImageCache,
    player: Player,

    section: Section,
    search: HashMap<Section, String>,
    items: HashMap<Section, LoadState>,
    /// Query each section's current items were fetched with.
    items_query: HashMap<Section, String>,
    generation: u64,
    search_changed_at: Option<Instant>,
    detail: Option<Detail>,
    detail_loading: bool,
    status: Option<String>,

    // Settings (persisted later; in-memory for now)
    quality: String,
    autoplay_next: bool,
    download_dir: String,

    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
}

impl AayushTvApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let cache = ImageCache::new(runtime.handle().clone());
        let (tx, rx) = channel();
        let mut items = HashMap::new();
        for section in Section::all() {
            if section.is_browsable() {
                items.insert(*section, LoadState::Loading);
            }
        }
        let mut app = Self {
            runtime,
            api: Arc::new(ApiClient::new()),
            cache,
            player: Player::new(),
            section: Section::Home,
            search: HashMap::new(),
            items,
            items_query: HashMap::new(),
            generation: 0,
            search_changed_at: None,
            detail: None,
            detail_loading: false,
            status: None,
            quality: "Auto".to_owned(),
            autoplay_next: true,
            download_dir: String::new(),
            tx,
            rx,
        };
        app.fetch_current();
        app
    }

    fn query(&self) -> String {
        self.search.get(&self.section).cloned().unwrap_or_default()
    }

    fn fetch_current(&mut self) {
        if !self.section.is_browsable() {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        let section = self.section;
        let query = self.query();
        if !matches!(self.items.get(&section), Some(LoadState::Ready(_))) {
            self.items.insert(section, LoadState::Loading);
        }
        let api = self.api.clone();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = api
                .fetch_section(section, &query)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SectionLoaded { generation, section, query, result });
        });
    }

    fn open_detail(&mut self, item: MediaItem) {
        self.detail_loading = true;
        // Show what we already know instantly; servers/episodes fill in.
        self.detail = Some(Detail {
            item: item.clone(),
            overview: String::new(),
            meta: Vec::new(),
            servers: Vec::new(),
            episodes: Vec::new(),
        });
        let api = self.api.clone();
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = api.fetch_detail(&item).await.map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::DetailLoaded { result });
        });
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                AppEvent::SectionLoaded { generation, section, query, result } => {
                    if generation != self.generation {
                        continue; // stale: a newer fetch superseded this one
                    }
                    match result {
                        Ok(list) => {
                            // Empty is a real answer too (no matches /
                            // nothing live): show the empty state.
                            self.items_query.insert(section, query);
                            self.items.insert(section, LoadState::Ready(list));
                        }
                        Err(e) => {
                            if !matches!(self.items.get(&section), Some(LoadState::Ready(_))) {
                                self.items.insert(section, LoadState::Error(e));
                            } else {
                                self.status = Some(format!("Refresh failed: {e}"));
                            }
                        }
                    }
                }
                AppEvent::DetailLoaded { result } => {
                    self.detail_loading = false;
                    match result {
                        Ok(detail) => self.detail = Some(detail),
                        Err(e) => self.status = Some(format!("Could not load details: {e}")),
                    }
                }
            }
            ctx.request_repaint();
        }
        // Debounced search: fetch 350 ms after the last keystroke.
        if let Some(at) = self.search_changed_at {
            if at.elapsed() >= Duration::from_millis(350) {
                self.search_changed_at = None;
                self.fetch_current();
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("sidebar")
            .exact_width(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::default()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(egui::Margin { left: 16.0, right: 16.0, top: 20.0, bottom: 16.0 }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                    ui.painter().rect_filled(rect, Rounding::same(10.0), theme::ACCENT);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "▶",
                        FontId::proportional(18.0),
                        Color32::WHITE,
                    );
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Aayush TV").size(20.0).strong().color(theme::TEXT));
                        ui.label(RichText::new("Watch everything").size(12.0).color(theme::MUTED));
                    });
                });
                ui.add_space(22.0);
                for section in Section::all() {
                    if *section == Section::Downloads {
                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(6.0);
                    }
                    let selected = self.section == *section && self.detail.is_none();
                    if widgets::nav_item(ui, section.icon(), section.title(), selected) {
                        self.section = *section;
                        self.detail = None;
                        self.status = None;
                        self.fetch_current();
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new("v3.0.0 · Rust").size(11.5).color(theme::MUTED));
                    if let Some(title) = self.player.now_playing() {
                        ui.label(
                            RichText::new(format!("▶ {}", widgets::truncate(title, 26)))
                                .size(12.5)
                                .color(theme::ACCENT_BRIGHT),
                        );
                    }
                });
            });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::section_header(ui, self.section.title(), section_subtitle(self.section));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.section.is_browsable() {
                    if ui
                        .add_sized(Vec2::new(42.0, 38.0), egui::Button::new("⟳"))
                        .on_hover_text("Refresh")
                        .clicked()
                    {
                        self.fetch_current();
                    }
                    let hint = format!("Search {}…", self.section.title().to_lowercase());
                    let entry = self.search.entry(self.section).or_default();
                    if widgets::search_bar(ui, entry, &hint) {
                        self.search_changed_at = Some(Instant::now());
                    }
                }
            });
        });
        if let Some(status) = &self.status {
            ui.add_space(6.0);
            ui.label(RichText::new(status).size(13.5).color(theme::ACCENT_BRIGHT));
        }
        ui.add_space(14.0);
    }

    fn section_view(&mut self, ui: &mut egui::Ui) {
        self.top_bar(ui);
        match self.section {
            Section::Downloads => {
                widgets::empty_state(ui, "No downloads yet", "Downloaded movies and episodes will appear here.");
            }
            Section::Settings => self.settings_view(ui),
            Section::Home => self.home_view(ui),
            Section::Scoreboard => self.scoreboard_view(ui),
            _ => self.grid_view(ui),
        }
    }

    /// Items for the current section.
    ///
    /// The API already applies the search query server-side (fuzzy movie
    /// search, channel categories, serial channel names, Latent groups
    /// like "season2", scoreboard team search...), so results fetched
    /// for the *current* query are shown exactly as returned — locally
    /// re-filtering them by title/subtitle substring used to hide valid
    /// API hits whose title doesn't contain the query text.
    ///
    /// Local filtering only narrows the *previous* result list while a
    /// newer query is still debouncing/fetching (instant feedback).
    fn visible_items(&self) -> Vec<MediaItem> {
        let query = self.query();
        let fetched_for = self.items_query.get(&self.section);
        match self.items.get(&self.section) {
            Some(LoadState::Ready(list)) => {
                if fetched_for.map(String::as_str) == Some(query.as_str())
                    || query.trim().is_empty()
                {
                    list.clone()
                } else {
                    let q = query.trim().to_lowercase();
                    list.iter()
                        .filter(|item| {
                            item.title.to_lowercase().contains(&q)
                                || item.subtitle.to_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect()
                }
            }
            _ => Vec::new(),
        }
    }

    fn state_placeholder(&self, ui: &mut egui::Ui) -> bool {
        match self.items.get(&self.section) {
            Some(LoadState::Loading) | None => {
                widgets::loading_state(ui, &format!("Loading {}…", self.section.title()));
                true
            }
            Some(LoadState::Error(e)) => {
                widgets::empty_state(ui, "Something went wrong", e);
                true
            }
            Some(LoadState::Ready(list)) if list.is_empty() => {
                widgets::empty_state(ui, "Nothing here yet", "Try Refresh, or check back soon.");
                true
            }
            _ => false,
        }
    }

    fn home_view(&mut self, ui: &mut egui::Ui) {
        if self.state_placeholder(ui) {
            return;
        }
        let items = self.visible_items();
        if items.is_empty() {
            widgets::empty_state(ui, "No matches", "Try a different search.");
            return;
        }
        let mut clicked: Option<MediaItem> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Hero: first (featured) item.
            let hero = &items[0];
            let width = ui.available_width();
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(width, 300.0), Sense::click());
            widgets::poster(ui, &mut self.cache, hero, rect);
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, Rounding::same(theme::RADIUS), Color32::from_black_alpha(110));
            painter.text(
                Pos2::new(rect.left() + 28.0, rect.bottom() - 92.0),
                egui::Align2::LEFT_BOTTOM,
                widgets::truncate(&hero.title, 48),
                FontId::proportional(36.0),
                Color32::WHITE,
            );
            if !hero.subtitle.is_empty() {
                painter.text(
                    Pos2::new(rect.left() + 28.0, rect.bottom() - 58.0),
                    egui::Align2::LEFT_BOTTOM,
                    widgets::truncate(&hero.subtitle, 80),
                    FontId::proportional(15.0),
                    Color32::from_white_alpha(210),
                );
            }
            let play_rect = Rect::from_min_size(
                Pos2::new(rect.left() + 28.0, rect.bottom() - 48.0),
                Vec2::new(150.0, 42.0),
            );
            painter.rect_filled(play_rect, Rounding::same(10.0), theme::ACCENT);
            painter.text(
                play_rect.center(),
                egui::Align2::CENTER_CENTER,
                "▶  Watch now",
                FontId::proportional(15.0),
                Color32::WHITE,
            );
            if response.clicked() {
                clicked = Some(hero.clone());
            }
            ui.add_space(20.0);
            ui.label(RichText::new("Trending now").size(20.0).strong().color(theme::TEXT));
            ui.add_space(8.0);
            egui::ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for item in items.iter().skip(1).take(24) {
                        if widgets::poster_card(ui, &mut self.cache, item) {
                            clicked = Some(item.clone());
                        }
                    }
                });
            });
        });
        if let Some(item) = clicked {
            self.open_detail(item);
        }
    }

    /// Virtualized poster grid: only visible rows are laid out/drawn
    /// (`show_rows`), so 1,000+ channel/movie lists stay smooth.
    fn grid_view(&mut self, ui: &mut egui::Ui) {
        if self.state_placeholder(ui) {
            return;
        }
        let items = self.visible_items();
        if items.is_empty() {
            widgets::empty_state(ui, "No matches", "Try a different search.");
            return;
        }
        let gap = 14.0;
        let cols = (((ui.available_width() + gap) / (theme::CARD_WIDTH + gap)).floor() as usize).max(1);
        let rows = items.len().div_ceil(cols);
        let mut clicked: Option<MediaItem> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(
            ui,
            theme::CARD_HEIGHT + gap,
            rows,
            |ui, row_range| {
                for row in row_range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for item in items.iter().skip(row * cols).take(cols) {
                            if widgets::poster_card(ui, &mut self.cache, item) {
                                clicked = Some(item.clone());
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            },
        );
        if let Some(item) = clicked {
            self.open_detail(item);
        }
    }

    fn scoreboard_view(&mut self, ui: &mut egui::Ui) {
        if self.state_placeholder(ui) {
            return;
        }
        let items = self.visible_items();
        if items.is_empty() {
            widgets::empty_state(ui, "No matches right now", "Live scores will appear here.");
            return;
        }
        let mut clicked: Option<MediaItem> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(
            ui,
            92.0,
            items.len(),
            |ui, row_range| {
                for idx in row_range {
                    let item = &items[idx];
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 80.0),
                        Sense::click(),
                    );
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(
                        rect,
                        Rounding::same(theme::RADIUS),
                        if response.hovered() { theme::CARD_HOVER } else { theme::CARD },
                    );
                    painter.rect_stroke(rect, Rounding::same(theme::RADIUS), Stroke::new(1.0_f32, theme::BORDER));
                    painter.text(
                        Pos2::new(rect.left() + 20.0, rect.top() + 16.0),
                        egui::Align2::LEFT_TOP,
                        widgets::truncate(&item.title, 64),
                        FontId::proportional(17.0),
                        theme::TEXT,
                    );
                    painter.text(
                        Pos2::new(rect.left() + 20.0, rect.top() + 44.0),
                        egui::Align2::LEFT_TOP,
                        widgets::truncate(&item.subtitle, 90),
                        FontId::proportional(14.0),
                        theme::MUTED,
                    );
                    if let Some(badge) = &item.badge {
                        widgets::badge_pill(ui, Pos2::new(rect.right() - 110.0, rect.top() + 16.0), badge);
                    }
                    if response.clicked() {
                        clicked = Some(item.clone());
                    }
                    ui.add_space(12.0);
                }
            },
        );
        if let Some(item) = clicked {
            self.open_detail(item);
        }
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        egui::Frame::default()
            .fill(theme::SURFACE)
            .rounding(Rounding::same(theme::RADIUS))
            .inner_margin(22.0)
            .show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.label(RichText::new("Playback").size(18.0).strong().color(theme::TEXT));
                ui.add_space(10.0);
                egui::ComboBox::from_label("Preferred quality")
                    .selected_text(self.quality.clone())
                    .show_ui(ui, |ui| {
                        for q in ["Auto", "1080p", "720p", "480p", "360p"] {
                            ui.selectable_value(&mut self.quality, q.to_owned(), q);
                        }
                    });
                ui.add_space(8.0);
                ui.checkbox(&mut self.autoplay_next, "Autoplay next episode / part");
                ui.add_space(20.0);
                ui.label(RichText::new("Downloads").size(18.0).strong().color(theme::TEXT));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Folder").color(theme::MUTED));
                    ui.add_sized(
                        Vec2::new(360.0, 36.0),
                        egui::TextEdit::singleline(&mut self.download_dir)
                            .hint_text("Default Downloads folder"),
                    );
                });
                ui.add_space(20.0);
                ui.label(RichText::new("About").size(18.0).strong().color(theme::TEXT));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Aayush TV v3.0.0 — native Rust app. Live streams, scoreboard, movies, TV serials, channels and India's Got Latent in one place.")
                        .color(theme::MUTED),
                );
            });
    }

    fn detail_view(&mut self, ui: &mut egui::Ui) {
        // Take the detail out so we can also borrow cache/player mutably.
        let Some(detail) = self.detail.take() else { return };
        let mut back = false;
        let mut play: Option<(String, crate::models::ServerOption)> = None;

        if ui
            .add_sized(Vec2::new(96.0, 38.0), egui::Button::new("←  Back"))
            .clicked()
        {
            back = true;
        }
        ui.add_space(14.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(220.0, 330.0), Sense::hover());
                widgets::poster(ui, &mut self.cache, &detail.item, rect);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 20.0).max(280.0));
                    if let Some(badge) = &detail.item.badge {
                        ui.label(RichText::new(badge).size(13.0).strong().color(theme::ACCENT_BRIGHT));
                    }
                    ui.label(RichText::new(&detail.item.title).size(32.0).strong().color(theme::TEXT));
                    let mut meta_line = String::new();
                    if let Some(year) = &detail.item.year {
                        meta_line.push_str(year);
                    }
                    if let Some(rating) = detail.item.rating {
                        if rating > 0.0 {
                            if !meta_line.is_empty() { meta_line.push_str("   "); }
                            meta_line.push_str(&format!("★ {rating:.1}"));
                        }
                    }
                    if !detail.item.subtitle.is_empty() {
                        if !meta_line.is_empty() { meta_line.push_str("   "); }
                        meta_line.push_str(&detail.item.subtitle);
                    }
                    if !meta_line.is_empty() {
                        ui.label(RichText::new(meta_line).size(14.5).color(theme::MUTED));
                    }
                    ui.add_space(10.0);
                    if self.detail_loading {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().color(theme::ACCENT_BRIGHT));
                            ui.label(RichText::new("Loading servers…").color(theme::MUTED));
                        });
                    } else if detail.servers.is_empty() && detail.episodes.is_empty() {
                        ui.label(RichText::new("No servers available for this title yet.").color(theme::MUTED));
                    } else if !detail.servers.is_empty() {
                        ui.label(RichText::new("Watch").size(17.0).strong().color(theme::TEXT));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (i, server) in detail.servers.iter().enumerate() {
                                if widgets::server_button(ui, server, i == 0) {
                                    play = Some((detail.item.title.clone(), server.clone()));
                                }
                            }
                        });
                    }
                    if !detail.overview.is_empty() {
                        ui.add_space(16.0);
                        ui.label(RichText::new(&detail.overview).size(15.0).color(theme::TEXT));
                    }
                    for (label, value) in &detail.meta {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{label}:")).size(14.0).color(theme::MUTED));
                            ui.label(RichText::new(value).size(14.0).color(theme::TEXT));
                        });
                    }
                });
            });

            if !detail.episodes.is_empty() {
                ui.add_space(26.0);
                ui.label(
                    RichText::new(format!("Episodes ({})", detail.episodes.len()))
                        .size(20.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add_space(10.0);
                for episode in &detail.episodes {
                    egui::Frame::default()
                        .fill(theme::CARD)
                        .rounding(Rounding::same(theme::RADIUS))
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&episode.title).size(15.5).strong().color(theme::TEXT));
                                    if !episode.subtitle.is_empty() {
                                        ui.label(RichText::new(&episode.subtitle).size(13.0).color(theme::MUTED));
                                    }
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    for (i, server) in episode.servers.iter().enumerate().rev() {
                                        if widgets::server_button(ui, server, i == 0) {
                                            play = Some((
                                                format!("{} — {}", detail.item.title, episode.title),
                                                server.clone(),
                                            ));
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(8.0);
                }
            }
        });

        if let Some((title, server)) = play {
            self.player.play(&title, &server);
            self.status = None;
        }
        if !back {
            self.detail = Some(detail);
        }
    }
}

impl eframe::App for AayushTvApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.cache.poll(ctx);
        self.poll_events(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.player.is_playing() || self.player.has_notice() {
                self.player.stop();
            } else {
                self.detail = None;
            }
        }
        self.sidebar(ctx);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin { left: 26.0, right: 26.0, top: 22.0, bottom: 18.0 }),
            )
            .show(ctx, |ui| {
                if self.player.is_playing() || self.player.has_notice() {
                    self.player.ui(ui);
                }
                if self.detail.is_some() {
                    self.detail_view(ui);
                } else {
                    self.section_view(ui);
                }
            });
    }
}

fn section_subtitle(section: Section) -> &'static str {
    match section {
        Section::Home => "Featured and trending across Aayush TV",
        Section::LiveStreams => "Live matches and events, right now",
        Section::Scoreboard => "Live scores, updated as they happen",
        Section::Movies => "Search and watch movies in HD",
        Section::TvSerials => "Latest episodes, updated daily",
        Section::Channels => "Live TV channels — online first",
        Section::Latent => "Bonus and specials first, then seasons",
        Section::Downloads => "Saved for offline watching",
        Section::Settings => "Playback, downloads and about",
    }
}
