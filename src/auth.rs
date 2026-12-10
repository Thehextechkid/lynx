//! Plex.tv account sign-in (PIN flow) and server discovery.
//!
//! The user authorizes Lynx in their browser; we poll a short-lived PIN until
//! Plex returns an auth token, then look up the servers the account can reach
//! and pick the first working connection.

use serde::{Deserialize, Deserializer};
use std::time::Duration;

const PLEX_TV: &str = "https://plex.tv";
const PRODUCT: &str = "Lynx";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn headers(req: ureq::Request, client_id: &str) -> ureq::Request {
    req.set("Accept", "application/json")
        .set("X-Plex-Product", PRODUCT)
        .set("X-Plex-Version", VERSION)
        .set("X-Plex-Client-Identifier", client_id)
        .set("X-Plex-Platform", "Windows")
        .set("X-Plex-Device", "PC")
        .set("X-Plex-Device-Name", PRODUCT)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pin {
    pub id: u64,
    pub code: String,
    #[serde(default, rename = "authToken")]
    pub auth_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Resource {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub provides: String,
    #[serde(default, deserialize_with = "de_bool")]
    pub owned: bool,
    #[serde(default)]
    pub connections: Vec<Connection>,
}

fn de_bool<'de, D>(d: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Scalar {
        Bool(bool),
        Num(f64),
        Str(String),
    }
    match Option::<Scalar>::deserialize(d)? {
        Some(Scalar::Bool(b)) => Ok(b),
        Some(Scalar::Num(n)) => Ok(n != 0.0),
        Some(Scalar::Str(s)) => Ok(matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        )),
        None => Ok(false),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Connection {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub relay: bool,
}

pub fn request_pin(client_id: &str) -> Result<Pin, String> {
    let url = format!("{PLEX_TV}/api/v2/pins?strong=true");
    let resp = headers(ureq::post(&url), client_id)
        .timeout(Duration::from_secs(20))
        .send_string("")
        .map_err(|e| format!("Plex sign-in request failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Plex sign-in read failed: {e}"))?;
    serde_json::from_str(&body).map_err(|e| format!("Plex sign-in response: {e}"))
}

pub fn auth_url(client_id: &str, code: &str) -> String {
    format!(
        "https://app.plex.tv/auth#?clientID={client_id}&code={code}&context%5Bdevice%5D%5Bproduct%5D={PRODUCT}"
    )
}

pub fn poll_pin(client_id: &str, id: u64) -> Result<Option<String>, String> {
    let url = format!("{PLEX_TV}/api/v2/pins/{id}");
    let resp = match headers(ureq::get(&url), client_id)
        .timeout(Duration::from_secs(20))
        .call()
    {
        Ok(resp) => resp,
        // Plex commonly answers 404 while the PIN is still awaiting approval.
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        // Transient failures are prefixed so the caller can retry until the
        // PIN deadline instead of aborting sign-in on the first blip.
        Err(ureq::Error::Status(code @ (408 | 425 | 429), _)) => {
            return Err(format!("transient: Plex PIN poll HTTP {code}"))
        }
        Err(ureq::Error::Status(code, _)) if (500..=599).contains(&code) => {
            return Err(format!("transient: Plex PIN poll HTTP {code}"))
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("fatal: Plex PIN poll HTTP {code}"))
        }
        Err(e) => return Err(format!("transient: Plex PIN poll failed: {e}")),
    };
    let body = resp
        .into_string()
        .map_err(|e| format!("transient: Plex PIN poll read failed: {e}"))?;
    let pin: Pin = serde_json::from_str(&body)
        .map_err(|e| format!("transient: Plex PIN poll response: {e}"))?;
    Ok(pin.auth_token.filter(|token| !token.is_empty()))
}

pub fn resources(token: &str, client_id: &str) -> Result<Vec<Resource>, String> {
    let url = format!("{PLEX_TV}/api/v2/resources?includeHttps=1&includeRelay=1&includeIPv6=1");
    let resp = headers(ureq::get(&url), client_id)
        .set("X-Plex-Token", token)
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|e| format!("Plex server list failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Plex server list read failed: {e}"))?;
    serde_json::from_str(&body).map_err(|e| format!("Plex server list response: {e}"))
}

fn test_connection(base: &str, token: &str) -> bool {
    let url = format!("{}/identity", base.trim_end_matches('/'));
    ureq::get(&url)
        .set("X-Plex-Token", token)
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(6))
        .call()
        .is_ok()
}

/// Return the first reachable server connection as `(base_url, server_name)`.
pub fn pick_server(servers: &[Resource], token: &str) -> Result<(String, String), String> {
    let mut candidates: Vec<&Resource> = servers
        .iter()
        .filter(|s| s.provides.split(',').any(|p| p.trim() == "server"))
        .collect();
    // Prefer servers this account owns over servers merely shared with it.
    candidates.sort_by_key(|s| !s.owned);
    for server in candidates {
        let mut connections: Vec<&Connection> = server
            .connections
            .iter()
            .filter(|c| !c.uri.is_empty())
            .collect();
        // Local first, then remote, then relay.
        connections.sort_by_key(|c| (!c.local, c.relay));
        for connection in connections {
            if test_connection(&connection.uri, token) {
                return Ok((
                    connection.uri.trim_end_matches('/').to_string(),
                    server.name.clone(),
                ));
            }
        }
    }
    Err("No reachable Plex Media Server was found on this account.".into())
}

/// A stable-enough unique id for this install (Plex requires one per client).
pub fn new_client_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("lynx-{:x}-{:x}", nanos, std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_url_shape() {
        assert_eq!(
            auth_url("lynx-abc-123", "XYZ9"),
            "https://app.plex.tv/auth#?clientID=lynx-abc-123&code=XYZ9&context%5Bdevice%5D%5Bproduct%5D=Lynx"
        );
    }
}
