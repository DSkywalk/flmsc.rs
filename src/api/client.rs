//! HTTP client of the server: signs the requests and renews the session.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::sync::{Mutex, RwLock};
use std::time::Duration;

/// Name the server shows for this player.
const CLIENT_NAME: &str = "FL.music";

/// Header that carries the session token, renewed by the server in every answer.
const TOKEN_HEADER: &str = "x-nd-authorization";

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The server doesn't accept the user any more.
    Unauthorized,
    /// The server can't be reached.
    Network(String),
    /// The server answered with an error.
    Server(String),
}

impl std::fmt::Display for ApiError {
    /// Technical text for the log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("the server rejected the user"),
            Self::Network(error) => write!(f, "network error: {error}"),
            Self::Server(error) => write!(f, "server error: {error}"),
        }
    }
}

impl std::error::Error for ApiError {}

/// User signed in to a server. It is kept between sessions, without the password.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub url: String,
    pub username: String,
    pub user_id: String,
    pub is_admin: bool,
    /// Token of the Navidrome API; expires after some days without use.
    pub token: String,
    /// Salt and hash of the password, for the Subsonic API; they don't expire.
    pub salt: String,
    pub hash: String,
    /// Name given to the server by its owner; empty if there is none.
    pub server_name: String,
}

/// Connection to the server with the user signed in. Shared by every thread.
pub struct Client {
    agent: ureq::Agent,
    session: RwLock<Session>,
    /// Gives the password to sign in again when the token expires; empty if it wasn't saved.
    password: Box<dyn Fn() -> String + Send + Sync>,
    /// Held while signing in again, so that several failed requests do it only once.
    renewing: Mutex<()>,
}

/// Escapes a text for a URL query.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => _ = write!(out, "%{byte:02X}"),
        }
    }
    out
}

/// Builds a query text from pairs, escaping the values.
pub fn query(pairs: &[(&str, String)]) -> String {
    let parts: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect();
    parts.join("&")
}

/// Creates the HTTP agent used for every request of the app.
pub fn new_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent(concat!("FL.music/", env!("CARGO_PKG_VERSION")))
        .max_idle_connections(24)
        .max_idle_connections_per_host(12)
        .build()
        .into()
}

/// Cleans the address typed by the user: adds the protocol and drops the final slash.
pub fn normalize_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    }
}

/// Writes a form with a picture. Returns its type and its content.
fn image_form(kind: &str, picture: &[u8]) -> (String, Vec<u8>) {
    // It can't be inside of the picture, or the form would end there.
    let mut mark = "FL.music".to_owned();
    while picture.windows(mark.len()).any(|part| part == mark.as_bytes()) {
        mark.push('-');
    }
    let head = format!(
        "--{mark}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"image\"\r\n\
         Content-Type: {kind}\r\n\r\n"
    );
    let end = format!("\r\n--{mark}--\r\n");
    let form = [head.as_bytes(), picture, end.as_bytes()].concat();
    (format!("multipart/form-data; boundary={mark}"), form)
}

/// Asks the server for a session.
///
/// Fails if the server rejects the user or can't be reached.
pub fn sign_in(url: &str, username: &str, password: &str) -> Result<Session, ApiError> {
    let url = normalize_url(url);
    let mut response = new_agent()
        .post(format!("{url}/auth/login"))
        .send_json(json!({"username": username, "password": password}))
        .map_err(|error| ApiError::Network(error.to_string()))?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(ApiError::Unauthorized),
        status => return Err(ApiError::Server(format!("HTTP {status}"))),
    }
    let data: Value = response
        .body_mut()
        .read_json()
        .map_err(|error| ApiError::Server(error.to_string()))?;
    let field = |key: &str| super::parse::text(&data, key);
    Ok(Session {
        url,
        username: field("username"),
        user_id: field("id"),
        is_admin: data["isAdmin"].as_bool().unwrap_or(false),
        token: field("token"),
        salt: field("subsonicSalt"),
        hash: field("subsonicToken"),
        server_name: String::new(),
    })
}

impl Client {
    /// Creates the client of a signed in user.
    ///
    /// * `password` - Gives the password if the session has to be renewed, or an empty text.
    pub fn new(session: Session, password: impl Fn() -> String + Send + Sync + 'static) -> Self {
        Self {
            agent: new_agent(),
            session: RwLock::new(session),
            password: Box::new(password),
            renewing: Mutex::new(()),
        }
    }

    /// Current session, with the last token received.
    pub fn session(&self) -> Session {
        self.session.read().unwrap().clone()
    }

    /// HTTP agent, for the downloads that don't go through the APIs.
    pub fn agent(&self) -> &ureq::Agent {
        &self.agent
    }

    /// Changes the address of the server, keeping the user.
    pub fn set_url(&self, url: &str) {
        self.session.write().unwrap().url = normalize_url(url);
    }

    /// Changes the name of the server.
    pub fn set_server_name(&self, name: String) {
        self.session.write().unwrap().server_name = name;
    }

    /// Runs a request of the Navidrome API, signing in again once if the token has expired.
    ///
    /// * `method` - HTTP method.
    /// * `path` - Path after `/api/`, with its query.
    /// * `body` - JSON to send, if any.
    ///
    /// Returns the answer and the number of items of the whole list.
    pub fn native(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(Value, usize), ApiError> {
        let body = body.map(|body| body.to_string().into_bytes());
        self.send(method, path, ("application/json", body.as_deref()))
    }

    /// Sends a picture to the Navidrome API, as the forms of the web pages do.
    ///
    /// * `kind` - Type of the picture ("image/png"...).
    pub fn upload_image(&self, path: &str, kind: &str, picture: &[u8]) -> Result<(), ApiError> {
        let (form_kind, form) = image_form(kind, picture);
        self.send("POST", path, (&form_kind, Some(&form))).map(drop)
    }

    /// Runs a request of the Navidrome API, signing in again once if the token has expired.
    ///
    /// * `body` - Its type and its content, if any.
    fn send(
        &self,
        method: &str,
        path: &str,
        body: (&str, Option<&[u8]>),
    ) -> Result<(Value, usize), ApiError> {
        let token = self.session().token;
        match self.send_once(method, path, body) {
            Err(ApiError::Unauthorized) if self.renew(&token)? => {
                self.send_once(method, path, body)
            }
            result => result,
        }
    }

    /// Runs a request of the Navidrome API with the current token.
    fn send_once(
        &self,
        method: &str,
        path: &str,
        (kind, body): (&str, Option<&[u8]>),
    ) -> Result<(Value, usize), ApiError> {
        let session = self.session();
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}/api/{path}", session.url))
            .header(TOKEN_HEADER, format!("Bearer {}", session.token))
            .header("content-type", kind);
        let network = |error: ureq::Error| ApiError::Network(error.to_string());
        let mut response = if let Some(body) = body {
            let request = request.body(body).expect("valid request");
            self.agent.run(request).map_err(network)?
        } else {
            let request = request.body(()).expect("valid request");
            self.agent.run(request).map_err(network)?
        };

        let status = response.status().as_u16();
        if status == 401 {
            return Err(ApiError::Unauthorized);
        }
        let header = |name: &str| {
            let value = response.headers().get(name)?;
            value.to_str().ok().map(str::to_owned)
        };
        let total = header("x-total-count").and_then(|v| v.parse().ok());
        if let Some(token) = header(TOKEN_HEADER).filter(|token| !token.is_empty()) {
            self.session.write().unwrap().token = token;
        }
        if status >= 400 {
            return Err(ApiError::Server(format!("HTTP {status} in {method} {}", endpoint(path))));
        }
        let text = response
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_string()
            .map_err(network)?;
        let data = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).map_err(|error| ApiError::Server(error.to_string()))?
        };
        Ok((data, total.unwrap_or(0)))
    }

    /// Signs in again if nobody else has done it since `old_token` was used.
    ///
    /// Returns false when there is no saved password to do it.
    fn renew(&self, old_token: &str) -> Result<bool, ApiError> {
        let _guard = self.renewing.lock().unwrap();
        let session = self.session();
        if session.token != old_token {
            return Ok(true);
        }
        let password = (self.password)();
        if password.is_empty() {
            return Ok(false);
        }
        let renewed = sign_in(&session.url, &session.username, &password)?;
        *self.session.write().unwrap() = Session { server_name: session.server_name, ..renewed };
        Ok(true)
    }

    /// Address of a Subsonic endpoint with the user's credentials. It must never be logged.
    pub fn subsonic_url(&self, endpoint: &str, params: &str) -> String {
        let session = self.session();
        format!(
            "{}/rest/{endpoint}.view?u={}&s={}&t={}&v=1.13.0&c={CLIENT_NAME}&f=json&{params}",
            session.url,
            encode(&session.username),
            session.salt,
            session.hash,
        )
    }

    /// Runs a request of the Subsonic API and returns the content of the answer.
    pub fn subsonic(&self, endpoint: &str, params: &[(&str, String)]) -> Result<Value, ApiError> {
        let mut response = self
            .agent
            .get(self.subsonic_url(endpoint, &query(params)))
            .call()
            .map_err(|error| ApiError::Network(error.to_string()))?;
        let mut data: Value = response
            .body_mut()
            .read_json()
            .map_err(|error| ApiError::Server(error.to_string()))?;
        let content = data["subsonic-response"].take();
        if content["status"] == "ok" {
            return Ok(content);
        }
        let message = super::parse::text(&content["error"], "message");
        Err(ApiError::Server(format!("{endpoint}: {message}")))
    }

    /// Address of the cover of an item. `size` is the side in pixels.
    pub fn cover_url(&self, image_id: &str, size: u32) -> String {
        // Some ids carry an extra parameter ("id&_=date") that must reach the server as it is.
        let (id, version) = image_id.split_once('&').unwrap_or((image_id, ""));
        let id = encode(id);
        let version = version.split_once('=').map_or("", |(_, date)| date);
        self.subsonic_url("getCoverArt", &format!("id={id}&size={size}&_={}", encode(version)))
    }

    /// Address of the audio of a song, converted to `format` by the server if there is one.
    /// "raw" is the original file.
    pub fn stream_url(&self, song_id: &str, format: Option<&str>) -> String {
        let format = format.map_or(String::new(), |format| format!("&format={format}"));
        self.subsonic_url("stream", &format!("id={}{format}", encode(song_id)))
    }
}

/// Path without its query, safe for the log.
fn endpoint(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_the_query() {
        assert_eq!(query(&[("name", "Canción & más".into())]), "name=Canci%C3%B3n%20%26%20m%C3%A1s");
    }

    #[test]
    fn writes_a_form_that_the_picture_cannot_end() {
        let (kind, form) = image_form("image/png", b"1FL.music2");
        assert_eq!(kind, "multipart/form-data; boundary=FL.music-");
        let form = String::from_utf8(form).unwrap();
        assert!(form.starts_with("--FL.music-\r\n"), "{form}");
        assert!(form.ends_with("image/png\r\n\r\n1FL.music2\r\n--FL.music---\r\n"), "{form}");
    }

    #[test]
    fn cleans_the_address_of_the_server() {
        assert_eq!(normalize_url(" music.example.org:4533/ "), "http://music.example.org:4533");
        assert_eq!(normalize_url("https://a.b/"), "https://a.b");
    }

    #[test]
    fn keeps_the_version_of_a_cover_apart_from_its_id() {
        let session = Session {
            url: "http://x".into(),
            ..Session::default()
        };
        let url = Client::new(session, String::new).cover_url("pl-1&_=2024-01-01T00:00", 300);
        assert!(url.ends_with("id=pl-1&size=300&_=2024-01-01T00%3A00"), "{url}");
    }
}
