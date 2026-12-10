//! Embedded mpv playback.
//!
//! mpv renders into a native child window of the app, driven over mpv's JSON
//! IPC (a named pipe). That keeps decoding, subtitle rendering and track
//! switching inside mpv while egui keeps ownership of the surrounding UI.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EnumChildWindows, EnumWindows, FindWindowW, GetWindowTextW,
    GetWindowThreadProcessId, MoveWindow, ShowWindow, SW_HIDE, SW_SHOW, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    Direct,
    Transcode { kbps: u32, w: u32, h: u32 },
}

impl Quality {
    pub fn options() -> [Quality; 5] {
        [
            Quality::Direct,
            Quality::Transcode {
                kbps: 8000,
                w: 1920,
                h: 1080,
            },
            Quality::Transcode {
                kbps: 4000,
                w: 1280,
                h: 720,
            },
            Quality::Transcode {
                kbps: 2000,
                w: 1280,
                h: 720,
            },
            Quality::Transcode {
                kbps: 1000,
                w: 720,
                h: 480,
            },
        ]
    }

    pub fn label(self) -> String {
        match self {
            Quality::Direct => "Direct play".to_string(),
            Quality::Transcode { kbps, w, h } => {
                format!("{:.0} Mbps · {w}×{h}", kbps as f64 / 1000.0)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub selected: bool,
}

impl Track {
    pub fn display(&self) -> String {
        let mut parts = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.lang.is_empty() {
            parts.push(self.lang.clone());
        }
        if !self.codec.is_empty() {
            parts.push(self.codec.clone());
        }
        if parts.is_empty() {
            format!("#{}", self.id)
        } else {
            parts.join(" · ")
        }
    }
}

fn log(message: &str) {
    let path = std::env::temp_dir().join("lynx_player.log");
    // Keep the debug log bounded so long sessions cannot grow it forever.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 1_000_000 {
            let _ = std::fs::remove_file(&path);
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

pub struct Player {
    parent: isize,
    child: isize,
    visible: bool,
    rect: (i32, i32, i32, i32),
    process: Option<Child>,
    exec: Option<PathBuf>,
    ipc_path: String,
    ipc_tx: Option<Sender<String>>,
    ipc_ready: Arc<AtomicBool>,
    ipc_done: Arc<AtomicBool>,
    events: Receiver<Value>,
    event_tx: Sender<Value>,

    pub tracks: Vec<Track>,
    pub time: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub ended: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub media_title: Option<String>,
    started_logged: bool,
    pending_seek: f64,
}

impl Player {
    pub fn new() -> Self {
        let (event_tx, events) = channel();
        Self {
            parent: 0,
            child: 0,
            visible: false,
            rect: (0, 0, 0, 0),
            process: None,
            exec: find_mpv(),
            ipc_path: format!("\\\\.\\pipe\\lynx-mpv-{}", std::process::id()),
            ipc_tx: None,
            ipc_ready: Arc::new(AtomicBool::new(false)),
            ipc_done: Arc::new(AtomicBool::new(false)),
            events,
            event_tx,
            tracks: Vec::new(),
            time: 0.0,
            duration: 0.0,
            paused: false,
            volume: 100.0,
            muted: false,
            ended: false,
            loaded: false,
            error: None,
            media_title: None,
            started_logged: false,
            pending_seek: 0.0,
        }
    }

    pub fn available(&self) -> bool {
        self.exec.is_some()
    }

    /// Create the child window and start mpv if it is not running yet.
    pub fn ensure(&mut self) -> Result<(), String> {
        if self.process.is_some() {
            let alive = {
                let process = self.process.as_mut().unwrap();
                match process.try_wait() {
                    Ok(None) => true,
                    Ok(Some(status)) => {
                        log(&format!("mpv exited: {status}"));
                        false
                    }
                    Err(e) => {
                        log(&format!("mpv wait failed: {e}"));
                        false
                    }
                }
            };
            if alive {
                // If the IPC connect thread already gave up, retry instead of
                // silently sending commands into a dropped channel forever.
                if !self.ipc_ready.load(Ordering::SeqCst) && self.ipc_done.load(Ordering::SeqCst) {
                    self.connect_ipc();
                }
                return Ok(());
            }
            // mpv died; reset and restart it below.
            self.process = None;
            self.ipc_tx = None;
            self.ipc_ready = Arc::new(AtomicBool::new(false));
            self.ipc_done = Arc::new(AtomicBool::new(false));
            self.loaded = false;
            self.ended = false;
            self.tracks.clear();
            self.error = Some("mpv exited; restarting".to_string());
        }
        let exec = self.exec.clone().ok_or_else(|| {
            "mpv not found — install it with: winget install mpv-player.mpv-CI.MSVC".to_string()
        })?;

        if self.child == 0 {
            unsafe {
                let mut parent = find_parent_window();
                if parent.is_null() {
                    let title = wide("Lynx");
                    parent = FindWindowW(std::ptr::null(), title.as_ptr());
                }
                if parent.is_null() {
                    return Err("Could not find the application window".into());
                }
                self.parent = parent as isize;
                log(&format!("parent hwnd {:#x}", parent as isize));

                let class = wide("STATIC");
                let empty = wide("");
                let child = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    empty.as_ptr(),
                    WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                    0,
                    0,
                    16,
                    16,
                    parent,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                if child.is_null() {
                    return Err("Could not create the video window".into());
                }
                self.child = child as isize;
                MoveWindow(child, 0, 0, 640, 360, 1);
                log(&format!("child window {:#x} created", child as isize));
            }
        }

        let stderr = std::fs::File::create(std::env::temp_dir().join("lynx_mpv.log")).ok();

        let mut cmd = Command::new(&exec);
        cmd.arg(format!("--wid={}", self.child))
            .arg("--no-config")
            .arg("--idle=yes")
            .arg("--force-window=yes")
            .arg("--no-osc")
            .arg("--no-osd-bar")
            .arg("--input-default-bindings=no")
            .arg("--input-vo-keyboard=no")
            .arg("--keep-open=no")
            .arg("--hwdec=auto")
            .arg("--msg-level=all=info")
            .arg("--volume=100")
            .arg(format!("--input-ipc-server={}", self.ipc_path))
            .stdout(Stdio::null())
            .stderr(match stderr {
                Some(file) => Stdio::from(file),
                None => Stdio::null(),
            });

        log(&format!("spawning mpv: {}", exec.display()));
        let child = cmd
            .spawn()
            .map_err(|e| format!("Could not start mpv: {e}"))?;
        log(&format!("mpv pid {}", child.id()));
        self.process = Some(child);
        self.connect_ipc();
        Ok(())
    }

    fn connect_ipc(&mut self) {
        let (cmd_tx, cmd_rx) = channel::<String>();
        self.ipc_tx = Some(cmd_tx);
        let ready = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        self.ipc_ready = ready.clone();
        self.ipc_done = done.clone();
        let path = self.ipc_path.clone();
        let evt = self.event_tx.clone();

        std::thread::spawn(move || {
            let mut file = None;
            for _ in 0..240 {
                if let Ok(f) = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path)
                {
                    file = Some(f);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let Some(file) = file else {
                log("IPC connect timed out");
                done.store(true, Ordering::SeqCst);
                return;
            };
            log("IPC connected");

            if let Ok(reader_file) = file.try_clone() {
                let evt = evt.clone();
                std::thread::spawn(move || {
                    let reader = BufReader::new(reader_file);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Ok(value) = serde_json::from_str::<Value>(&line) {
                            if evt.send(value).is_err() {
                                break;
                            }
                        }
                    }
                });
            }

            let mut writer = file;
            let observe = [
                json!({"command": ["observe_property", 1, "track-list"]}),
                json!({"command": ["observe_property", 2, "time-pos"]}),
                json!({"command": ["observe_property", 3, "duration"]}),
                json!({"command": ["observe_property", 4, "pause"]}),
                json!({"command": ["observe_property", 5, "volume"]}),
                json!({"command": ["observe_property", 6, "mute"]}),
                json!({"command": ["observe_property", 7, "media-title"]}),
                json!({"command": ["observe_property", 8, "eof-reached"]}),
            ];
            for command in observe {
                if let Err(e) = writeln!(writer, "{command}") {
                    log(&format!("ipc write failed (observe): {e}"));
                    done.store(true, Ordering::SeqCst);
                    return;
                }
            }
            ready.store(true, Ordering::SeqCst);
            while let Ok(line) = cmd_rx.recv() {
                let shown: String = line
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect();
                log(&format!("ipc > {shown}"));
                if let Err(e) = writeln!(writer, "{line}") {
                    log(&format!("ipc write failed: {e}"));
                    break;
                }
            }
            done.store(true, Ordering::SeqCst);
        });
    }

    /// Drain mpv events. Returns true when any state changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if self.process.is_some()
            && self.ipc_done.load(Ordering::SeqCst)
            && !self.ipc_ready.load(Ordering::SeqCst)
            && self.error.is_none()
        {
            self.error = Some("mpv IPC failed to connect".to_string());
            changed = true;
        }
        while let Ok(value) = self.events.try_recv() {
            changed = true;
            if let Some(err) = value.get("error").and_then(|e| e.as_str()) {
                if err != "success" {
                    log(&format!("ipc error reply: {}", redact(&value.to_string())));
                }
            }
            match value.get("event").and_then(|e| e.as_str()) {
                Some("property-change") => {
                    let name = value.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    let data = value.get("data").cloned().unwrap_or(Value::Null);
                    match name {
                        "track-list" => self.tracks = parse_tracks(&data),
                        "time-pos" => {
                            if let Some(t) = data.as_f64() {
                                self.time = t;
                                if !self.started_logged && t > 0.5 {
                                    log("playback advancing");
                                    self.started_logged = true;
                                }
                            }
                        }
                        "duration" => {
                            if let Some(d) = data.as_f64() {
                                self.duration = d;
                            }
                        }
                        "pause" => {
                            if let Some(p) = data.as_bool() {
                                self.paused = p;
                            }
                        }
                        "volume" => {
                            if let Some(v) = data.as_f64() {
                                self.volume = v;
                            }
                        }
                        "mute" => {
                            if let Some(m) = data.as_bool() {
                                self.muted = m;
                            }
                        }
                        "media-title" => {
                            self.media_title = data.as_str().map(|s| s.to_string());
                        }
                        "eof-reached" => {
                            self.ended = data.as_bool().unwrap_or(false);
                        }
                        _ => {}
                    }
                }
                Some("end-file") => {
                    let reason = value.get("reason").and_then(|r| r.as_str()).unwrap_or("");
                    log(&format!("end-file reason={reason}"));
                    if reason == "error" {
                        let message = value
                            .get("file_error")
                            .and_then(|e| e.as_str())
                            .or_else(|| value.get("error").and_then(|e| e.as_str()))
                            .unwrap_or("playback failed");
                        log(&format!("mpv error: {}", redact(message)));
                        self.error = Some(message.to_string());
                    }
                    if reason == "eof" {
                        self.ended = true;
                    }
                    self.loaded = false;
                }
                Some("file-loaded") => {
                    log("file-loaded");
                    self.loaded = true;
                    self.error = None;
                    if self.pending_seek > 1.0 {
                        let target = self.pending_seek;
                        self.pending_seek = 0.0;
                        self.send(json!({"command": ["seek", target, "absolute"]}));
                        log(&format!("seek resume {target:.1}"));
                    }
                }
                _ => {}
            }
        }
        changed
    }

    fn send(&mut self, value: Value) {
        if let Some(tx) = &self.ipc_tx {
            let _ = tx.send(value.to_string());
        }
    }

    pub fn load(&mut self, url: &str, start_secs: f64) {
        self.error = None;
        self.ended = false;
        self.loaded = false;
        self.started_logged = false;
        self.pending_seek = start_secs;
        self.time = start_secs;
        let shown = url.split('?').next().unwrap_or(url);
        log(&format!("load {shown} start={start_secs:.1}"));
        let args = vec![json!("loadfile"), json!(url), json!("replace")];
        self.send(json!({ "command": args }));
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.send(json!({"command": ["set_property", "pause", paused]}));
    }

    pub fn seek_abs(&mut self, seconds: f64) {
        self.send(json!({"command": ["seek", seconds, "absolute"]}));
    }

    pub fn seek_rel(&mut self, seconds: f64) {
        self.send(json!({"command": ["seek", seconds, "relative"]}));
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.send(json!({"command": ["set_property", "volume", volume]}));
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.send(json!({"command": ["set_property", "mute", muted]}));
    }

    pub fn set_aid(&mut self, id: i64) {
        self.send(json!({"command": ["set_property", "aid", id]}));
    }

    /// `sid` accepts a track id, "no" or "auto".
    pub fn set_sid(&mut self, sid: &str) {
        self.send(json!({"command": ["set_property", "sid", sid]}));
    }

    pub fn stop(&mut self) {
        self.send(json!({"command": ["stop"]}));
        self.ended = true;
        self.time = 0.0;
    }

    /// Position and show the video surface (egui points -> physical pixels).
    pub fn set_rect(&mut self, ppp: f32, x: f32, y: f32, w: f32, h: f32) {
        if self.child == 0 {
            return;
        }
        let rect = (
            (x * ppp).round() as i32,
            (y * ppp).round() as i32,
            (w * ppp).round().max(2.0) as i32,
            (h * ppp).round().max(2.0) as i32,
        );
        if rect != self.rect {
            self.rect = rect;
            unsafe {
                MoveWindow(as_hwnd(self.child), rect.0, rect.1, rect.2, rect.3, 1);
                let mut size = (rect.2, rect.3);
                EnumChildWindows(
                    as_hwnd(self.child),
                    Some(resize_child_window),
                    &mut size as *mut (i32, i32) as LPARAM,
                );
            }
        }
        if !self.visible {
            unsafe {
                ShowWindow(as_hwnd(self.child), SW_SHOW);
            }
            self.visible = true;
        }
    }

    pub fn hide(&mut self) {
        if self.visible && self.child != 0 {
            unsafe {
                ShowWindow(as_hwnd(self.child), SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn shutdown(&mut self) {
        self.send(json!({"command": ["quit"]}));
        if let Some(mut process) = self.process.take() {
            std::thread::sleep(Duration::from_millis(150));
            let _ = process.kill();
            let _ = process.wait();
        }
        // mpv's own log can contain stream URLs (with tokens); don't keep it.
        let _ = std::fs::remove_file(std::env::temp_dir().join("lynx_mpv.log"));
        if self.child != 0 {
            unsafe {
                DestroyWindow(as_hwnd(self.child));
            }
            self.child = 0;
        }
        self.ipc_tx = None;
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

unsafe extern "system" fn resize_child_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let (w, h) = *(lparam as *const (i32, i32));
    MoveWindow(hwnd, 0, 0, w, h, 1);
    1
}

fn parse_tracks(data: &Value) -> Vec<Track> {
    let mut tracks = Vec::new();
    let Some(items) = data.as_array() else {
        return tracks;
    };
    for item in items {
        let kind = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if kind != "audio" && kind != "sub" {
            continue;
        }
        tracks.push(Track {
            id: item.get("id").and_then(|i| i.as_i64()).unwrap_or(0),
            kind: kind.to_string(),
            title: item
                .get("title")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string(),
            lang: item
                .get("lang")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string(),
            codec: item
                .get("codec")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string(),
            selected: item
                .get("selected")
                .and_then(|s| s.as_bool())
                .unwrap_or(false),
        });
    }
    tracks
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Mask the value of any `X-Plex-Token=...` query parameter before logging.
fn redact(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(pos) = rest.find("X-Plex-Token=") {
        let (before, after) = rest.split_at(pos);
        out.push_str(before);
        out.push_str("X-Plex-Token=***");
        let value = &after["X-Plex-Token=".len()..];
        let end = value
            .find(&['&', ' ', '"', '\n', '\\'][..])
            .unwrap_or(value.len());
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

fn as_hwnd(value: isize) -> HWND {
    value as HWND
}

/// Find this process's own top-level "Lynx" window (PID-checked, unlike a
/// plain title search which can match another instance or app).
fn find_parent_window() -> HWND {
    let mut found: HWND = std::ptr::null_mut();
    unsafe {
        let _ = EnumWindows(Some(find_lynx_window), &mut found as *mut HWND as LPARAM);
    }
    found
}

unsafe extern "system" fn find_lynx_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != std::process::id() {
        return 1;
    }
    let mut buf = [0u16; 64];
    let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if len <= 0 {
        return 1;
    }
    if String::from_utf16_lossy(&buf[..len as usize]) == "Lynx" {
        *(lparam as *mut HWND) = hwnd;
        0
    } else {
        1
    }
}

/// Locate mpv.exe (PATH, common install dirs, winget package cache).
pub fn find_mpv() -> Option<PathBuf> {
    // Prefer the copy bundled with the app (`{app}\mpv\mpv.exe`).
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [dir.join("mpv").join("mpv.exe"), dir.join("mpv.exe")] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("mpv.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\mpv\mpv.exe"),
        PathBuf::from(r"C:\Program Files (x86)\mpv\mpv.exe"),
    ];

    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local);
        candidates.push(
            base.join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("mpv.exe"),
        );
        candidates.push(base.join("Programs").join("mpv").join("mpv.exe"));

        let packages = base.join("Microsoft").join("WinGet").join("Packages");
        if let Ok(entries) = std::fs::read_dir(&packages) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if !name.contains("mpv") {
                    continue;
                }
                let dir = entry.path();
                candidates.push(dir.join("mpv.exe"));
                if let Ok(inner) = std::fs::read_dir(&dir) {
                    for sub in inner.flatten() {
                        candidates.push(sub.path().join("mpv.exe"));
                    }
                }
            }
        }
    }

    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_masks_token_values() {
        let out = redact("GET /x?X-Plex-Token=secret123&foo=bar end");
        assert!(out.contains("X-Plex-Token=***"), "{out}");
        assert!(!out.contains("secret123"), "{out}");
        assert!(out.contains("foo=bar"), "{out}");
    }

    #[test]
    fn parse_tracks_filters_and_reads() {
        let data = json!([
            {"id": 1, "type": "video", "title": "movie"},
            {"id": 2, "type": "audio", "title": "English", "lang": "eng", "codec": "aac", "selected": true},
            {"id": 3, "type": "sub", "title": "CC", "selected": false},
        ]);
        let tracks = parse_tracks(&data);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].kind, "audio");
        assert!(tracks[0].selected);
        assert_eq!(tracks[1].kind, "sub");
        assert!(!tracks[1].selected);
    }
}
