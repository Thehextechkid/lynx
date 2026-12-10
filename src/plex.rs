//! Plex Media Server HTTP API.
//!
//! The API is unofficial but stable. We talk JSON (`Accept: application/json`)
//! and authenticate with `X-Plex-Token`. Plex is inconsistent about whether
//! numeric ids come back as strings or numbers, so every scalar goes through a
//! tolerant deserializer.

#![allow(dead_code)]

use serde::{Deserialize, Deserializer};
use std::io::Read as _;
use std::time::Duration;

/// Sort menu offered for library roots. Plex sort syntax: `field` or `field:desc`.
pub const SORTS: [(&str, &str); 5] = [
    ("Title A–Z", "titleSort"),
    ("Recently added", "addedAt:desc"),
    ("Year (newest)", "year:desc"),
    ("Rating", "audienceRating:desc"),
    ("Recently released", "originallyAvailableAt:desc"),
];

#[derive(Debug, Clone)]
pub struct Client {
    pub base: String,
    pub token: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Info {
    #[serde(default, deserialize_with = "de_opt_str", rename = "friendlyName")]
    pub friendly_name: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub version: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "machineIdentifier")]
    pub machine_identifier: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub claimed: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "platform")]
    pub platform: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "platformVersion")]
    pub platform_version: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Section {
    #[serde(default, deserialize_with = "de_opt_str")]
    pub key: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "type")]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub language: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub uuid: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Part {
    #[serde(default, deserialize_with = "de_opt_str")]
    pub id: Option<String>,
    /// Stream path, e.g. `/library/parts/1234/1699999999/file.mkv`.
    #[serde(default, deserialize_with = "de_opt_str")]
    pub key: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub size: Option<u64>,
    #[serde(default)]
    pub container: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Media {
    #[serde(default, deserialize_with = "de_opt_str")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub bitrate: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "videoResolution")]
    pub video_resolution: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub container: Option<String>,
    #[serde(default, rename = "Part")]
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Item {
    #[serde(default, deserialize_with = "de_opt_str", rename = "ratingKey")]
    pub rating_key: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub key: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, rename = "titleSort")]
    pub title_sort: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub year: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub duration: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "viewOffset")]
    pub view_offset: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "viewCount")]
    pub view_count: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub thumb: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub art: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "parentThumb")]
    pub parent_thumb: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "grandparentThumb")]
    pub grandparent_thumb: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "parentRatingKey")]
    pub parent_rating_key: Option<String>,
    #[serde(
        default,
        deserialize_with = "de_opt_str",
        rename = "grandparentRatingKey"
    )]
    pub grandparent_rating_key: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub composite: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "librarySectionID")]
    pub library_section_id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "playlistType")]
    pub playlist_type: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub smart: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "contentRating")]
    pub content_rating: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub studio: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub index: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "parentIndex")]
    pub parent_index: Option<u64>,
    #[serde(default)]
    pub parent_title: Option<String>,
    #[serde(default)]
    pub grandparent_title: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "childCount")]
    pub child_count: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "leafCount")]
    pub leaf_count: Option<u64>,
    #[serde(default, rename = "Media")]
    pub media: Vec<Media>,
}

impl Item {
    pub fn display_title(&self) -> String {
        self.title.clone().unwrap_or_else(|| "(untitled)".into())
    }

    /// Best available artwork path (episodes often inherit the show's art).
    pub fn poster_path(&self) -> Option<String> {
        self.thumb
            .clone()
            .or_else(|| self.grandparent_thumb.clone())
            .or_else(|| self.parent_thumb.clone())
            .or_else(|| self.composite.clone())
    }

    /// Context line: "Show · S01E02" for episodes, "Artist · Album" for tracks.
    pub fn subtitle(&self) -> Option<String> {
        match self.kind.as_deref() {
            Some("episode") => {
                let show = self.grandparent_title.as_deref().unwrap_or("");
                match (self.parent_index, self.index) {
                    (Some(s), Some(e)) if !show.is_empty() => {
                        Some(format!("{show} · S{s:02}E{e:02}"))
                    }
                    (Some(s), Some(e)) => Some(format!("S{s:02}E{e:02}")),
                    _ => self.parent_title.clone(),
                }
            }
            Some("track") => match (&self.grandparent_title, &self.parent_title) {
                (Some(artist), Some(album)) => Some(format!("{artist} · {album}")),
                (Some(artist), None) => Some(artist.clone()),
                _ => self.parent_title.clone(),
            },
            Some("season") => self.parent_title.clone(),
            Some("album") => self.grandparent_title.clone(),
            _ => None,
        }
    }

    pub fn progress(&self) -> Option<f32> {
        match (self.view_offset, self.duration) {
            (Some(off), Some(dur)) if dur > 0 && off > 0 => {
                Some((off as f32 / dur as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }
}

// ------------------------------------------------------------------- sessions

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NowPlayingUser {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NowPlayingPlayer {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub product: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "local")]
    pub is_local: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "machineIdentifier")]
    pub machine_identifier: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NowPlayingSession {
    #[serde(default, deserialize_with = "de_opt_str")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub bandwidth: Option<u64>,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TranscodeSession {
    #[serde(default, rename = "videoDecision")]
    pub video_decision: Option<String>,
    #[serde(default, rename = "audioDecision")]
    pub audio_decision: Option<String>,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub throttled: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NowPlaying {
    #[serde(default, deserialize_with = "de_opt_str", rename = "ratingKey")]
    pub rating_key: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str", rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub grandparent_title: Option<String>,
    #[serde(default)]
    pub parent_title: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub index: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "parentIndex")]
    pub parent_index: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub thumb: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub art: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64", rename = "viewOffset")]
    pub view_offset: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub duration: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub year: Option<u64>,
    #[serde(default, rename = "User")]
    pub user: NowPlayingUser,
    #[serde(default, rename = "Player")]
    pub player: NowPlayingPlayer,
    #[serde(default, rename = "Session")]
    pub session: NowPlayingSession,
    #[serde(default, rename = "TranscodeSession")]
    pub transcode_session: TranscodeSession,
}

// --------------------------------------------------------------------- prefs

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Pref {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub default: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub value: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub hidden: Option<String>,
    #[serde(default, deserialize_with = "de_opt_str")]
    pub advanced: Option<String>,
}

impl Pref {
    pub fn key(&self) -> String {
        self.id.clone().unwrap_or_default()
    }

    pub fn title(&self) -> String {
        self.label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.key())
    }

    pub fn val(&self) -> String {
        self.value.clone().unwrap_or_default()
    }

    pub fn is_bool(&self) -> bool {
        self.kind.as_deref() == Some("bool")
    }

    pub fn is_hidden_or_advanced(&self) -> bool {
        truthy(self.hidden.as_deref()) || truthy(self.advanced.as_deref())
    }
}

fn truthy(v: Option<&str>) -> bool {
    matches!(
        v.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live smoke test: requires the local Plex server to be running.
    /// Run with `cargo test live -- --ignored --nocapture`.
    #[test]
    #[ignore = "requires a running local Plex server"]
    fn live_parsing() {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Plex, Inc.\\Plex Media Server")
            .expect("Plex registry key");
        let token: String = key.get_value("PlexOnlineToken").expect("PlexOnlineToken");
        let client = Client::new("http://127.0.0.1:32400", token);

        let prefs = client.prefs().expect("prefs");
        assert!(prefs.len() > 50, "expected a real settings list");
        assert!(prefs
            .iter()
            .any(|p| p.id.as_deref() == Some("FriendlyName")));
        let bools = prefs.iter().filter(|p| p.is_bool()).count();
        assert!(bools > 0);

        let sessions = client.sessions().expect("sessions");
        let recent = client.recently_added(5).expect("recent");
        let playlists = client.playlists().expect("playlists");
        let collections = client.section_collections("3").expect("collections");
        println!(
            "prefs={} bools={} sessions={} recent={} playlists={} collections={}",
            prefs.len(),
            bools,
            sessions.len(),
            recent.len(),
            playlists.len(),
            collections.len()
        );
        assert!(!playlists.is_empty(), "expected at least one playlist");
    }

    #[test]
    fn percent_encode_encodes_reserved() {
        assert_eq!(percent_encode("a b/c?d=e&f"), "a%20b%2Fc%3Fd%3De%26f");
        assert_eq!(percent_encode("Az09-_.~"), "Az09-_.~");
    }

    #[test]
    fn item_tolerates_string_and_number_scalars() {
        let item: Item = serde_json::from_str(
            r#"{"ratingKey":12345,"year":"1999","duration":60000,"viewOffset":30000}"#,
        )
        .expect("item");
        assert_eq!(item.rating_key.as_deref(), Some("12345"));
        assert_eq!(item.year, Some(1999));
        assert_eq!(item.progress(), Some(0.5));
    }
}

impl Client {
    pub fn new(base: impl Into<String>, token: impl Into<String>) -> Self {
        let mut base: String = base.into().trim().to_string();
        while base.ends_with('/') {
            base.pop();
        }
        if !base.starts_with("http://") && !base.starts_with("https://") {
            base = format!("http://{base}");
        }
        Self {
            base,
            token: token.into().trim().to_string(),
        }
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{}{}", self.base, path)
        }
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, String> {
        let url = self.url(path);
        let resp = ureq::get(&url)
            .set("X-Plex-Token", &self.token)
            .set("Accept", "application/json")
            .timeout(Duration::from_secs(20))
            .call()
            .map_err(|e| format!("GET {path} failed: {e}"))?;
        let body = resp
            .into_string()
            .map_err(|e| format!("GET {path}: read body: {e}"))?;
        serde_json::from_str::<T>(&body)
            .map_err(|e| format!("GET {path} returned unexpected JSON: {e}"))
    }

    /// Absolute artwork URL (Plex requires the token on image requests).
    pub fn art_url(&self, path: &str) -> String {
        let sep = if path.contains('?') { '&' } else { '?' };
        format!("{}{}{}X-Plex-Token={}", self.base, path, sep, self.token)
    }

    pub fn identity(&self) -> Result<Info, String> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Info,
        }
        let r: Resp = self.get_json("/")?;
        let mut info = r.mc;
        if info.version.is_none() || info.machine_identifier.is_none() || info.claimed.is_none() {
            // Fall back to /identity, which always reports the version.
            #[derive(Deserialize)]
            struct IdResp {
                #[serde(rename = "MediaContainer")]
                mc: Info,
            }
            if let Ok(id) = self.get_json::<IdResp>("/identity") {
                if info.version.is_none() {
                    info.version = id.mc.version;
                }
                if info.machine_identifier.is_none() {
                    info.machine_identifier = id.mc.machine_identifier;
                }
                if info.claimed.is_none() {
                    info.claimed = id.mc.claimed;
                }
            }
        }
        Ok(info)
    }

    pub fn sections(&self) -> Result<Vec<Section>, String> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Mc,
        }
        #[derive(Deserialize)]
        struct Mc {
            #[serde(default, rename = "Directory")]
            dirs: Vec<Section>,
        }
        let r: Resp = self.get_json("/library/sections")?;
        Ok(r.mc.dirs)
    }

    pub fn section_items(&self, section_key: &str, sort: usize) -> Result<Vec<Item>, String> {
        let sort = SORTS.get(sort).map(|s| s.1).unwrap_or(SORTS[0].1);
        let section_key = section_key.to_string();
        self.metadata_list_paged(5000, |start| {
            format!(
                "/library/sections/{section_key}/all?X-Plex-Container-Start={start}&X-Plex-Container-Size=5000&sort={sort}"
            )
        })
    }

    /// Seasons of a show, albums of an artist, episodes of a season, tracks of an album.
    pub fn children(&self, rating_key: &str) -> Result<Vec<Item>, String> {
        let rating_key = rating_key.to_string();
        self.metadata_list_paged(2000, |start| {
            format!(
                "/library/metadata/{rating_key}/children?X-Plex-Container-Start={start}&X-Plex-Container-Size=2000"
            )
        })
    }

    /// "Continue watching" for one library (empty on servers/sections without it).
    pub fn on_deck(&self, section_key: &str) -> Result<Vec<Item>, String> {
        let path = format!(
            "/library/sections/{section_key}/onDeck?X-Plex-Container-Start=0&X-Plex-Container-Size=30"
        );
        self.metadata_list(&path)
    }

    /// Everything currently playing on the server, one entry per session.
    pub fn sessions(&self) -> Result<Vec<NowPlaying>, String> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Mc,
        }
        #[derive(Deserialize)]
        struct Mc {
            #[serde(default, rename = "Metadata")]
            md: Vec<NowPlaying>,
        }
        let r: Resp = self.get_json("/status/sessions")?;
        Ok(r.mc.md)
    }

    pub fn recently_added(&self, limit: usize) -> Result<Vec<Item>, String> {
        let path = format!(
            "/library/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size={limit}"
        );
        self.metadata_list(&path)
    }

    /// Remote-control a playing client. `action` is a Plex player command
    /// (`pause`, `play`, `stop`, `seekTo`, `skipNext`, ...). Works only if the
    /// target client allows remote control.
    pub fn player_command(
        &self,
        action: &str,
        session_id: &str,
        offset: Option<u64>,
    ) -> Result<(), String> {
        let mut path = format!("/player/playback/{action}");
        path.push_str(&format!("?session={session_id}&commandID={}", command_id()));
        if let Some(ms) = offset {
            path.push_str(&format!("&offset={ms}"));
        }
        let url = self.url(&path);
        ureq::get(&url)
            .set("X-Plex-Token", &self.token)
            .timeout(Duration::from_secs(15))
            .call()
            .map(|_| ())
            .map_err(|e| format!("{action}: {e}"))
    }

    /// Server preferences (the same list Plex Web shows under Settings).
    pub fn prefs(&self) -> Result<Vec<Pref>, String> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Mc,
        }
        #[derive(Deserialize)]
        struct Mc {
            #[serde(default, rename = "Setting")]
            settings: Vec<Pref>,
        }
        let r: Resp = self.get_json("/:/prefs")?;
        let mut settings = r.mc.settings;
        // Normalise bool settings so the UI and dirty-checking see "1"/"0".
        for p in &mut settings {
            if p.is_bool() {
                p.value = Some(if truthy(p.value.as_deref()) {
                    "1".into()
                } else {
                    "0".into()
                });
            }
        }
        Ok(settings)
    }

    /// Write one preference. Plex expects `PUT /:/prefs?<id>=<value>`.
    pub fn set_pref(&self, id: &str, value: &str) -> Result<(), String> {
        let path = format!("/:/prefs?{}={}", percent_encode(id), percent_encode(value));
        let url = self.url(&path);
        ureq::request("PUT", &url)
            .set("X-Plex-Token", &self.token)
            .timeout(Duration::from_secs(15))
            .call()
            .map(|_| ())
            .map_err(|e| format!("set {id}: {e}"))
    }

    /// Library maintenance: refresh (scan), force, emptyTrash, analyze.
    pub fn section_action(&self, section_key: &str, action: &str) -> Result<(), String> {
        let path = match action {
            "refresh" => format!("/library/sections/{section_key}/refresh"),
            "force" => format!("/library/sections/{section_key}/refresh?force=1"),
            "emptyTrash" => format!("/library/sections/{section_key}/emptyTrash"),
            "analyze" => format!("/library/sections/{section_key}/analyze"),
            other => return Err(format!("unknown action: {other}")),
        };
        let url = self.url(&path);
        ureq::get(&url)
            .set("X-Plex-Token", &self.token)
            .timeout(Duration::from_secs(30))
            .call()
            .map(|_| ())
            .map_err(|e| format!("{action}: {e}"))
    }

    // --------------------------------------------------------------- playlist

    fn send(&self, method: &str, path: &str) -> Result<String, String> {
        let url = self.url(path);
        ureq::request(method, &url)
            .set("X-Plex-Token", &self.token)
            .set("Accept", "application/json")
            .timeout(Duration::from_secs(30))
            .call()
            .map_err(|e| format!("{method} {path}: {e}"))?
            .into_string()
            .map_err(|e| format!("{method} {path}: read: {e}"))
    }

    pub fn playlists(&self) -> Result<Vec<Item>, String> {
        self.metadata_list("/playlists")
    }

    pub fn playlist_items(&self, id: &str) -> Result<Vec<Item>, String> {
        let id = id.to_string();
        self.metadata_list_paged(5000, |start| {
            format!(
                "/playlists/{id}/items?X-Plex-Container-Start={start}&X-Plex-Container-Size=5000"
            )
        })
    }

    /// Create an empty playlist. `kind` is `video`, `audio` or `photo`.
    pub fn create_playlist(&self, title: &str, kind: &str) -> Result<Option<String>, String> {
        let path = format!(
            "/playlists?type={kind}&title={}&smart=0",
            percent_encode(title)
        );
        let body = self.send("POST", &path)?;
        if let Some(rk) = parse_first_rating_key(&body) {
            return Ok(Some(rk));
        }
        let list = self.playlists()?;
        Ok(list
            .iter()
            .rev()
            .find(|p| p.title.as_deref() == Some(title))
            .and_then(|p| p.rating_key.clone()))
    }

    pub fn add_to_playlist(
        &self,
        playlist_id: &str,
        rating_key: &str,
        machine: &str,
    ) -> Result<(), String> {
        let uri = item_uri(machine, rating_key);
        let path = format!(
            "/playlists/{playlist_id}/items?uri={}",
            percent_encode(&uri)
        );
        self.send("PUT", &path).map(|_| ())
    }

    pub fn delete_playlist(&self, id: &str) -> Result<(), String> {
        self.send("DELETE", &format!("/playlists/{id}")).map(|_| ())
    }

    // ------------------------------------------------------------- collections

    pub fn section_collections(&self, section_key: &str) -> Result<Vec<Item>, String> {
        self.metadata_list(&format!("/library/sections/{section_key}/collections"))
    }

    /// Create an empty collection. `plex_type` is the library section type
    /// (1 movie, 2 show, 8 artist).
    pub fn create_collection(
        &self,
        section_key: &str,
        title: &str,
        plex_type: u8,
    ) -> Result<Option<String>, String> {
        let path = format!(
            "/library/collections?type={plex_type}&title={}&sectionId={section_key}&smart=0",
            percent_encode(title)
        );
        let body = self.send("POST", &path)?;
        if let Some(rk) = parse_first_rating_key(&body) {
            return Ok(Some(rk));
        }
        let list = self.section_collections(section_key)?;
        Ok(list
            .iter()
            .rev()
            .find(|c| c.title.as_deref() == Some(title))
            .and_then(|c| c.rating_key.clone()))
    }

    pub fn add_to_collection(
        &self,
        collection_id: &str,
        rating_key: &str,
        machine: &str,
    ) -> Result<(), String> {
        let uri = item_uri(machine, rating_key);
        let path = format!(
            "/library/collections/{collection_id}/items?uri={}",
            percent_encode(&uri)
        );
        self.send("PUT", &path).map(|_| ())
    }

    pub fn delete_collection(&self, id: &str) -> Result<(), String> {
        self.send("DELETE", &format!("/library/collections/{id}"))
            .map(|_| ())
    }

    /// Edit item metadata. Fields are Plex parameter names (`title`,
    /// `titleSort`, `summary`, `year`, `contentRating`, `studio`).
    pub fn update_metadata(
        &self,
        rating_key: &str,
        fields: &[(String, String)],
    ) -> Result<(), String> {
        let mut path = format!("/library/metadata/{rating_key}");
        let mut sep = '?';
        for (k, v) in fields {
            path.push(sep);
            path.push_str(k);
            path.push('=');
            path.push_str(&percent_encode(v));
            sep = '&';
        }
        self.send("PUT", &path).map(|_| ())
    }

    pub fn search(&self, query: &str) -> Result<Vec<Item>, String> {
        let q = percent_encode(query);
        let path = format!("/search?query={q}&limit=60");
        self.metadata_list(&path)
    }

    pub fn item(&self, rating_key: &str) -> Result<Option<Item>, String> {
        let path = format!("/library/metadata/{rating_key}");
        let first = self.metadata_list(&path)?.into_iter().next();
        Ok(first)
    }

    fn metadata_list(&self, path: &str) -> Result<Vec<Item>, String> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Mc,
        }
        #[derive(Deserialize)]
        struct Mc {
            #[serde(default, rename = "Metadata")]
            md: Vec<Item>,
        }
        let r: Resp = self.get_json(path)?;
        Ok(r.mc.md)
    }

    /// Fetch every page of a container-paginated listing (`make_path(start)`),
    /// so libraries/playlists larger than one page are not silently truncated.
    fn metadata_list_paged<F>(&self, page_size: usize, make_path: F) -> Result<Vec<Item>, String>
    where
        F: Fn(usize) -> String,
    {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(rename = "MediaContainer")]
            mc: Mc,
        }
        #[derive(Deserialize)]
        struct Mc {
            #[serde(default, rename = "Metadata")]
            md: Vec<Item>,
            #[serde(default, rename = "totalSize", deserialize_with = "de_opt_u64")]
            total_size: Option<u64>,
        }
        let mut out: Vec<Item> = Vec::new();
        let mut start = 0usize;
        // Hard page cap: guards against a server ignoring `start` and
        // returning the same full page forever (1M items at page_size 5000).
        for _ in 0..200 {
            let path = make_path(start);
            let r: Resp = self.get_json(&path)?;
            let total = r.mc.total_size;
            let page_len = r.mc.md.len();
            out.extend(r.mc.md);
            start += page_len;
            if page_len < page_size || page_len == 0 {
                break;
            }
            if let Some(total) = total {
                if start as u64 >= total {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Download and decode artwork into an egui-ready image.
    pub fn fetch_image(&self, path: &str, max_w: u32, max_h: u32) -> Result<ImageData, String> {
        let url = self.art_url(path);
        let resp = ureq::get(&url)
            .timeout(Duration::from_secs(30))
            .call()
            .map_err(|e| format!("image {path}: {e}"))?;
        const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
        let mut bytes: Vec<u8> = Vec::with_capacity(64 * 1024);
        resp.into_reader()
            .take(MAX_IMAGE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("image {path}: read: {e}"))?;
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(format!("image {path}: too large"));
        }
        decode_image(&bytes, max_w, max_h)
            .ok_or_else(|| format!("image {path}: unsupported or corrupt image"))
    }
}

#[derive(Debug, Clone)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn decode_image(bytes: &[u8], max_w: u32, max_h: u32) -> Option<ImageData> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max_w || img.height() > max_h {
        img.thumbnail(max_w, max_h)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(ImageData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub(crate) fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn item_uri(machine: &str, rating_key: &str) -> String {
    format!("server://{machine}/com.plexapp.plugins.library/library/metadata/{rating_key}")
}

fn parse_first_rating_key(body: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Resp {
        #[serde(rename = "MediaContainer")]
        mc: Mc,
    }
    #[derive(Deserialize)]
    struct Mc {
        #[serde(default, rename = "Metadata")]
        md: Vec<Item>,
    }
    serde_json::from_str::<Resp>(body)
        .ok()?
        .mc
        .md
        .first()?
        .rating_key
        .clone()
}

fn command_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}")
}

// ---------------------------------------------------------------- serde helpers

#[derive(Deserialize)]
#[serde(untagged)]
enum Scalar {
    Str(String),
    Num(f64),
    Bool(bool),
}

fn scalar_to_string(v: Scalar) -> Option<String> {
    match v {
        Scalar::Str(s) => Some(s),
        Scalar::Num(n) => Some(if n.fract() == 0.0 {
            format!("{}", n as i64)
        } else {
            n.to_string()
        }),
        Scalar::Bool(b) => Some(b.to_string()),
    }
}

pub(crate) fn de_opt_str<'de, D>(d: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Scalar>::deserialize(d)?.and_then(scalar_to_string))
}

pub(crate) fn de_opt_u64<'de, D>(d: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Scalar>::deserialize(d)?.and_then(|v| match v {
        Scalar::Str(s) => s.trim().parse().ok(),
        Scalar::Num(n) => Some(n as u64),
        Scalar::Bool(_) => None,
    }))
}
