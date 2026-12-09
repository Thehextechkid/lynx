#![windows_subsystem = "windows"]

//! Lynx — a lightweight native Windows client for a local Plex server.
//!
//! Phase 1 scope: connect, drill down libraries (show → season → episode,
//! artist → album → track), continue-watching rows, sorting, details, search,
//! and playback hand-off to an external player.

mod auth;
mod player;
mod plex;
mod stats;
mod theme;

use eframe::egui;
use player::{Player, Quality};
use plex::{Client, Info, Item, NowPlaying, Pref, Section, SORTS};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};

const DEFAULT_BASE: &str = "http://127.0.0.1:32400";
const POSTER_W: f32 = 168.0;
const POSTER_H: f32 = 252.0;
const GAP: f32 = 14.0;
const MAX_POSTER_TEX: usize = 120;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1320.0, 840.0])
        .with_min_inner_size([960.0, 620.0])
        .with_title("Lynx");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    // Glow (OpenGL) avoids the wgpu/DX12 present thread that was busy-waiting a
    // full CPU core even while the UI was idle on this machine.
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Lynx",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// Window/taskbar icon, decoded from the generated PNG.
fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/lynx-256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(egui::IconData {
        rgba: img.as_raw().clone(),
        width: img.width(),
        height: img.height(),
    })
}

fn open_url(url: &str) {
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

// ------------------------------------------------------------------ messaging

enum Msg {
    Connected(Result<(Info, Vec<Section>), String>),
    PinReady(Result<auth::Pin, String>),
    SignInDone(Result<(String, String), String>),
    AutoPlay(Result<Option<Item>, String>),
    PlayReady(Result<(Item, String), String>),
    Items {
        key: String,
        req: u64,
        res: Result<Vec<Item>, String>,
    },
    Deck {
        section: String,
        res: Result<Vec<Item>, String>,
    },
    Search(Result<Vec<Item>, String>),
    Detail {
        key: String,
        res: Result<Option<Item>, String>,
    },
    Poster {
        thumb: String,
        res: Result<plex::ImageData, String>,
    },
    Sessions(Result<Vec<NowPlaying>, String>),
    Recent(Result<Vec<Item>, String>),
    Command {
        label: String,
        res: Result<(), String>,
    },
    Prefs(Result<Vec<Pref>, String>),
    AdminFx {
        msg: String,
        ok: bool,
        reload_prefs: bool,
    },
    PlaylistCache(Result<Vec<Item>, String>),
    CollectionCache {
        section: String,
        res: Result<Vec<Item>, String>,
    },
    Done {
        msg: String,
        ok: bool,
        reload: bool,
        pop: bool,
    },
}

fn spawn<T, F, W>(ctx: &egui::Context, tx: &Sender<Msg>, work: F, wrap: W)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    W: FnOnce(T) -> Msg + Send + 'static,
{
    let tx = tx.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(wrap(work()));
        ctx.request_repaint();
    });
}

// ------------------------------------------------------------- navigation model

#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameKind {
    Section,
    Show,
    Season,
    Artist,
    Album,
    PhotoAlbum,
    Collection,
    PlaylistList,
    Playlist,
    CollectionList,
}

impl FrameKind {
    fn from_type(t: &str) -> Option<Self> {
        match t {
            "show" => Some(Self::Show),
            "season" => Some(Self::Season),
            "artist" => Some(Self::Artist),
            "album" => Some(Self::Album),
            "photoalbum" => Some(Self::PhotoAlbum),
            "collection" => Some(Self::Collection),
            "playlist" => Some(Self::Playlist),
            _ => None,
        }
    }

    fn drillable(t: &str) -> bool {
        Self::from_type(t).is_some()
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Section => "library",
            Self::Show => "seasons",
            Self::Season => "episodes",
            Self::Artist => "albums",
            Self::Album => "tracks",
            Self::PhotoAlbum => "photos",
            Self::Collection => "items",
            Self::PlaylistList => "playlists",
            Self::Playlist => "items",
            Self::CollectionList => "collections",
        }
    }
}

struct Frame {
    title: String,
    key: String,
    kind: FrameKind,
    items: Vec<Item>,
    loading: bool,
    req: u64,
    sort: usize,
    deck: Vec<Item>,
}

// --------------------------------------------------------------------- state

enum Status {
    Disconnected,
    Connecting,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Browse,
    Dashboard,
    Admin,
    Player,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayerMenu {
    Audio,
    Subs,
    Quality,
}

struct EditForm {
    key: String,
    /// (Plex parameter name, original value, current value)
    fields: Vec<(String, String, String)>,
}

impl EditForm {
    fn from_item(item: &Item) -> Self {
        let mut fields: Vec<(String, String, String)> = Vec::new();
        {
            let mut push = |param: &str, value: Option<String>| {
                let v = value.unwrap_or_default();
                fields.push((param.to_string(), v.clone(), v));
            };
            push("title", item.title.clone());
            push("titleSort", item.title_sort.clone());
            push("summary", item.summary.clone());
            push("year", item.year.map(|y| y.to_string()));
            push("contentRating", item.content_rating.clone());
            push("studio", item.studio.clone());
        }
        Self {
            key: item.rating_key.clone().unwrap_or_default(),
            fields,
        }
    }
}

struct PendingDelete {
    playlist: bool,
    id: String,
    title: String,
}

#[derive(Clone)]
enum SignInState {
    Idle,
    RequestingPin,
    Waiting { code: String, url: String },
    Error(String),
}

#[derive(Default, Serialize, Deserialize)]
struct Config {
    client_id: String,
    token: Option<String>,
    base: Option<String>,
    #[serde(default)]
    signed_out: bool,
}

fn config_dir() -> std::path::PathBuf {
    std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("Lynx")
}

fn config_path() -> std::path::PathBuf {
    config_dir().join("config.json")
}

fn load_config() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_config(config: &Config) {
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(text) = serde_json::to_string_pretty(config) {
        let _ = std::fs::write(config_path(), text);
    }
}

struct App {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,

    base: String,
    token: String,
    config: Config,
    signin: SignInState,
    status: Status,
    info: Option<Info>,

    sections: Vec<Section>,
    screen: Screen,
    sessions: Vec<NowPlaying>,
    sessions_loading: bool,
    sessions_at: f64,
    recent: Vec<Item>,
    recent_loading: bool,
    recent_fetched: bool,
    auto_refresh: bool,
    dash_err: Option<String>,
    prefs: Vec<Pref>,
    prefs_edits: HashMap<String, String>,
    prefs_loading: bool,
    prefs_loaded: bool,
    prefs_filter: String,
    prefs_advanced: bool,
    prefs_err: Option<String>,
    pending_trash: Option<(String, String)>,
    edit_form: Option<EditForm>,
    new_playlist: Option<(Item, String)>,
    new_collection: Option<(String, u8, String)>,
    pending_delete: Option<PendingDelete>,
    playlists_cache: Vec<Item>,
    playlists_loaded: bool,
    playlists_loading: bool,
    playlists_failed_at: f64,
    collections_cache: HashMap<String, Vec<Item>>,
    collections_loading: HashSet<String>,
    collections_failed_at: HashMap<String, f64>,
    player: Player,
    playing_item: Option<Item>,
    playing_part: String,
    playing_rk: String,
    quality: Quality,
    autoplay: Option<String>,
    player_menu: Option<PlayerMenu>,
    deck_collapsed: bool,
    deck_hidden: bool,
    stats_history: stats::History,
    stats_monitor: stats::Monitor,
    stats_last: f64,
    seeking: bool,
    seek_preview: f64,
    grid_cols: usize,
    grid_window: egui::Vec2,
    grid_stable: u32,
    grid_changed_at: f64,
    nav: Vec<Frame>,
    req_seq: u64,

    posters: HashMap<String, egui::TextureHandle>,
    poster_inflight: HashSet<String>,
    poster_failed: HashSet<String>,
    poster_order: VecDeque<String>,

    detail: Option<Item>,
    detail_loading: bool,
    selected_key: Option<String>,

    search: String,
    search_results: Option<Vec<Item>>,
    search_loading: bool,

    toast: Option<(String, f64)>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);

        let (tx, rx) = channel();
        let mut config = load_config();
        if config.client_id.trim().is_empty() {
            config.client_id = auth::new_client_id();
            save_config(&config);
        }
        let token = if config.signed_out {
            String::new()
        } else {
            config
                .token
                .clone()
                .or_else(detect_local_token)
                .unwrap_or_default()
        };
        let base = if config.signed_out {
            DEFAULT_BASE.to_string()
        } else {
            config
                .base
                .clone()
                .unwrap_or_else(|| DEFAULT_BASE.to_string())
        };
        let autoplay = std::env::var("LYNX_AUTOPLAY")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        let mut app = Self {
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            base,
            token,
            config,
            signin: SignInState::Idle,
            status: Status::Disconnected,
            info: None,
            sections: Vec::new(),
            screen: Screen::Browse,
            sessions: Vec::new(),
            sessions_loading: false,
            sessions_at: 0.0,
            recent: Vec::new(),
            recent_loading: false,
            recent_fetched: false,
            auto_refresh: true,
            dash_err: None,
            prefs: Vec::new(),
            prefs_edits: HashMap::new(),
            prefs_loading: false,
            prefs_loaded: false,
            prefs_filter: String::new(),
            prefs_advanced: false,
            prefs_err: None,
            pending_trash: None,
            edit_form: None,
            new_playlist: None,
            new_collection: None,
            pending_delete: None,
            playlists_cache: Vec::new(),
            playlists_loaded: false,
            playlists_loading: false,
            playlists_failed_at: 0.0,
            collections_cache: HashMap::new(),
            collections_loading: HashSet::new(),
            collections_failed_at: HashMap::new(),
            player: Player::new(),
            playing_item: None,
            playing_part: String::new(),
            playing_rk: String::new(),
            quality: Quality::Direct,
            autoplay,
            player_menu: None,
            deck_collapsed: false,
            deck_hidden: false,
            stats_history: stats::History::new(),
            stats_monitor: stats::Monitor::new(),
            stats_last: 0.0,
            seeking: false,
            seek_preview: 0.0,
            grid_cols: 0,
            grid_window: egui::Vec2::ZERO,
            grid_stable: 0,
            grid_changed_at: 0.0,
            nav: Vec::new(),
            req_seq: 0,
            posters: HashMap::new(),
            poster_inflight: HashSet::new(),
            poster_failed: HashSet::new(),
            poster_order: VecDeque::new(),
            detail: None,
            detail_loading: false,
            selected_key: None,
            search: String::new(),
            search_results: None,
            search_loading: false,
            toast: None,
        };

        if !app.token.is_empty() {
            app.connect();
        }
        app
    }

    fn client(&self) -> Client {
        Client::new(self.base.clone(), self.token.clone())
    }

    fn connect(&mut self) {
        if self.token.trim().is_empty() {
            self.status = Status::Failed("No token: paste a Plex token below.".into());
            return;
        }
        self.status = Status::Connecting;
        self.prefs.clear();
        self.prefs_edits.clear();
        self.prefs_loaded = false;
        self.prefs_err = None;
        self.playlists_loaded = false;
        self.playlists_cache.clear();
        self.playlists_failed_at = 0.0;
        self.collections_cache.clear();
        self.collections_failed_at.clear();
        self.recent.clear();
        self.recent_fetched = false;
        self.sessions.clear();
        self.sessions_at = 0.0;
        self.dash_err = None;
        let client = self.client();
        spawn(
            &self.ctx,
            &self.tx,
            move || {
                let info = client.identity()?;
                let sections = client.sections()?;
                Ok((info, sections))
            },
            Msg::Connected,
        );
    }

    fn start_signin(&mut self) {
        let client_id = self.config.client_id.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.signin = SignInState::RequestingPin;
        std::thread::spawn(move || {
            let pin = match auth::request_pin(&client_id) {
                Ok(pin) => pin,
                Err(e) => {
                    let _ = tx.send(Msg::PinReady(Err(e)));
                    ctx.request_repaint();
                    return;
                }
            };
            let _ = tx.send(Msg::PinReady(Ok(pin.clone())));
            ctx.request_repaint();

            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
            let token = loop {
                if std::time::Instant::now() >= deadline {
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
                match auth::poll_pin(&client_id, pin.id) {
                    Ok(Some(token)) => break Some(token),
                    Ok(None) => continue,
                    Err(e) => {
                        let _ = tx.send(Msg::SignInDone(Err(e)));
                        ctx.request_repaint();
                        return;
                    }
                }
            };
            let Some(token) = token else {
                let _ = tx.send(Msg::SignInDone(Err(
                    "Sign-in timed out — please try again.".to_string(),
                )));
                ctx.request_repaint();
                return;
            };
            let result = auth::resources(&token, &client_id).and_then(|servers| {
                auth::pick_server(&servers, &token).map(|(base, _name)| (token.clone(), base))
            });
            let _ = tx.send(Msg::SignInDone(result));
            ctx.request_repaint();
        });
    }

    fn sign_out(&mut self) {
        self.player.stop();
        self.player.hide();
        self.playing_item = None;
        self.token.clear();
        self.base = DEFAULT_BASE.to_string();
        self.config.token = None;
        self.config.base = None;
        self.config.signed_out = true;
        save_config(&self.config);
        self.info = None;
        self.sections.clear();
        self.nav.clear();
        self.detail = None;
        self.selected_key = None;
        self.screen = Screen::Browse;
        self.status = Status::Disconnected;
        self.signin = SignInState::Idle;
        self.deck_hidden = false;
        self.recent.clear();
        self.recent_fetched = false;
        self.sessions.clear();
        self.prefs.clear();
        self.prefs_loaded = false;
        self.playlists_cache.clear();
        self.playlists_loaded = false;
        self.collections_cache.clear();
        self.posters.clear();
        self.poster_order.clear();
        self.poster_failed.clear();
        self.search.clear();
        self.search_results = None;
    }

    // ------------------------------------------------------------- navigation

    fn select_section(&mut self, key: String, title: String) {
        self.screen = Screen::Browse;
        self.search.clear();
        self.search_results = None;
        self.deck_hidden = false;
        self.nav.clear();
        self.nav.push(Frame {
            title,
            key,
            kind: FrameKind::Section,
            items: Vec::new(),
            loading: true,
            req: 0,
            sort: 0,
            deck: Vec::new(),
        });
        self.detail = None;
        self.selected_key = None;
        self.reload_current();
    }

    fn select_playlists(&mut self) {
        self.screen = Screen::Browse;
        self.search.clear();
        self.search_results = None;
        self.nav.clear();
        self.nav.push(Frame {
            title: "Playlists".into(),
            key: "playlists".into(),
            kind: FrameKind::PlaylistList,
            items: Vec::new(),
            loading: true,
            req: 0,
            sort: 0,
            deck: Vec::new(),
        });
        self.detail = None;
        self.selected_key = None;
        self.reload_current();
    }

    fn open_collections(&mut self, section_key: String, title: String) {
        self.screen = Screen::Browse;
        self.search.clear();
        self.search_results = None;
        self.nav.push(Frame {
            title: format!("{title} · Collections"),
            key: section_key,
            kind: FrameKind::CollectionList,
            items: Vec::new(),
            loading: true,
            req: 0,
            sort: 0,
            deck: Vec::new(),
        });
        self.detail = None;
        self.selected_key = None;
        self.reload_current();
    }

    fn drill(&mut self, item: Item) {
        let from_search = self.search_results.is_some();
        let kind = item.kind.clone().unwrap_or_default();
        let Some(key) = item.rating_key.clone() else {
            return;
        };
        let Some(fkind) = FrameKind::from_type(&kind) else {
            self.open_detail(key);
            return;
        };

        if from_search {
            // A search hit may belong to another library: start a fresh stack.
            self.nav.clear();
        }
        self.search.clear();
        self.search_results = None;

        self.nav.push(Frame {
            title: item.display_title(),
            key: key.clone(),
            kind: fkind,
            items: Vec::new(),
            loading: true,
            req: 0,
            sort: 0,
            deck: Vec::new(),
        });
        self.reload_current();
        self.open_detail(key);
    }

    fn drill_synthetic(&mut self, key: String, kind: &str, title: Option<String>) {
        let item = Item {
            kind: Some(kind.to_string()),
            rating_key: Some(key),
            title,
            ..Item::default()
        };
        self.drill(item);
    }

    fn pop_to(&mut self, index: usize, force_reload: bool) {
        if index + 1 >= self.nav.len() {
            return;
        }
        self.nav.truncate(index + 1);
        self.detail = None;
        self.selected_key = None;
        let reload = force_reload
            || self
                .nav
                .last()
                .map(|f| f.items.is_empty())
                .unwrap_or(false);
        if reload {
            self.reload_current();
        }
    }

    fn reload_current(&mut self) {
        self.req_seq += 1;
        let seq = self.req_seq;
        let Some(frame) = self.nav.last_mut() else {
            return;
        };
        frame.req = seq;
        frame.loading = true;

        let key = frame.key.clone();
        let kind = frame.kind;
        let sort = frame.sort;

        let client = self.client();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();

        {
            let client = client.clone();
            let key = key.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let res = match kind {
                    FrameKind::Section => client.section_items(&key, sort),
                    FrameKind::PlaylistList => client.playlists(),
                    FrameKind::Playlist => client.playlist_items(&key),
                    FrameKind::CollectionList => client.section_collections(&key),
                    _ => client.children(&key),
                };
                let _ = tx.send(Msg::Items {
                    key,
                    req: seq,
                    res,
                });
                ctx.request_repaint();
            });
        }

        if kind == FrameKind::Section {
            let tx = self.tx.clone();
            let section = key;
            std::thread::spawn(move || {
                let res = client.on_deck(&section);
                let _ = tx.send(Msg::Deck { section, res });
                ctx.request_repaint();
            });
        }
    }

    fn click_item(&mut self, item: Item) {
        let kind = item.kind.clone().unwrap_or_default();
        if FrameKind::drillable(&kind) && self.search_results.is_none() {
            self.drill(item);
        } else if let Some(key) = item.rating_key.clone() {
            self.open_detail(key);
        }
    }

    // ----------------------------------------------------------------- details

    fn open_detail(&mut self, rating_key: String) {
        if self.selected_key.as_deref() == Some(rating_key.as_str()) {
            return;
        }
        self.selected_key = Some(rating_key.clone());
        self.detail = None;
        self.detail_loading = true;
        let client = self.client();
        let k = rating_key.clone();
        spawn(
            &self.ctx,
            &self.tx,
            move || client.item(&k),
            move |res| Msg::Detail {
                key: rating_key,
                res,
            },
        );
    }

    fn run_search(&mut self) {
        self.screen = Screen::Browse;
        let q = self.search.trim().to_string();
        if q.is_empty() {
            self.search_results = None;
            return;
        }
        self.search_loading = true;
        self.detail = None;
        self.selected_key = None;
        let client = self.client();
        spawn(&self.ctx, &self.tx, move || client.search(&q), Msg::Search);
    }

    // -------------------------------------------------------------- dashboard

    fn refresh_sessions(&mut self, now: f64) {
        if self.sessions_loading {
            return;
        }
        self.sessions_loading = true;
        self.sessions_at = now;
        let client = self.client();
        spawn(&self.ctx, &self.tx, move || client.sessions(), Msg::Sessions);
    }

    fn refresh_recent(&mut self) {
        if self.recent_loading {
            return;
        }
        self.recent_loading = true;
        self.recent_fetched = true;
        let client = self.client();
        spawn(&self.ctx, &self.tx, move || client.recently_added(24), Msg::Recent);
    }

    fn refresh_dashboard(&mut self, now: f64) {
        self.refresh_sessions(now);
        self.refresh_recent();
    }

    fn session_command(
        &mut self,
        action: &str,
        session_id: String,
        offset: Option<u64>,
        ctx: &egui::Context,
    ) {
        let label = match action {
            "pause" => "Paused",
            "play" => "Resumed",
            "stop" => "Stopped",
            "seekTo" => "Seeked",
            _ => "Command sent",
        }
        .to_string();
        let client = self.client();
        let action = action.to_string();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let res = client.player_command(&action, &session_id, offset);
            let _ = tx.send(Msg::Command { label, res });
            wake.request_repaint();
        });
        self.toast("Sending remote command…", ctx);
    }

    // ------------------------------------------------------------------- admin

    fn load_prefs(&mut self) {
        if self.prefs_loading {
            return;
        }
        self.prefs_loading = true;
        self.prefs_err = None;
        let client = self.client();
        spawn(&self.ctx, &self.tx, move || client.prefs(), Msg::Prefs);
    }

    fn save_prefs(&mut self, ctx: &egui::Context) {
        let changes = dirty_changes(&self.prefs, &self.prefs_edits);
        if changes.is_empty() {
            self.toast("No changes to save", ctx);
            return;
        }
        let n = changes.len();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            for (id, value) in &changes {
                if let Err(e) = client.set_pref(id, value) {
                    let _ = tx.send(Msg::AdminFx {
                        msg: format!("Save failed on {id}: {e}"),
                        ok: false,
                        reload_prefs: false,
                    });
                    wake.request_repaint();
                    return;
                }
            }
            let _ = tx.send(Msg::AdminFx {
                msg: format!("Saved {n} setting{}", if n == 1 { "" } else { "s" }),
                ok: true,
                reload_prefs: true,
            });
            wake.request_repaint();
        });
        self.toast(
            format!("Saving {n} setting{}…", if n == 1 { "" } else { "s" }),
            ctx,
        );
    }

    fn admin_action(
        &mut self,
        section_key: String,
        section_title: String,
        action: &str,
        ctx: &egui::Context,
    ) {
        let verb = match action {
            "refresh" => "Scan started",
            "force" => "Forced scan started",
            "emptyTrash" => "Trash emptied",
            "analyze" => "Analysis started",
            _ => "Done",
        }
        .to_string();

        let client = self.client();
        let action = action.to_string();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        let verb_for_toast = verb.clone();
        let title = section_title.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.section_action(&section_key, &action) {
                Ok(()) => (format!("{verb} · {title}"), true),
                Err(e) => (format!("{verb} failed · {title}: {e}"), false),
            };
            let _ = tx.send(Msg::AdminFx {
                msg,
                ok,
                reload_prefs: false,
            });
            wake.request_repaint();
        });
        self.toast(format!("{verb_for_toast} · {section_title}…"), ctx);
    }

    // ------------------------------------------------- playlists & collections

    fn machine_id(&self) -> Option<String> {
        self.info
            .as_ref()
            .and_then(|i| i.machine_identifier.clone())
    }

    fn fetch_playlists(&mut self, now: f64) {
        if self.playlists_loading || self.playlists_loaded || now < self.playlists_failed_at {
            return;
        }
        self.playlists_loading = true;
        let client = self.client();
        spawn(
            &self.ctx,
            &self.tx,
            move || client.playlists(),
            Msg::PlaylistCache,
        );
    }

    fn fetch_collections(&mut self, section: &str, now: f64) {
        if self.collections_loading.contains(section)
            || self.collections_cache.contains_key(section)
            || self
                .collections_failed_at
                .get(section)
                .map(|t| now < *t)
                .unwrap_or(false)
        {
            return;
        }
        self.collections_loading.insert(section.to_string());
        let client = self.client();
        let sec = section.to_string();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let res = client.section_collections(&sec);
            let _ = tx.send(Msg::CollectionCache { section: sec, res });
            ctx.request_repaint();
        });
    }

    fn action_add_to_playlist(
        &mut self,
        playlist_id: String,
        rating_key: String,
        ctx: &egui::Context,
    ) {
        let Some(machine) = self.machine_id() else {
            self.toast("Missing server machine identifier", ctx);
            return;
        };
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.add_to_playlist(&playlist_id, &rating_key, &machine)
            {
                Ok(()) => ("Added to playlist".to_string(), true),
                Err(e) => (format!("Add to playlist failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: false,
                pop: false,
            });
            wake.request_repaint();
        });
        self.toast("Adding to playlist…", ctx);
    }

    fn action_add_to_collection(
        &mut self,
        collection_id: String,
        rating_key: String,
        ctx: &egui::Context,
    ) {
        let Some(machine) = self.machine_id() else {
            self.toast("Missing server machine identifier", ctx);
            return;
        };
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let (msg, ok) =
                match client.add_to_collection(&collection_id, &rating_key, &machine) {
                    Ok(()) => ("Added to collection".to_string(), true),
                    Err(e) => (format!("Add to collection failed: {e}"), false),
                };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: false,
                pop: false,
            });
            wake.request_repaint();
        });
        self.toast("Adding to collection…", ctx);
    }

    fn action_new_playlist(&mut self, title: String, item: Item, ctx: &egui::Context) {
        let Some(machine) = self.machine_id() else {
            self.toast("Missing server machine identifier", ctx);
            return;
        };
        let kind = match item.kind.as_deref() {
            Some("track") => "audio",
            Some("photo") => "photo",
            _ => "video",
        }
        .to_string();
        let rating_key = item.rating_key.clone().unwrap_or_default();
        self.playlists_loaded = false;
        self.playlists_cache.clear();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let created = client
                .create_playlist(&title, &kind)
                .and_then(|opt| {
                    opt.ok_or_else(|| "playlist id missing from response".to_string())
                })
                .and_then(|pid| {
                    client.add_to_playlist(&pid, &rating_key, &machine)?;
                    Ok(pid)
                });
            let (msg, ok) = match created {
                Ok(_) => (format!("Created playlist \u{201c}{title}\u{201d}"), true),
                Err(e) => (format!("Create playlist failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: true,
                pop: false,
            });
            wake.request_repaint();
        });
        self.toast("Creating playlist…", ctx);
    }

    fn action_new_collection(
        &mut self,
        section_key: String,
        plex_type: u8,
        title: String,
        ctx: &egui::Context,
    ) {
        self.collections_cache.clear();
        self.collections_failed_at.clear();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        let title_for_msg = title.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.create_collection(&section_key, &title, plex_type) {
                Ok(_) => (
                    format!("Created collection \u{201c}{title_for_msg}\u{201d}"),
                    true,
                ),
                Err(e) => (format!("Create collection failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: true,
                pop: false,
            });
            wake.request_repaint();
        });
        self.toast("Creating collection…", ctx);
    }

    fn action_delete_playlist(&mut self, id: String, ctx: &egui::Context) {
        self.playlists_loaded = false;
        self.playlists_cache.clear();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.delete_playlist(&id) {
                Ok(()) => ("Playlist deleted".to_string(), true),
                Err(e) => (format!("Delete failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: false,
                pop: true,
            });
            wake.request_repaint();
        });
        self.toast("Deleting playlist…", ctx);
    }

    fn action_delete_collection(&mut self, id: String, ctx: &egui::Context) {
        self.collections_cache.clear();
        self.collections_failed_at.clear();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.delete_collection(&id) {
                Ok(()) => ("Collection deleted".to_string(), true),
                Err(e) => (format!("Delete failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: false,
                pop: true,
            });
            wake.request_repaint();
        });
        self.toast("Deleting collection…", ctx);
    }

    fn action_save_metadata(
        &mut self,
        key: String,
        changes: Vec<(String, String)>,
        ctx: &egui::Context,
    ) {
        let n = changes.len();
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            let (msg, ok) = match client.update_metadata(&key, &changes) {
                Ok(()) => (
                    format!("Saved {n} field{}", if n == 1 { "" } else { "s" }),
                    true,
                ),
                Err(e) => (format!("Save failed: {e}"), false),
            };
            let _ = tx.send(Msg::Done {
                msg,
                ok,
                reload: true,
                pop: false,
            });
            wake.request_repaint();
        });
        self.toast("Saving metadata…", ctx);
    }

    fn ensure_poster(&mut self, ctx: &egui::Context, thumb: Option<&str>) {
        let Some(thumb) = thumb else { return };
        if self.posters.contains_key(thumb)
            || self.poster_inflight.contains(thumb)
            || self.poster_failed.contains(thumb)
        {
            return;
        }
        if self.poster_inflight.len() >= 4 {
            return; // lazy throttle: only fetch what is on screen
        }
        self.poster_inflight.insert(thumb.to_string());
        let client = self.client();
        let path = thumb.to_string();
        let key = thumb.to_string();
        let tx = self.tx.clone();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let res = client.fetch_image(&path, 336, 504);
            let _ = tx.send(Msg::Poster { thumb: key, res });
            wake.request_repaint();
        });
        ctx.request_repaint();
    }

    fn handle(&mut self, msg: Msg, ctx: &egui::Context) {
        match msg {
            Msg::Connected(Ok((info, sections))) => {
                self.info = Some(info);
                self.sections = sections;
                self.status = Status::Ready;
                self.config.token = Some(self.token.clone());
                self.config.base = Some(self.base.clone());
                self.config.signed_out = false;
                save_config(&self.config);
                let first = {
                    let pick = self
                        .sections
                        .iter()
                        .find(|s| {
                            matches!(
                                s.kind.as_deref(),
                                Some("movie") | Some("show") | Some("artist") | Some("photo")
                            )
                        })
                        .or_else(|| self.sections.first());
                    pick.and_then(|s| {
                        s.key
                            .clone()
                            .map(|k| (k, s.title.clone().unwrap_or_else(|| "Library".into())))
                    })
                };
                if let Some((key, title)) = first {
                    self.select_section(key, title);
                }
                if let Some(rating_key) = self.autoplay.clone() {
                    let client = self.client();
                    spawn(ctx, &self.tx, move || client.item(&rating_key), Msg::AutoPlay);
                }
            }
            Msg::Connected(Err(e)) => self.status = Status::Failed(e),
            Msg::PinReady(Ok(pin)) => {
                let url = auth::auth_url(&self.config.client_id, &pin.code);
                self.signin = SignInState::Waiting {
                    code: pin.code,
                    url: url.clone(),
                };
                open_url(&url);
            }
            Msg::PinReady(Err(e)) => self.signin = SignInState::Error(e),
            Msg::SignInDone(Ok((token, base))) => {
                self.token = token;
                self.base = base;
                self.signin = SignInState::Idle;
                self.connect();
            }
            Msg::SignInDone(Err(e)) => self.signin = SignInState::Error(e),
            Msg::AutoPlay(Ok(Some(item))) => {
                let part = item
                    .media
                    .first()
                    .and_then(|media| media.parts.first())
                    .and_then(|part| part.key.clone());
                match part {
                    Some(key) => self.start_play(item, key, ctx),
                    None => self.toast("Autoplay: item has no playable part", ctx),
                }
            }
            Msg::AutoPlay(Ok(None)) => self.toast("Autoplay: item not found", ctx),
            Msg::AutoPlay(Err(e)) => self.toast(format!("Autoplay: {e}"), ctx),
            Msg::PlayReady(Ok((item, part))) => self.start_play(item, part, ctx),
            Msg::PlayReady(Err(e)) => self.toast(e, ctx),
            Msg::Items { key, req, res } => {
                let mut err = None;
                if let Some(frame) = self.nav.last_mut() {
                    if frame.key == key && frame.req == req {
                        frame.loading = false;
                        match res {
                            Ok(items) => frame.items = items,
                            Err(e) => err = Some(e),
                        }
                    }
                }
                if let Some(e) = err {
                    self.toast(e, ctx);
                }
            }
            Msg::Deck { section, res } => {
                if let Some(frame) = self.nav.last_mut() {
                    if frame.key == section && frame.kind == FrameKind::Section {
                        frame.deck = res.unwrap_or_default();
                    }
                }
            }
            Msg::Sessions(Ok(list)) => {
                self.sessions_loading = false;
                self.sessions = list;
                self.sessions_at = ctx.input(|i| i.time);
                self.dash_err = None;
            }
            Msg::Sessions(Err(e)) => {
                self.sessions_loading = false;
                self.sessions_at = ctx.input(|i| i.time);
                self.dash_err = Some(e);
            }
            Msg::Recent(Ok(list)) => {
                self.recent_loading = false;
                self.recent = list;
            }
            Msg::Recent(Err(e)) => {
                self.recent_loading = false;
                self.dash_err = Some(e);
            }
            Msg::Command { label, res } => match res {
                Ok(()) => {
                    self.toast(label, ctx);
                    self.sessions_at = 0.0;
                }
                Err(e) => self.toast(format!("Remote command failed: {e}"), ctx),
            },
            Msg::Prefs(Ok(list)) => {
                self.prefs_loading = false;
                self.prefs_loaded = true;
                self.prefs = list;
                self.prefs_edits.clear();
            }
            Msg::Prefs(Err(e)) => {
                self.prefs_loading = false;
                self.prefs_loaded = true;
                self.prefs_err = Some(e);
            }
            Msg::AdminFx {
                msg,
                ok,
                reload_prefs,
            } => {
                self.toast(msg, ctx);
                if ok && reload_prefs {
                    self.prefs_loaded = false;
                }
            }
            Msg::PlaylistCache(Ok(list)) => {
                self.playlists_loading = false;
                self.playlists_loaded = true;
                self.playlists_failed_at = 0.0;
                self.playlists_cache = list;
            }
            Msg::PlaylistCache(Err(e)) => {
                self.playlists_loading = false;
                self.playlists_failed_at = ctx.input(|i| i.time) + 10.0;
                self.toast(format!("Playlists: {e}"), ctx);
            }
            Msg::CollectionCache { section, res } => {
                self.collections_loading.remove(&section);
                match res {
                    Ok(list) => {
                        self.collections_failed_at.remove(&section);
                        self.collections_cache.insert(section, list);
                    }
                    Err(e) => {
                        self.collections_failed_at
                            .insert(section, ctx.input(|i| i.time) + 10.0);
                        self.toast(format!("Collections: {e}"), ctx);
                    }
                }
            }
            Msg::Done {
                msg,
                ok,
                reload,
                pop,
            } => {
                self.toast(msg, ctx);
                if ok {
                    if pop {
                        let i = self.nav.len().saturating_sub(2);
                        self.pop_to(i, true);
                    } else if reload {
                        self.reload_current();
                        if let Some(k) = self.selected_key.clone() {
                            self.selected_key = None;
                            self.open_detail(k);
                        }
                    }
                }
            }
            Msg::Search(res) => {
                self.search_loading = false;
                match res {
                    Ok(items) => self.search_results = Some(items),
                    Err(e) => self.toast(e, ctx),
                }
            }
            Msg::Detail { key, res } => {
                if self.selected_key.as_deref() != Some(key.as_str()) {
                    return;
                }
                self.detail_loading = false;
                match res {
                    Ok(item) => self.detail = item,
                    Err(e) => self.toast(e, ctx),
                }
            }
            Msg::Poster { thumb, res } => {
                self.poster_inflight.remove(&thumb);
                match res {
                    Ok(img) => {
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width as usize, img.height as usize],
                            &img.rgba,
                        );
                        let name = thumb.clone();
                        let tex =
                            ctx.load_texture(name, color, egui::TextureOptions::LINEAR);
                        // FIFO-evict the oldest texture instead of clearing the
                        // whole cache (clear-all caused repeated refetch storms).
                        if let Some(pos) = self.poster_order.iter().position(|k| k == &thumb) {
                            self.poster_order.remove(pos);
                        }
                        self.posters.insert(thumb.clone(), tex);
                        self.poster_order.push_back(thumb);
                        while self.posters.len() > MAX_POSTER_TEX {
                            let Some(oldest) = self.poster_order.pop_front() else {
                                break;
                            };
                            self.posters.remove(&oldest);
                        }
                    }
                    Err(_) => {
                        self.poster_failed.insert(thumb);
                    }
                }
            }
        }
    }

    fn toast(&mut self, msg: impl Into<String>, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toast = Some((msg.into(), now));
    }

    fn stream_url(&self, part_key: &str) -> String {
        format!(
            "{}{}?X-Plex-Token={}",
            self.base.trim_end_matches('/'),
            part_key,
            self.token
        )
    }

    fn play_url(&self, rating_key: &str, part_key: &str) -> String {
        match self.quality {
            Quality::Direct => self.stream_url(part_key),
            Quality::Transcode { kbps, w, h } => {
                let client_id = "plex-native-01";
                let session = format!(
                    "pn-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0)
                );
                format!(
                    "{}/video/:/transcode/universal/start.m3u8?path=%2Flibrary%2Fmetadata%2F{}&mediaIndex=0&partIndex=0&protocol=hls&fastSeek=1&directPlay=0&directStream=1&subtitleSize=100&audioBoost=100&location=lan&maxVideoBitrate={}&videoResolution={}x{}&session={}&X-Plex-Platform=Windows&X-Plex-Product=Plex%20Native&X-Plex-Version=0.5&X-Plex-Client-Identifier={}&X-Plex-Token={}",
                    self.base.trim_end_matches('/'),
                    rating_key,
                    kbps,
                    w,
                    h,
                    session,
                    client_id,
                    self.token
                )
            }
        }
    }

    fn start_play(&mut self, item: Item, part_key: String, ctx: &egui::Context) {
        if !self.player.available() {
            self.toast(
                "mpv not found — install it with: winget install mpv-player.mpv-CI.MSVC",
                ctx,
            );
            return;
        }
        if let Err(e) = self.player.ensure() {
            self.toast(e, ctx);
            return;
        }
        let Some(rating_key) = item.rating_key.clone() else {
            return;
        };
        let start = item.view_offset.unwrap_or(0) as f64 / 1000.0;
        let url = self.play_url(&rating_key, &part_key);
        self.player.load(&url, start);
        self.player.duration = item.duration.unwrap_or(0) as f64 / 1000.0;
        self.playing_item = Some(item);
        self.playing_part = part_key;
        self.playing_rk = rating_key;
        self.seeking = false;
        self.seek_preview = 0.0;
        self.screen = Screen::Player;
    }

    fn resolve_and_play(&mut self, item: Item, ctx: &egui::Context) {
        let kind = item.kind.clone().unwrap_or_default();
        let Some(key) = item.rating_key.clone() else {
            return;
        };
        let client = self.client();
        let tx = self.tx.clone();
        let wake = self.ctx.clone();
        std::thread::spawn(move || {
            fn first_playable(items: Vec<Item>) -> Option<(Item, String)> {
                items.into_iter().find_map(|candidate| {
                    candidate
                        .media
                        .first()
                        .and_then(|media| media.parts.first())
                        .and_then(|part| part.key.clone())
                        .map(|part| (candidate, part))
                })
            }
            let result = match kind.as_str() {
                "album" => client.children(&key).and_then(|children| {
                    first_playable(children)
                        .ok_or_else(|| "Album has no playable tracks".to_string())
                }),
                "artist" => {
                    let mut found = None;
                    if let Ok(albums) = client.children(&key) {
                        for album in albums {
                            if let Some(album_key) = album.rating_key.clone() {
                                if let Ok(tracks) = client.children(&album_key) {
                                    if let Some(pair) = first_playable(tracks) {
                                        found = Some(pair);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    found.ok_or_else(|| "Artist has no playable tracks".to_string())
                }
                _ => Err("This item is not playable".to_string()),
            };
            let _ = tx.send(Msg::PlayReady(result));
            wake.request_repaint();
        });
        self.toast("Looking for a playable track…", ctx);
    }

    fn set_quality(&mut self, quality: Quality, ctx: &egui::Context) {
        if quality == self.quality {
            return;
        }
        self.quality = quality;
        if self.playing_item.is_some() && !self.playing_rk.is_empty() {
            let rating_key = self.playing_rk.clone();
            let part_key = self.playing_part.clone();
            let url = self.play_url(&rating_key, &part_key);
            let position = self.player.time;
            self.player.load(&url, position);
            self.toast(format!("Switched to {}", quality.label()), ctx);
        }
    }

    fn stop_and_leave_player(&mut self) {
        self.player.stop();
        self.player.hide();
        self.player_menu = None;
        self.screen = Screen::Browse;
        self.playing_item = None;
    }

    fn open_in_plex_web(&mut self, rating_key: &str, ctx: &egui::Context) {
        let machine = self
            .info
            .as_ref()
            .and_then(|i| i.machine_identifier.clone())
            .unwrap_or_default();
        let url = format!(
            "https://app.plex.tv/desktop/#!/server/{machine}/details?key=%2Flibrary%2Fmetadata%2F{rating_key}"
        );
        let _ = Command::new("cmd").args(["/C", "start", "", &url]).spawn();
        self.toast("Opened in Plex Web", ctx);
    }
}

// ---------------------------------------------------------------- drawing bits

impl App {
    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(18, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::heading("Lynx", 17.0));
                    ui.label(theme::muted("for Plex", 10.5));
                    ui.add_space(14.0);

                    let (dot, text) = match &self.status {
                        Status::Ready => (theme::SUCCESS, "connected"),
                        Status::Connecting => (theme::WARNING, "connecting…"),
                        Status::Failed(_) => (theme::DANGER, "offline"),
                        Status::Disconnected => (theme::MUTED, "not connected"),
                    };
                    egui::Frame::NONE
                        .fill(theme::SURFACE)
                        .corner_radius(egui::CornerRadius::same(20))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 3.5, dot);
                            ui.label(egui::RichText::new(text).size(10.5).color(theme::MUTED));
                        });

                    if let Some(info) = &self.info {
                        let name = info
                            .friendly_name
                            .clone()
                            .unwrap_or_else(|| "Plex".into());
                        let ver = info.version.clone().unwrap_or_default();
                        ui.label(theme::muted(format!("{name} · v{ver}"), 11.0));
                    }

                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new("↻").size(15.0))
                                        .frame(false),
                                )
                                .on_hover_text("Reconnect and refresh")
                                .clicked()
                            {
                                self.connect();
                            }

                            let search = egui::Frame::NONE
                                .fill(theme::ELEVATED)
                                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.search)
                                            .frame(false)
                                            .hint_text("Search library…")
                                            .desired_width(200.0),
                                    )
                                })
                                .inner;

                            if search.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                self.run_search();
                            }

                            if ui.add(theme::primary("Search")).clicked() {
                                self.run_search();
                            }

                            if (self.search_results.is_some() || !self.search.is_empty())
                                && ui
                                    .add(egui::Button::new("✕").frame(false))
                                    .on_hover_text("Clear search")
                                    .clicked()
                            {
                                self.search.clear();
                                self.search_results = None;
                            }
                        },
                    );
                });
            });
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let current = self
            .nav
            .first()
            .filter(|f| f.kind == FrameKind::Section)
            .map(|f| f.key.clone());

        let mut pick: Option<(String, String)> = None;
        let mut sign_out = false;

        egui::SidePanel::left("libs")
            .resizable(true)
            .default_width(226.0)
            .frame(
                egui::Frame::NONE
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                ui.add_space(2.0);
                theme::section_label(ui, "Browse");
                ui.add_space(2.0);

                if theme::nav_item(
                    ui,
                    matches!(self.screen, Screen::Dashboard),
                    "▦",
                    "Dashboard",
                ) {
                    self.screen = Screen::Dashboard;
                    self.sessions_at = 0.0;
                    if !self.recent_fetched {
                        self.refresh_recent();
                    }
                }

                let on_playlists = self
                    .nav
                    .first()
                    .map(|f| f.kind == FrameKind::PlaylistList)
                    .unwrap_or(false);
                if theme::nav_item(ui, on_playlists, "≡", "Playlists") {
                    self.select_playlists();
                }

                if theme::nav_item(
                    ui,
                    matches!(self.screen, Screen::Admin),
                    "⚙",
                    "Server",
                ) {
                    self.screen = Screen::Admin;
                }

                ui.add_space(18.0);
                theme::section_label(ui, "Libraries");
                ui.add_space(2.0);

                if self.sections.is_empty() {
                    ui.label(theme::muted("No libraries loaded.", 12.0));
                }

                for section in &self.sections {
                    let glyph = match section.kind.as_deref() {
                        Some("movie") => "▶",
                        Some("show") => "▤",
                        Some("artist") => "♪",
                        Some("photo") => "▣",
                        _ => "•",
                    };
                    let title = section
                        .title
                        .clone()
                        .unwrap_or_else(|| "Untitled".into());
                    let selected = match (&current, &section.key) {
                        (Some(a), Some(b)) => a == b,
                        _ => false,
                    };
                    if theme::nav_item(ui, selected, glyph, &title) {
                        if let Some(key) = section.key.clone() {
                            pick = Some((key, title.clone()));
                        }
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.add_space(6.0);
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Sign out / switch server").size(10.0),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Sign out and connect to a different Plex server")
                        .clicked()
                    {
                        sign_out = true;
                    }
                    if let Some(info) = &self.info {
                        let name = info
                            .friendly_name
                            .clone()
                            .unwrap_or_else(|| "Plex".into());
                        let ver = info.version.clone().unwrap_or_default();
                        ui.label(theme::muted(format!("{name} · v{ver}"), 10.0));
                    }
                });
            });

        if sign_out {
            self.sign_out();
        } else if let Some((key, title)) = pick {
            self.select_section(key, title);
        }
    }

    fn draw_connect_screen(&mut self, ctx: &egui::Context) {
        let signin = self.signin.clone();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(90.0);
                ui.label(theme::heading("Lynx", 34.0));
                ui.add_space(6.0);
                ui.label(theme::muted("Sign in with your Plex account", 13.0));
                ui.add_space(24.0);
                theme::card()
                    .corner_radius(egui::CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(22))
                    .show(ui, |ui| {
                        ui.set_max_width(460.0);
                        match &signin {
                            SignInState::Idle => {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 40.0],
                                        theme::primary("Sign in with Plex"),
                                    )
                                    .clicked()
                                {
                                    self.start_signin();
                                }
                                ui.add_space(6.0);
                                ui.label(theme::muted(
                                    "Opens your browser — no token needed.",
                                    10.5,
                                ));
                            }
                            SignInState::RequestingPin => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Contacting Plex…");
                                });
                            }
                            SignInState::Waiting { code, url } => {
                                ui.label(theme::heading("Authorize in your browser", 18.0));
                                ui.add_space(6.0);
                                ui.label(theme::muted("1. Open this link:", 11.0));
                                ui.add(egui::Label::new(
                                    egui::RichText::new(url.as_str())
                                        .size(10.5)
                                        .monospace(),
                                ));
                                if ui.button("Copy link").clicked() {
                                    ui.ctx().copy_text(url.clone());
                                }
                                ui.add_space(6.0);
                                ui.label(format!("2. Confirm the code: {code}"));
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(theme::muted("Waiting for Plex…", 12.0));
                                });
                            }
                            SignInState::Error(e) => {
                                ui.colored_label(theme::DANGER, e);
                                ui.add_space(8.0);
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 40.0],
                                        theme::primary("Try again"),
                                    )
                                    .clicked()
                                {
                                    self.start_signin();
                                }
                            }
                        }

                        ui.add_space(16.0);
                        ui.collapsing("Advanced: connect with URL + token", |ui| {
                            ui.label(theme::muted("SERVER URL", 9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.base)
                                    .hint_text(DEFAULT_BASE)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(8.0);
                            ui.label(theme::muted("PLEX TOKEN", 9.5));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.token)
                                    .password(true)
                                    .hint_text("X-Plex-Token")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(10.0);
                            if ui.button("Connect").clicked() {
                                self.connect();
                            }
                        });
                    });

                if let Status::Failed(e) = &self.status {
                    ui.add_space(14.0);
                    ui.colored_label(theme::DANGER, e);
                }
            });
        });
    }

    fn draw_browse(&mut self, ctx: &egui::Context) {
        let searching = self.search_results.is_some();

        let (loading, is_root, frame_kind, frame_key, frame_title) = if searching {
            (
                self.search_loading,
                false,
                FrameKind::Section,
                String::new(),
                String::new(),
            )
        } else if let Some(f) = self.nav.last() {
            (
                f.loading,
                f.kind == FrameKind::Section,
                f.kind,
                f.key.clone(),
                f.title.clone(),
            )
        } else {
            (
                false,
                false,
                FrameKind::Section,
                String::new(),
                String::new(),
            )
        };

        // Move the item vectors out for the duration of the draw instead of
        // deep-cloning them every frame. They are put back right after the panel.
        let items = if searching {
            self.search_results.take().unwrap_or_default()
        } else if let Some(f) = self.nav.last_mut() {
            std::mem::take(&mut f.items)
        } else {
            Vec::new()
        };
        let deck = if searching {
            Vec::new()
        } else if let Some(f) = self.nav.last_mut() {
            std::mem::take(&mut f.deck)
        } else {
            Vec::new()
        };

        let crumbs: Vec<(usize, String, bool)> = self
            .nav
            .iter()
            .enumerate()
            .map(|(i, f)| (i, f.title.clone(), i + 1 == self.nav.len()))
            .collect();
        let sort_idx = self.nav.last().map(|f| f.sort).unwrap_or(0);

        let mut jump: Option<usize> = None;
        let mut pick_sort: Option<usize> = None;
        let mut clicked: Option<Item> = None;
        let mut open_collections: Option<(String, String)> = None;
        let mut new_collection_req: Option<(String, u8)> = None;
        let mut ask_delete: Option<(bool, String, String)> = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if searching {
                    ui.label(
                        egui::RichText::new(format!("Search · {}", self.search.trim()))
                            .size(16.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(format!("{} results", items.len()))
                            .weak()
                            .size(12.0),
                    );
                    if self.search_loading {
                        ui.spinner();
                    }
                } else {
                    for (i, title, last) in &crumbs {
                        if *i > 0 {
                            ui.label(egui::RichText::new("▸").weak().size(13.0));
                        }
                        let rt = egui::RichText::new(title.clone()).size(16.0);
                        let rt = if *last {
                            rt.strong()
                        } else {
                            rt.color(ui.visuals().hyperlink_color)
                        };
                        let resp = ui.add(egui::Label::new(rt).sense(egui::Sense::click()));
                        if !*last && resp.clicked() {
                            jump = Some(*i);
                        }
                    }
                    ui.label(
                        egui::RichText::new(format!("{} items", items.len()))
                            .weak()
                            .size(12.0),
                    );
                    if loading {
                        ui.spinner();
                    }

                    if is_root {
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.menu_button(
                                    format!("Sort: {}", SORTS[sort_idx].0),
                                    |ui| {
                                        for (idx, (label, _)) in SORTS.iter().enumerate() {
                                            if ui
                                                .selectable_label(idx == sort_idx, *label)
                                                .clicked()
                                            {
                                                pick_sort = Some(idx);
                                                ui.close_menu();
                                            }
                                        }
                                    },
                                );
                                if ui
                                    .button("Collections")
                                    .on_hover_text("Browse collections in this library")
                                    .clicked()
                                {
                                    open_collections =
                                        Some((frame_key.clone(), frame_title.clone()));
                                }
                            },
                        );
                    } else if frame_kind == FrameKind::CollectionList {
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button("＋ New collection").clicked() {
                                    let plex_type = self
                                        .sections
                                        .iter()
                                        .find(|s| {
                                            s.key.as_deref() == Some(frame_key.as_str())
                                        })
                                        .and_then(|s| match s.kind.as_deref() {
                                            Some("movie") => Some(1u8),
                                            Some("show") => Some(2u8),
                                            Some("artist") => Some(8u8),
                                            Some("photo") => Some(13u8),
                                            _ => None,
                                        })
                                        .unwrap_or(1u8);
                                    new_collection_req =
                                        Some((frame_key.clone(), plex_type));
                                }
                            },
                        );
                    } else if matches!(
                        frame_kind,
                        FrameKind::Playlist | FrameKind::Collection
                    ) {
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button("🗑 Delete").clicked() {
                                    ask_delete = Some((
                                        frame_kind == FrameKind::Playlist,
                                        frame_key.clone(),
                                        frame_title.clone(),
                                    ));
                                }
                            },
                        );
                    }
                }
            });
            ui.add_space(4.0);

            // Continue-watching rail stays above the grid so the grid can be virtualized.
            // It hides while the grid is scrolled down and returns at the top.
            if !deck.is_empty() && !searching && !self.deck_hidden {
                ui.horizontal(|ui| {
                    let chevron = if self.deck_collapsed { "▸" } else { "▾" };
                    let title = format!("{chevron}  CONTINUE WATCHING");
                    let response = ui.add(
                        egui::Button::new(
                            egui::RichText::new(title).size(10.5).color(theme::MUTED),
                        )
                        .frame(false),
                    );
                    if response.clicked() {
                        self.deck_collapsed = !self.deck_collapsed;
                    }
                    ui.label(theme::muted(
                        format!("{} in progress", deck.len()),
                        10.0,
                    ));
                });

                if !self.deck_collapsed {
                    ui.add_space(2.0);
                    egui::ScrollArea::horizontal()
                        .id_salt("continue_watching")
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for it in &deck {
                                    if self.draw_card(ui, it) {
                                        clicked = Some(it.clone());
                                    }
                                }
                            });
                        });
                    ui.add_space(10.0);
                }
                ui.separator();
                ui.add_space(8.0);
            }

            if items.is_empty() {
                if loading {
                    ui.spinner();
                } else {
                    ui.label(egui::RichText::new("Nothing to show here.").weak());
                }
                return;
            }

            let avail = ui.available_width() - 10.0;
            let screen = ui.ctx().screen_rect().size();
            let now = ui.ctx().input(|i| i.time);
            if (screen - self.grid_window).length() > 0.1 {
                self.grid_window = screen;
                self.grid_stable = 0;
                self.grid_changed_at = now;
            } else {
                self.grid_stable = self.grid_stable.saturating_add(1);
            }
            let ideal = (((avail + GAP) / (POSTER_W + GAP)).floor() as usize).max(1);
            let settled = self.grid_stable >= 4 && now - self.grid_changed_at > 0.2;
            if self.grid_cols == 0 || settled {
                self.grid_cols = ideal;
            }
            let cols = self.grid_cols.max(1);
            if !settled {
                ui.ctx().request_repaint();
            }

            // Virtualize: only lay out (and fetch posters for) the visible rows.
            let row_height = POSTER_H + 56.0;
            let total_rows = (items.len() + cols - 1) / cols;
            ui.spacing_mut().item_spacing.y = GAP;
            let scroll = egui::ScrollArea::vertical()
                .id_salt(("browse_grid", frame_key.as_str()))
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                )
                .auto_shrink([false, false])
                .show_rows(ui, row_height, total_rows, |ui, row_range| {
                    for row_idx in row_range {
                        let start = row_idx * cols;
                        let end = (start + cols).min(items.len());
                        ui.horizontal(|ui| {
                            for it in &items[start..end] {
                                if self.draw_card(ui, it) {
                                    clicked = Some(it.clone());
                                }
                            }
                        });
                    }
                });
            // Show the rail only while the grid is at (or near) the top.
            self.deck_hidden = scroll.state.offset.y > 8.0;
        });

        // Put the item vectors back now that drawing is done, before the deferred
        // navigation actions below can change the frame stack.
        if searching {
            self.search_results = Some(items);
        } else if let Some(f) = self.nav.last_mut() {
            if f.key == frame_key && f.kind == frame_kind {
                f.items = items;
                f.deck = deck;
            }
        }

        if let Some(i) = jump {
            self.pop_to(i, false);
        }
        if let Some(s) = pick_sort {
            if let Some(f) = self.nav.last_mut() {
                f.sort = s;
            }
            self.reload_current();
        }
        if let Some((key, title)) = open_collections {
            self.open_collections(key, title);
        }
        if let Some((key, plex_type)) = new_collection_req {
            self.new_collection = Some((key, plex_type, String::new()));
        }
        if let Some((is_playlist, id, title)) = ask_delete {
            self.pending_delete = Some(PendingDelete {
                playlist: is_playlist,
                id,
                title,
            });
        }
        if let Some(it) = clicked {
            self.click_item(it);
        }
    }

    fn draw_card(&mut self, ui: &mut egui::Ui, it: &Item) -> bool {
        let mut clicked = false;
        let size = egui::vec2(POSTER_W, POSTER_H);
        let thumb = it.poster_path();

        ui.allocate_ui_with_layout(
            egui::vec2(POSTER_W, POSTER_H + 56.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(POSTER_W);
                self.ensure_poster(ui.ctx(), thumb.as_deref());

                let failed = thumb
                    .as_deref()
                    .map(|key| self.poster_failed.contains(key))
                    .unwrap_or(false);
                let texture = thumb.as_deref().and_then(|key| self.posters.get(key));
                let response = match texture {
                    Some(texture) => theme::artwork(ui, texture, size),
                    None => {
                        let (rect, response) =
                            ui.allocate_exact_size(size, egui::Sense::click());
                        ui.painter().rect_filled(
                            rect,
                            egui::CornerRadius::same(7),
                            theme::ELEVATED,
                        );
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            if failed || thumb.is_none() { "no art" } else { "loading" },
                            egui::FontId::proportional(11.0),
                            theme::MUTED,
                        );
                        response
                    }
                };

                if response.clicked() {
                    clicked = true;
                }

                if let Some(progress) = it.progress() {
                    let rect = response.rect;
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 8.0, rect.bottom() - 6.0),
                        egui::pos2(
                            rect.left() + 8.0 + (rect.width() - 16.0) * progress,
                            rect.bottom() - 3.0,
                        ),
                    );
                    ui.painter()
                        .rect_filled(bar, egui::CornerRadius::same(2), theme::ACCENT);
                }

                response.clone().on_hover_ui(|ui| {
                    ui.set_max_width(360.0);
                    ui.label(theme::heading(it.display_title(), 14.0));
                    if let Some(sub) = it.subtitle() {
                        ui.label(theme::muted(sub, 11.5));
                    }
                    let mut meta = Vec::new();
                    if let Some(year) = it.year {
                        meta.push(year.to_string());
                    }
                    if let Some(rating) = &it.content_rating {
                        meta.push(rating.clone());
                    }
                    if let Some(duration) = it.duration {
                        meta.push(fmt_duration(duration));
                    }
                    if !meta.is_empty() {
                        ui.label(theme::muted(meta.join(" · "), 11.0));
                    }
                    if let Some(summary) = &it.summary {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(summary)
                                .size(12.0)
                                .color(theme::TEXT),
                        );
                    }
                });

                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(theme::heading(it.display_title(), 12.5)).truncate(),
                );
                let sub = if matches!(it.kind.as_deref(), Some("episode") | Some("track")) {
                    it.subtitle().or_else(|| card_meta(it))
                } else {
                    card_meta(it).or_else(|| it.subtitle())
                };
                if let Some(sub) = sub {
                    ui.add(egui::Label::new(theme::muted(sub, 10.5)).truncate());
                }
            },
        );

        clicked
    }

    fn draw_detail(&mut self, ctx: &egui::Context) {
        if self.selected_key.is_none() {
            return;
        }
        let mut close = false;
        let mut edit_request: Option<Item> = None;
        let mut want_playlists = false;
        let mut want_collections: Option<String> = None;
        let mut add_playlist: Option<(String, String)> = None;
        let mut new_playlist_req: Option<Item> = None;
        let mut add_collection: Option<(String, String)> = None;
        let mut play_request: Option<(Item, String)> = None;
        let mut play_container: Option<Item> = None;
        let playlists_cache = self.playlists_cache.clone();
        let collections_cache = self.collections_cache.clone();
        let playlists_loaded = self.playlists_loaded;

        egui::SidePanel::right("detail")
            .resizable(true)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("DETAILS").size(11.0).weak());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✕").clicked() {
                            close = true;
                        }
                    });
                });

                if self.detail_loading {
                    ui.spinner();
                    return;
                }
                let Some(item) = self.detail.clone() else {
                    ui.label(egui::RichText::new("Not found.").weak());
                    return;
                };

                let kind = item.kind.clone().unwrap_or_default();
                let drillable = FrameKind::drillable(&kind);
                let already_open = self
                    .nav
                    .last()
                    .map(|f| f.key.as_str() == item.rating_key.as_deref().unwrap_or(""))
                    .unwrap_or(false);

                egui::ScrollArea::vertical()
                    .id_salt("detail_body")
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let art = item.art.clone().or_else(|| item.poster_path());
                        if let Some(path) = art.as_deref() {
                            self.ensure_poster(ui.ctx(), Some(path));
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 150.0),
                                egui::Sense::hover(),
                            );
                            if let Some(t) = self.posters.get(path) {
                                let [tw, th] = t.size();
                                let tex = egui::vec2(tw as f32, th as f32);
                                let (draw_rect, uv) = if item.art.is_some() {
                                    (rect, theme::cover_uv(tex, rect.size()))
                                } else {
                                    // Poster fallback: letterbox instead of stretching.
                                    let scale = (rect.width() / tex.x)
                                        .min(rect.height() / tex.y);
                                    let draw =
                                        egui::Rect::from_center_size(rect.center(), tex * scale);
                                    (
                                        draw,
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                    )
                                };
                                ui.painter().image(t.id(), draw_rect, uv, egui::Color32::WHITE);
                            }
                            ui.add_space(8.0);
                        }

                        ui.label(theme::heading(item.display_title(), 22.0));
                        if let Some(sub) = item.subtitle() {
                            ui.label(theme::muted(sub, 12.0));
                        }

                        let mut meta = Vec::new();
                        if let Some(y) = item.year {
                            meta.push(y.to_string());
                        }
                        if let Some(r) = &item.content_rating {
                            meta.push(r.clone());
                        }
                        if let Some(d) = item.duration {
                            meta.push(fmt_duration(d));
                        }
                        if let Some(s) = &item.studio {
                            meta.push(s.clone());
                        }
                        if !meta.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for part in &meta {
                                    theme::pill(ui, part);
                                }
                            });
                        }
                        if let Some(c) = item.child_count.or(item.leaf_count) {
                            ui.label(
                                egui::RichText::new(format!("{c} items")).weak().size(12.0),
                            );
                        }

                        if let Some(p) = item.progress() {
                            ui.add_space(6.0);
                            ui.add(
                                egui::ProgressBar::new(p)
                                    .desired_width(ui.available_width())
                                    .fill(theme::ACCENT)
                                    .show_percentage(),
                            );
                        }

                        ui.add_space(8.0);
                        if let Some(s) = &item.summary {
                            ui.label(egui::RichText::new(s).size(12.5));
                        }

                        if drillable && !already_open {
                            ui.add_space(8.0);
                            if item.rating_key.is_some() {
                                let noun = FrameKind::from_type(&kind)
                                    .map(|f| f.noun())
                                    .unwrap_or("items");
                                if ui.button(format!("Browse {noun} →")).clicked() {
                                    self.drill(item.clone());
                                }
                            }
                        }

                        // ---- metadata editing, playlists, collections
                        if item.rating_key.is_some() && kind != "playlist" {
                            ui.add_space(8.0);
                            if ui.button("✎ Edit metadata").clicked() {
                                edit_request = Some(item.clone());
                            }
                            ui.horizontal(|ui| {
                                ui.menu_button("＋ Playlist", |ui| {
                                    if !playlists_loaded {
                                        want_playlists = true;
                                        ui.label("Loading…");
                                    } else if playlists_cache.is_empty() {
                                        ui.label("No playlists yet.");
                                    } else {
                                        for p in playlists_cache.iter().take(20) {
                                            let name =
                                                p.title.clone().unwrap_or_default();
                                            if ui.button(name).clicked() {
                                                add_playlist = Some((
                                                    p.rating_key.clone().unwrap_or_default(),
                                                    item.rating_key
                                                        .clone()
                                                        .unwrap_or_default(),
                                                ));
                                                ui.close_menu();
                                            }
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("＋ New playlist…").clicked() {
                                        new_playlist_req = Some(item.clone());
                                        ui.close_menu();
                                    }
                                });

                                if let Some(section) = item.library_section_id.clone() {
                                    ui.menu_button("＋ Collection", |ui| {
                                        match collections_cache.get(&section) {
                                            None => {
                                                want_collections = Some(section.clone());
                                                ui.label("Loading…");
                                            }
                                            Some(list) => {
                                                if list.is_empty() {
                                                    ui.label(
                                                        "No collections in this library.",
                                                    );
                                                }
                                                for c in list.iter().take(20) {
                                                    let name =
                                                        c.title.clone().unwrap_or_default();
                                                    if ui.button(name).clicked() {
                                                        add_collection = Some((
                                                            c.rating_key
                                                                .clone()
                                                                .unwrap_or_default(),
                                                            item.rating_key
                                                                .clone()
                                                                .unwrap_or_default(),
                                                        ));
                                                        ui.close_menu();
                                                    }
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                        }

                        if kind == "episode" {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if let Some(k) = item.parent_rating_key.clone() {
                                    if ui.button("Season").clicked() {
                                        self.drill_synthetic(
                                            k,
                                            "season",
                                            item.parent_title.clone(),
                                        );
                                    }
                                }
                                if let Some(k) = item.grandparent_rating_key.clone() {
                                    if ui.button("Show").clicked() {
                                        self.drill_synthetic(
                                            k,
                                            "show",
                                            item.grandparent_title.clone(),
                                        );
                                    }
                                }
                            });
                        }

                        let part = item
                            .media
                            .first()
                            .and_then(|m| m.parts.first())
                            .cloned();

                        if let Some(part) = part {
                            ui.add_space(10.0);                            ui.separator();
                            ui.add_space(6.0);
                            let mut info = Vec::new();
                            if let Some(m) = item.media.first() {
                                if let Some(r) = &m.video_resolution {
                                    info.push(r.to_uppercase());
                                }
                                if let Some(c) = &m.container {
                                    info.push(c.to_uppercase());
                                }
                                if let Some(b) = &m.bitrate {
                                    info.push(format!("{b} kbps"));
                                }
                            }
                            if !info.is_empty() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Media · {}",
                                        info.join(" · ")
                                    ))
                                    .weak()
                                    .size(11.0),
                                );
                            }
                            if let Some(f) = &part.file {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(f).weak().size(10.0),
                                    )
                                    .truncate(),
                                );
                            }

                            if let Some(key) = part.key.clone() {
                                ui.add_space(8.0);
                                let label = if self.player.available() {
                                    "▶  Play here"
                                } else {
                                    "▶  Play (mpv missing)"
                                };
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 38.0],
                                        theme::primary(label),
                                    )
                                    .clicked()
                                {
                                    play_request =
                                        Some((item.clone(), key.clone()));
                                }
                                ui.add_space(4.0);
                                if ui
                                    .button("Copy stream URL")
                                    .on_hover_text(
                                        "Direct-play URL for VLC / mpv / ffplay",
                                    )
                                    .clicked()
                                {
                                    ui.ctx().copy_text(self.stream_url(&key));
                                    self.toast("Stream URL copied", ui.ctx());
                                }
                            }
                        }

                        let has_part = item
                            .media
                            .first()
                            .and_then(|media| media.parts.first())
                            .and_then(|part| part.key.as_ref())
                            .is_some();
                        if !has_part
                            && matches!(item.kind.as_deref(), Some("album") | Some("artist"))
                        {
                            ui.add_space(8.0);
                            let label = if item.kind.as_deref() == Some("album") {
                                "▶  Play album"
                            } else {
                                "▶  Play artist"
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 38.0],
                                    theme::primary(label),
                                )
                                .clicked()
                            {
                                play_container = Some(item.clone());
                            }
                        }

                        ui.add_space(10.0);
                        if let Some(key) = item.rating_key.clone() {
                            if ui.button("Open in Plex Web").clicked() {
                                self.open_in_plex_web(&key, ui.ctx());
                            }
                        }
                        ui.add_space(16.0);
                    });
            });

        if close {
            self.selected_key = None;
            self.detail = None;
        }

        let now = ctx.input(|i| i.time);
        if let Some(it) = edit_request {
            self.edit_form = Some(EditForm::from_item(&it));
        }
        if want_playlists && !self.playlists_loading && !self.playlists_loaded {
            self.fetch_playlists(now);
        }
        if let Some(sec) = want_collections {
            self.fetch_collections(&sec, now);
        }
        if let Some((pid, rk)) = add_playlist {
            self.action_add_to_playlist(pid, rk, ctx);
        }
        if let Some(it) = new_playlist_req {
            self.new_playlist = Some((it, String::new()));
        }
        if let Some((cid, rk)) = add_collection {
            self.action_add_to_collection(cid, rk, ctx);
        }
        if let Some((item, key)) = play_request {
            self.start_play(item, key, ctx);
        }
        if let Some(item) = play_container {
            self.resolve_and_play(item, ctx);
        }
    }

    fn draw_dashboard(&mut self, ctx: &egui::Context) {
        let sessions = self.sessions.clone();
        let recent = self.recent.clone();
        let now = ctx.input(|i| i.time);
        let total_bw: u64 = sessions.iter().filter_map(|s| s.session.bandwidth).sum();
        let libs = self.sections.len();

        let mut refresh = false;
        let mut command: Option<(String, String, Option<u64>)> = None;
        let mut pick: Option<Item> = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("dashboard")
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                )
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Dashboard").size(18.0).strong());
                        if let Some(info) = &self.info {
                            let name = info.friendly_name.clone().unwrap_or_default();
                            let plat = info.platform.clone().unwrap_or_default();
                            let ver = info.version.clone().unwrap_or_default();
                            ui.label(
                                egui::RichText::new(format!("{name} · {plat} · v{ver}"))
                                    .weak()
                                    .size(12.0),
                            );
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button("⟳ Refresh").clicked() {
                                    refresh = true;
                                }
                                ui.checkbox(&mut self.auto_refresh, "Auto-refresh");
                                if self.sessions_loading || self.recent_loading {
                                    ui.spinner();
                                }
                            },
                        );
                    });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, "LIBRARIES", &libs.to_string());
                        chip(ui, "NOW PLAYING", &sessions.len().to_string());
                        chip(ui, "BANDWIDTH", &fmt_bw(total_bw));
                        if let Some(info) = &self.info {
                            let claimed = match info.claimed.as_deref() {
                                Some("1") => "yes",
                                Some(_) => "no",
                                None => "unknown",
                            };
                            chip(ui, "CLAIMED", claimed);
                        }
                    });

                    ui.add_space(12.0);
                    theme::section_label(ui, "Server activity · last 2 minutes");
                    ui.add_space(4.0);
                    let stat_now = ui.ctx().input(|i| i.time);
                    let latest = self.stats_history.latest();
                    let cards = [
                        (
                            "BANDWIDTH",
                            format!(
                                "{:.1} Mbps",
                                latest.map(|sample| sample.bandwidth_mbps).unwrap_or(0.0)
                            ),
                            self.stats_history.bandwidth(stat_now, 120.0),
                            theme::ACCENT,
                        ),
                        (
                            "CPU",
                            format!("{:.0}%", latest.map(|sample| sample.cpu_pct).unwrap_or(0.0)),
                            self.stats_history.cpu(stat_now, 120.0),
                            theme::SUCCESS,
                        ),
                        (
                            "MEMORY",
                            format!("{:.0} MB", latest.map(|sample| sample.mem_mb).unwrap_or(0.0)),
                            self.stats_history.mem(stat_now, 120.0),
                            theme::WARNING,
                        ),
                    ];
                    let card_width = ((ui.available_width() - 24.0) / 3.0).max(140.0);
                    ui.horizontal(|ui| {
                        for (label, value, series, color) in cards {
                            theme::card().show(ui, |ui| {
                                ui.set_width(card_width - 28.0);
                                ui.label(theme::muted(label, 9.5));
                                ui.label(theme::heading(value, 18.0));
                                stats::sparkline(ui, &series, color, 44.0);
                            });
                        }
                    });

                    if let Some(err) = &self.dash_err {
                        ui.add_space(6.0);
                        ui.colored_label(
                            egui::Color32::from_rgb(220, 100, 100),
                            format!("Dashboard error: {err}"),
                        );
                    }

                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("NOW PLAYING").size(11.0).weak());
                    ui.add_space(4.0);
                    if sessions.is_empty() {
                        ui.label(
                            egui::RichText::new("Nothing is playing right now.").weak(),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Start playback on any Plex client and it will show up here.",
                            )
                            .weak()
                            .size(11.0),
                        );
                    } else {
                        for s in &sessions {
                            self.draw_session_card(ui, s, &mut command);
                            ui.add_space(8.0);
                        }
                    }

                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("RECENTLY ADDED").size(11.0).weak());
                    ui.add_space(4.0);
                    if recent.is_empty() {
                        let msg = if self.recent_loading {
                            "Loading…"
                        } else {
                            "No recent items."
                        };
                        ui.label(egui::RichText::new(msg).weak());
                    } else {
                        egui::ScrollArea::horizontal()
                            .id_salt("recently_added")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for it in &recent {
                                    if self.draw_card(ui, it) {
                                        pick = Some(it.clone());
                                    }
                                }
                            });
                        });
                    }
                    ui.add_space(16.0);
                });
        });

        if refresh {
            self.refresh_dashboard(now);
        }
        if let Some((action, sid, off)) = command {
            self.session_command(&action, sid, off, ctx);
        }
        if let Some(it) = pick {
            if let Some(k) = it.rating_key {
                self.open_detail(k);
            }
        }
    }

    fn draw_session_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &NowPlaying,
        command: &mut Option<(String, String, Option<u64>)>,
    ) {
        let sid = s.session.id.clone().unwrap_or_default();
        theme::card()
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let art = s.thumb.clone().or_else(|| s.art.clone());
                    if let Some(p) = art.as_deref() {
                        self.ensure_poster(ui.ctx(), Some(p));
                    }
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(104.0, 156.0), egui::Sense::hover());
                    match art.as_deref().and_then(|k| self.posters.get(k)) {
                        Some(t) => {
                            let [tw, th] = t.size();
                            let uv = theme::cover_uv(
                                egui::vec2(tw as f32, th as f32),
                                rect.size(),
                            );
                            ui.painter().image(t.id(), rect, uv, egui::Color32::WHITE);
                        }
                        None => {
                            ui.painter().rect_filled(
                                rect,
                                egui::CornerRadius::same(5),
                                ui.visuals().extreme_bg_color,
                            );
                        }
                    }

                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(
                                s.title.clone().unwrap_or_else(|| "(untitled)".into()),
                            )
                            .size(16.0)
                            .strong(),
                        );
                        if let Some(sub) = session_subtitle(s) {
                            ui.label(egui::RichText::new(sub).weak().size(12.0));
                        }

                        let user = s.user.title.clone().unwrap_or_else(|| "unknown".into());
                        let player = s
                            .player
                            .title
                            .clone()
                            .or_else(|| s.player.product.clone())
                            .unwrap_or_default();
                        let platform = s.player.platform.clone().unwrap_or_default();
                        let mut bits = vec![user];
                        if !player.is_empty() {
                            bits.push(player);
                        }
                        if !platform.is_empty() {
                            bits.push(platform);
                        }
                        ui.label(egui::RichText::new(bits.join(" · ")).weak().size(11.5));

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let state = s.player.state.clone().unwrap_or_default();
                            let (label, color) = match state.as_str() {
                                "playing" => {
                                    ("PLAYING", egui::Color32::from_rgb(80, 200, 120))
                                }
                                "paused" => {
                                    ("PAUSED", egui::Color32::from_rgb(230, 180, 60))
                                }
                                _ => ("IDLE", egui::Color32::GRAY),
                            };
                            ui.colored_label(
                                color,
                                egui::RichText::new(label).size(10.5).strong(),
                            );
                            if let Some(bw) = s.session.bandwidth {
                                ui.label(egui::RichText::new(fmt_bw(bw)).weak().size(11.0));
                            }
                            let decision = s
                                .transcode_session
                                .video_decision
                                .clone()
                                .unwrap_or_default();
                            if decision == "transcode" {
                                ui.colored_label(
                                    egui::Color32::from_rgb(230, 140, 60),
                                    egui::RichText::new("TRANSCODE").size(10.5).strong(),
                                );
                            } else if !decision.is_empty() {
                                ui.label(
                                    egui::RichText::new("DIRECT PLAY").weak().size(10.5),
                                );
                            }
                            if let Some(loc) = &s.session.location {
                                ui.label(egui::RichText::new(loc.clone()).weak().size(10.5));
                            }
                        });

                        let off = s.view_offset.unwrap_or(0);
                        let dur = s.duration.unwrap_or(0);
                        if dur > 0 {
                            ui.add_space(6.0);
                            let p = (off as f32 / dur as f32).clamp(0.0, 1.0);
                            ui.add(
                                egui::ProgressBar::new(p)
                                    .desired_width(ui.available_width().min(560.0))
                                    .text(format!(
                                        "{} / {}",
                                        fmt_duration(off),
                                        fmt_duration(dur)
                                    )),
                            );
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if sid.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "No session id — remote control unavailable",
                                    )
                                    .weak()
                                    .size(10.5),
                                );
                                return;
                            }
                            let paused = s.player.state.as_deref() == Some("paused");
                            if ui
                                .button(if paused { "▶ Resume" } else { "⏸ Pause" })
                                .clicked()
                            {
                                *command = Some((
                                    if paused { "play" } else { "pause" }.into(),
                                    sid.clone(),
                                    None,
                                ));
                            }
                            if ui.button("⏹ Stop").clicked() {
                                *command = Some(("stop".into(), sid.clone(), None));
                            }
                            if ui.button("⏪ 30s").clicked() {
                                *command = Some((
                                    "seekTo".into(),
                                    sid.clone(),
                                    Some(off.saturating_sub(30_000)),
                                ));
                            }
                            if ui.button("⏩ 30s").clicked() {
                                let target = if dur > 0 {
                                    (off + 30_000).min(dur.saturating_sub(1_000))
                                } else {
                                    off + 30_000
                                };
                                *command = Some((
                                    "seekTo".into(),
                                    sid.clone(),
                                    Some(target),
                                ));
                            }
                        });
                    });
                });
            });
    }

    fn draw_admin(&mut self, ctx: &egui::Context) {
        let sections = self.sections.clone();
        let prefs = self.prefs.clone();

        let mut action: Option<(String, String, String)> = None;
        let mut ask_trash: Option<(String, String)> = None;
        let mut save = false;
        let mut reload = false;
        let mut discard = false;

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("admin")
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                )
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Server").size(18.0).strong());
                        if let Some(info) = &self.info {
                            let name = info.friendly_name.clone().unwrap_or_default();
                            let plat = info.platform.clone().unwrap_or_default();
                            let ver = info.version.clone().unwrap_or_default();
                            ui.label(
                                egui::RichText::new(format!("{name} · {plat} · v{ver}"))
                                    .weak()
                                    .size(12.0),
                            );
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.button("⟳ Reload settings").clicked() {
                                    reload = true;
                                }
                            },
                        );
                    });

                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("LIBRARY ACTIONS").size(11.0).weak());
                    ui.add_space(4.0);
                    for s in &sections {
                        let key = s.key.clone().unwrap_or_default();
                        let title = s.title.clone().unwrap_or_default();
                        let kind = s.kind.clone().unwrap_or_default();
                        let icon = match kind.as_str() {
                            "movie" => "▶",
                            "show" => "▤",
                            "artist" => "♪",
                            "photo" => "▣",
                            _ => "•",
                        };
                        theme::card()
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(format!("{icon}  {title}"));
                                    ui.label(
                                        egui::RichText::new(kind.clone()).weak().size(10.5),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button("Empty trash")
                                                .on_hover_text(
                                                    "Remove metadata for files that no longer exist",
                                                )
                                                .clicked()
                                            {
                                                ask_trash =
                                                    Some((key.clone(), title.clone()));
                                            }
                                            if ui
                                                .button("Analyze")
                                                .on_hover_text(
                                                    "Re-read metadata and generate credits",
                                                )
                                                .clicked()
                                            {
                                                action = Some((
                                                    key.clone(),
                                                    title.clone(),
                                                    "analyze".into(),
                                                ));
                                            }
                                            if ui
                                                .button("Force scan")
                                                .on_hover_text(
                                                    "Full rescan, ignoring file timestamps",
                                                )
                                                .clicked()
                                            {
                                                action = Some((
                                                    key.clone(),
                                                    title.clone(),
                                                    "force".into(),
                                                ));
                                            }
                                            if ui
                                                .button("Scan")
                                                .on_hover_text(
                                                    "Scan for new and changed files",
                                                )
                                                .clicked()
                                            {
                                                action = Some((
                                                    key.clone(),
                                                    title.clone(),
                                                    "refresh".into(),
                                                ));
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("SERVER PREFERENCES").size(11.0).weak(),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.prefs_filter)
                                .hint_text("Filter settings…")
                                .desired_width(200.0),
                        );
                        ui.checkbox(&mut self.prefs_advanced, "Advanced");
                        let dirty = dirty_changes(&prefs, &self.prefs_edits).len();
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let label = if dirty > 0 {
                                    format!(
                                        "Save {dirty} change{}",
                                        if dirty == 1 { "" } else { "s" }
                                    )
                                } else {
                                    "Save changes".to_string()
                                };
                                if ui
                                    .add_enabled(dirty > 0, egui::Button::new(label))
                                    .clicked()
                                {
                                    save = true;
                                }
                                if dirty > 0 && ui.button("Discard").clicked() {
                                    discard = true;
                                }
                            },
                        );
                    });

                    if let Some(err) = &self.prefs_err {
                        ui.add_space(4.0);
                        ui.colored_label(
                            egui::Color32::from_rgb(220, 100, 100),
                            format!("Settings: {err}"),
                        );
                    }

                    ui.add_space(6.0);
                    if self.prefs_loading {
                        ui.spinner();
                    } else if prefs.is_empty() {
                        ui.label(egui::RichText::new("No settings loaded.").weak());
                    } else {
                        let filter = self.prefs_filter.trim().to_lowercase();
                        let show_adv = self.prefs_advanced;
                        let mut groups: std::collections::BTreeMap<String, Vec<&Pref>> =
                            Default::default();
                        for p in &prefs {
                            if !show_adv && p.is_hidden_or_advanced() {
                                continue;
                            }
                            if !filter.is_empty() {
                                let hay = format!(
                                    "{} {} {}",
                                    p.key(),
                                    p.title(),
                                    p.summary.clone().unwrap_or_default()
                                )
                                .to_lowercase();
                                if !hay.contains(&filter) {
                                    continue;
                                }
                            }
                            let g = p
                                .group
                                .clone()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| "other".into());
                            groups.entry(g).or_default().push(p);
                        }
                        if groups.is_empty() {
                            ui.label(
                                egui::RichText::new("No matching settings.").weak(),
                            );
                        }
                        for (group, items) in groups {
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(group.to_uppercase())
                                    .size(10.5)
                                    .weak(),
                            );
                            for p in items {
                                draw_pref_row(ui, p, &mut self.prefs_edits);
                            }
                        }
                    }
                    ui.add_space(24.0);
                });
        });

        if reload {
            self.prefs_edits.clear();
            self.prefs_loaded = false;
        }
        if discard {
            self.prefs_edits.clear();
        }
        if save {
            self.save_prefs(ctx);
        }
        if let Some((key, title)) = ask_trash {
            self.pending_trash = Some((key, title));
        }
        if let Some((key, title, act)) = action {
            self.admin_action(key, title, &act, ctx);
        }

        if let Some((key, title)) = self.pending_trash.clone() {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Empty trash?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(format!(
                        "Permanently remove missing items from \u{201c}{title}\u{201d}?"
                    ));
                    ui.label(
                        egui::RichText::new("This cannot be undone.")
                            .weak()
                            .size(11.0),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Empty trash").clicked() {
                            confirm = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.pending_trash = None;
                self.admin_action(key, title, "emptyTrash", ctx);
            } else if cancel {
                self.pending_trash = None;
            }
        }
    }

    fn draw_player(&mut self, ctx: &egui::Context) {
        let mut back = false;
        let mut stop = false;
        let mut toggle = false;
        let mut seek_target: Option<f64> = None;
        let mut volume: Option<f64> = None;
        let mut muted: Option<bool> = None;
        let mut audio: Option<i64> = None;
        let mut subtitle: Option<String> = None;
        let mut quality_pick: Option<Quality> = None;
        let mut replay = false;

        let title = self
            .playing_item
            .as_ref()
            .map(|item| item.display_title())
            .unwrap_or_else(|| "Player".to_string());
        let media = self.player.media_title.clone();
        let tracks = self.player.tracks.clone();
        let duration = self.player.duration.max(1.0);
        let time = if self.seeking {
            self.seek_preview
        } else {
            self.player.time
        };
        let total = self.player.duration;
        let paused = self.player.paused;
        let ended = self.player.ended;
        let error = self.player.error.clone();
        let volume_value = self.player.volume;
        let muted_value = self.player.muted;
        let quality = self.quality;

        egui::TopBottomPanel::top("player_top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("← Back").clicked() {
                    back = true;
                }
                ui.label(egui::RichText::new(title.clone()).strong().size(15.0));
                if let Some(media) = media.clone() {
                    if media != title {
                        ui.label(egui::RichText::new(media).weak().size(11.0));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⏹ Stop").clicked() {
                        stop = true;
                    }
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("player_controls").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(fmt_clock(time));
                let mut value = time;
                let response =
                    ui.add(egui::Slider::new(&mut value, 0.0..=duration).show_value(false));
                if response.dragged() {
                    self.seeking = true;
                    self.seek_preview = value;
                }
                if response.drag_stopped() {
                    seek_target = Some(value);
                }
                ui.label(fmt_clock(total));
            });
            ui.horizontal(|ui| {
                if ui.button(if paused { "▶" } else { "⏸" }).clicked() {
                    toggle = true;
                }
                if ui.button("⏪ 10s").clicked() {
                    self.player.seek_rel(-10.0);
                }
                if ui.button("⏩ 30s").clicked() {
                    self.player.seek_rel(30.0);
                }
                ui.separator();
                let mut vol = volume_value;
                if ui
                    .add(egui::Slider::new(&mut vol, 0.0..=100.0).show_value(false))
                    .changed()
                {
                    volume = Some(vol);
                }
                if ui.button(if muted_value { "🔇" } else { "🔊" }).clicked() {
                    muted = Some(!muted_value);
                }
                ui.separator();

                let current_audio = tracks
                    .iter()
                    .find(|t| t.kind == "audio" && t.selected)
                    .map(|t| t.display())
                    .unwrap_or_else(|| "Audio".to_string());
                let audio_open = matches!(self.player_menu, Some(PlayerMenu::Audio));
                if ui
                    .selectable_label(audio_open, format!("Audio: {current_audio}"))
                    .clicked()
                {
                    self.player_menu = if audio_open {
                        None
                    } else {
                        Some(PlayerMenu::Audio)
                    };
                }

                let current_sub = tracks
                    .iter()
                    .find(|t| t.kind == "sub" && t.selected)
                    .map(|t| t.display())
                    .unwrap_or_else(|| "Off".to_string());
                let subs_open = matches!(self.player_menu, Some(PlayerMenu::Subs));
                if ui
                    .selectable_label(subs_open, format!("Subs: {current_sub}"))
                    .clicked()
                {
                    self.player_menu = if subs_open {
                        None
                    } else {
                        Some(PlayerMenu::Subs)
                    };
                }

                let quality_open = matches!(self.player_menu, Some(PlayerMenu::Quality));
                if ui
                    .selectable_label(quality_open, format!("Quality: {}", quality.label()))
                    .clicked()
                {
                    self.player_menu = if quality_open {
                        None
                    } else {
                        Some(PlayerMenu::Quality)
                    };
                }

                ui.label(
                    egui::RichText::new(if quality == Quality::Direct {
                        "DIRECT"
                    } else {
                        "TRANSCODE"
                    })
                    .weak()
                    .size(10.5),
                );

                if ended && ui.button("↻ Replay").clicked() {
                    replay = true;
                }
            });
            if let Some(err) = error.clone() {
                ui.colored_label(egui::Color32::from_rgb(220, 100, 100), err);
            }
            if let Some(menu) = self.player_menu {
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(theme::ELEVATED)
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                            match menu {
                                PlayerMenu::Audio => {
                                    for track in tracks.iter().filter(|t| t.kind == "audio") {
                                        if ui
                                            .selectable_label(track.selected, track.display())
                                            .clicked()
                                        {
                                            audio = Some(track.id);
                                            self.player_menu = None;
                                        }
                                    }
                                }
                                PlayerMenu::Subs => {
                                    let none_selected = !tracks
                                        .iter()
                                        .any(|t| t.kind == "sub" && t.selected);
                                    if ui.selectable_label(none_selected, "Off").clicked() {
                                        subtitle = Some("no".to_string());
                                        self.player_menu = None;
                                    }
                                    if ui.button("Auto").clicked() {
                                        subtitle = Some("auto".to_string());
                                        self.player_menu = None;
                                    }
                                    for track in tracks.iter().filter(|t| t.kind == "sub") {
                                        if ui
                                            .selectable_label(track.selected, track.display())
                                            .clicked()
                                        {
                                            subtitle = Some(track.id.to_string());
                                            self.player_menu = None;
                                        }
                                    }
                                }
                                PlayerMenu::Quality => {
                                    for option in Quality::options() {
                                        if ui
                                            .selectable_label(option == quality, option.label())
                                            .clicked()
                                        {
                                            quality_pick = Some(option);
                                            self.player_menu = None;
                                        }
                                    }
                                }
                            }
                        });
                    });
            }
            ui.add_space(4.0);
        });

        let mut video_rect: Option<egui::Rect> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
            .show(ctx, |ui| {
                video_rect = Some(ui.available_rect_before_wrap());
            });
        if let Some(rect) = video_rect {
            let ppp = ctx.pixels_per_point();
            self.player
                .set_rect(ppp, rect.min.x, rect.min.y, rect.width(), rect.height());
        }

        if back {
            self.stop_and_leave_player();
            return;
        }
        if stop {
            self.player.stop();
        }
        if toggle {
            self.player.set_paused(!paused);
        }
        if let Some(target) = seek_target {
            self.player.seek_abs(target);
            self.seeking = false;
        }
        if let Some(value) = volume {
            self.player.set_volume(value);
        }
        if let Some(value) = muted {
            self.player.set_muted(value);
        }
        if let Some(id) = audio {
            self.player.set_aid(id);
        }
        if let Some(sid) = subtitle {
            self.player.set_sid(&sid);
        }
        if let Some(option) = quality_pick {
            self.set_quality(option, ctx);
        }
        if replay {
            self.player.ended = false;
            self.player.error = None;
            self.player.seek_abs(0.0);
            self.player.set_paused(false);
        }
    }

    fn draw_modals(&mut self, ctx: &egui::Context) {
        if let Some(mut form) = self.edit_form.take() {
            let mut save = false;
            let mut cancel = false;
            egui::Window::new("Edit metadata")
                .collapsible(false)
                .default_width(480.0)
                .show(ctx, |ui| {
                    for (param, _orig, current) in form.fields.iter_mut() {
                        ui.label(param_label(param.as_str()));
                        if param.as_str() == "summary" {
                            ui.add(
                                egui::TextEdit::multiline(current)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY),
                            );
                        } else {
                            ui.add(
                                egui::TextEdit::singleline(current)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        ui.add_space(2.0);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            save = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if save {
                let changes: Vec<(String, String)> = form
                    .fields
                    .iter()
                    .filter(|(_, orig, cur)| orig != cur)
                    .map(|(p, _, cur)| (p.clone(), cur.clone()))
                    .collect();
                if changes.is_empty() {
                    self.toast("No metadata changes", ctx);
                } else {
                    self.action_save_metadata(form.key.clone(), changes, ctx);
                }
            } else if !cancel {
                self.edit_form = Some(form);
            }
        }

        if let Some((item, mut title)) = self.new_playlist.take() {
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("New playlist")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Playlist name");
                    ui.add(
                        egui::TextEdit::singleline(&mut title).desired_width(300.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Create & add").clicked() {
                            create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if create && !title.trim().is_empty() {
                self.action_new_playlist(title.trim().to_string(), item, ctx);
            } else if !cancel {
                self.new_playlist = Some((item, title));
            }
        }

        if let Some((section, plex_type, mut title)) = self.new_collection.take() {
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("New collection")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Collection name");
                    ui.add(
                        egui::TextEdit::singleline(&mut title).desired_width(300.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Create").clicked() {
                            create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if create && !title.trim().is_empty() {
                self.action_new_collection(section, plex_type, title.trim().to_string(), ctx);
            } else if !cancel {
                self.new_collection = Some((section, plex_type, title));
            }
        }

        if let Some(pd) = self.pending_delete.take() {
            let mut remove = false;
            let mut cancel = false;
            let noun = if pd.playlist { "playlist" } else { "collection" };
            egui::Window::new(format!("Delete {noun}?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(format!("Delete \u{201c}{}\u{201d}?", pd.title));
                    ui.label(
                        egui::RichText::new("This cannot be undone.")
                            .weak()
                            .size(11.0),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            remove = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if remove {
                if pd.playlist {
                    self.action_delete_playlist(pd.id, ctx);
                } else {
                    self.action_delete_collection(pd.id, ctx);
                }
            } else if !cancel {
                self.pending_delete = Some(pd);
            }
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = self.toast.clone() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now - at > 6.0 {
            self.toast = None;
            return;
        }
        let mut dismiss = false;
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(120),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(text.clone())
                                    .size(12.0)
                                    .color(theme::TEXT),
                            );
                            if ui.add(egui::Button::new("✕").frame(false)).clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });
        if dismiss {
            self.toast = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg, ctx);
        }

        if self.player.poll() {
            // mpv emits time-pos frequently; coalesce into ~30 fps UI updates.
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }

        if matches!(self.screen, Screen::Player) {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.stop_and_leave_player();
            } else if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                let paused = !self.player.paused;
                self.player.set_paused(paused);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            self.draw_player(ctx);
            self.draw_toast(ctx);
            return;
        }
        self.player.hide();

        self.draw_top_bar(ctx);

        if !matches!(self.status, Status::Ready) {
            self.draw_connect_screen(ctx);
            self.draw_toast(ctx);
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.selected_key.is_some() {
                self.selected_key = None;
                self.detail = None;
            } else if self.search_results.is_some() {
                self.search.clear();
                self.search_results = None;
            } else if !matches!(self.screen, Screen::Browse) {
                self.screen = Screen::Browse;
            } else if self.nav.len() > 1 {
                let i = self.nav.len() - 2;
                self.pop_to(i, false);
            }
        }

        if matches!(self.screen, Screen::Dashboard) {
            let now = ctx.input(|i| i.time);
            if self.auto_refresh && now - self.sessions_at > 2.0 && !self.sessions_loading {
                self.refresh_sessions(now);
            }
            if !self.recent_fetched && !self.recent_loading {
                self.refresh_recent();
            }
            if now - self.stats_last >= 1.0 {
                self.stats_last = now;
                let bandwidth = self
                    .sessions
                    .iter()
                    .filter_map(|session| session.session.bandwidth)
                    .sum::<u64>() as f32
                    / 1000.0;
                let (cpu, mem) = self.stats_monitor.sample();
                self.stats_history.push(
                    now,
                    stats::Sample {
                        bandwidth_mbps: bandwidth,
                        cpu_pct: cpu,
                        mem_mb: mem,
                    },
                );
                self.stats_history.prune(now, 120.0);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }

        if matches!(self.screen, Screen::Admin)
            && !self.prefs_loaded
            && !self.prefs_loading
        {
            self.load_prefs();
        }

        self.draw_sidebar(ctx);
        self.draw_detail(ctx);
        match self.screen {
            Screen::Dashboard => self.draw_dashboard(ctx),
            Screen::Admin => self.draw_admin(ctx),
            Screen::Browse => self.draw_browse(ctx),
            Screen::Player => {}
        }
        self.draw_modals(ctx);
        self.draw_toast(ctx);
    }
}

// -------------------------------------------------------------------- helpers

fn fmt_duration(ms: u64) -> String {
    let total_secs = ms / 1000;
    let total_min = total_secs / 60;
    let h = total_min / 60;
    let m = total_min % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if total_min > 0 {
        format!("{m}m")
    } else {
        format!("{total_secs}s")
    }
}

fn fmt_clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn fmt_bw(kbps: u64) -> String {
    if kbps >= 1000 {
        format!("{:.1} Mbps", kbps as f64 / 1000.0)
    } else {
        format!("{kbps} kbps")
    }
}

fn session_subtitle(s: &NowPlaying) -> Option<String> {
    match s.kind.as_deref() {
        Some("episode") => {
            let show = s.grandparent_title.clone().unwrap_or_default();
            match (s.parent_index, s.index) {
                (Some(season), Some(ep)) => Some(format!("{show} · S{season:02}E{ep:02}")),
                _ => Some(show).filter(|x| !x.is_empty()),
            }
        }
        _ => s.year.map(|y| y.to_string()),
    }
}

fn chip(ui: &mut egui::Ui, label: &str, value: &str) {
    theme::stat(ui, label, value);
}

fn card_meta(it: &Item) -> Option<String> {
    let plural = |n: u64, s: &str| format!("{n} {s}{}", if n == 1 { "" } else { "s" });
    match it.kind.as_deref() {
        Some("show") => it.child_count.map(|n| plural(n, "season")),
        Some("season") => it.leaf_count.map(|n| plural(n, "episode")),
        Some("artist") => it.child_count.map(|n| plural(n, "album")),
        Some("album") => it.leaf_count.map(|n| plural(n, "track")),
        Some("photoalbum") => it.leaf_count.map(|n| plural(n, "photo")),
        Some("episode") | Some("track") => it.duration.map(fmt_duration),
        _ => it.year.map(|y| y.to_string()),
    }
}

fn param_label(param: &str) -> &'static str {
    match param {
        "title" => "Title",
        "titleSort" => "Sort title",
        "summary" => "Summary",
        "year" => "Year",
        "contentRating" => "Content rating",
        "studio" => "Studio",
        _ => "Value",
    }
}

fn truthy_str(v: Option<&str>) -> bool {
    matches!(
        v.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

fn dirty_changes(prefs: &[Pref], edits: &HashMap<String, String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (id, value) in edits {
        let current = prefs
            .iter()
            .find(|p| p.id.as_deref() == Some(id.as_str()))
            .map(|p| p.val());
        if current.as_deref() != Some(value.as_str()) {
            out.push((id.clone(), value.clone()));
        }
    }
    out
}

fn draw_pref_row(ui: &mut egui::Ui, p: &Pref, edits: &mut HashMap<String, String>) {
    let id = p.key();
    let value = edits.get(&id).cloned().unwrap_or_else(|| p.val());
    let dirty = edits.get(&id).map(|v| v != &p.val()).unwrap_or(false);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(300.0, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let mut rt = egui::RichText::new(p.title()).size(12.5);
                if dirty {
                    rt = rt.color(egui::Color32::from_rgb(230, 180, 60));
                }
                ui.add(egui::Label::new(rt).truncate());
            },
        );
        if p.is_bool() {
            let mut checked = truthy_str(Some(&value));
            if ui.checkbox(&mut checked, "").changed() {
                edits.insert(id.clone(), if checked { "1".into() } else { "0".into() });
            }
        } else {
            let mut text = value.clone();
            let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(240.0));
            if resp.changed() {
                edits.insert(id.clone(), text);
            }
        }
        if let Some(summary) = p.summary.clone().filter(|s| !s.is_empty()) {
            ui.label(egui::RichText::new("ⓘ").weak().size(11.0))
                .on_hover_text(summary);
        }
        if dirty {
            ui.label(
                egui::RichText::new("●")
                    .color(egui::Color32::from_rgb(230, 180, 60))
                    .size(9.0),
            );
        }
    });
}

fn detect_local_token() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey("Software\\Plex, Inc.\\Plex Media Server")
        .ok()?;
    let token: String = key.get_value("PlexOnlineToken").ok()?;
    let token = token.trim().to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}
