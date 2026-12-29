//! The HTTP and WebSocket server that tablets connect to.
//! `docs/protocol.md` describes what it speaks.

pub mod messages;
pub mod pairing;
mod session;

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::ListenerExt;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpListener;

use crate::audio::{AudioError, AudioHandle};
use crate::config::{ConfigStore, token_hash};
use crate::icons::IconStore;
use crate::media::MediaHandle;
use crate::model::Failure;
use crate::show;
use pairing::{Pairing, Refusal};

/// No message a client sends comes near this.
const MAX_REQUEST: usize = 16 * 1024;
const MAX_NAME_CHARS: usize = 40;

pub struct Server {
    pub audio: AudioHandle,
    pub media: MediaHandle,
    pub config: ConfigStore,
    pub pairing: Pairing,
    /// The PC's name, shown on the tablet.
    pub name: String,
    icons: IconStore,
    clients_seen: AtomicU64,
}

impl Server {
    pub fn new(audio: AudioHandle, media: MediaHandle, config: ConfigStore, name: String) -> Arc<Self> {
        Arc::new(Self {
            audio,
            media,
            config,
            pairing: Pairing::default(),
            name,
            icons: IconStore::default(),
            clients_seen: AtomicU64::new(0),
        })
    }

    /// Serves until the task is dropped.
    pub async fn run(self: Arc<Self>, listener: TcpListener) -> io::Result<()> {
        let router = Router::new()
            .route("/pair", post(pair))
            .route("/ws", get(connect))
            .route("/icons/{file}", get(icon))
            .route("/art/{id}", get(art))
            .layer(DefaultBodyLimit::max(MAX_REQUEST))
            .layer(middleware::from_fn(refuse_browsers))
            .with_state(self);
        // Without this, Windows holds small packets back to merge them.
        let listener = listener.tap_io(|stream| {
            let _ = stream.set_nodelay(true);
        });
        axum::serve(listener, router).await
    }

    /// Puts an app's window in front on the PC.
    async fn show_app(&self, id: &str) -> Result<(), Failure> {
        let apps = self.audio.snapshot().await?.state.apps;
        let app = apps.into_iter().find(|app| app.id == id).ok_or(AudioError::AppNotFound)?;
        let program = app.program.ok_or_else(|| Failure::new("SHOW_FAILED", "This app has no window to show."))?;
        // Windows can take a while to answer.
        tokio::task::spawn_blocking(move || show::show(&program))
            .await
            .unwrap_or_else(|error| Err(Failure::new("INTERNAL", error.to_string())))
    }

    /// The hash of the caller's token, if it belongs to a paired device.
    fn authorize(&self, headers: &HeaderMap) -> Result<String, StatusCode> {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "))
            .map(token_hash)
            .filter(|hash| self.config.is_paired(hash))
            .ok_or(StatusCode::UNAUTHORIZED)
    }
}

/// Browsers put an `Origin` header on requests a web page makes. The tablet app
/// never sends one, so this keeps websites away from the mixer.
async fn refuse_browsers(request: Request, next: Next) -> Response {
    if request.headers().contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairRequest {
    code: String,
    #[serde(default)]
    client_name: String,
}

async fn pair(State(server): State<Arc<Server>>, Json(request): Json<PairRequest>) -> Response {
    let refuse = |code: &str, message: &str| {
        (StatusCode::FORBIDDEN, Json(json!({ "code": code, "message": message }))).into_response()
    };
    let name = clean_name(&request.client_name);
    match server.pairing.redeem(&request.code, &name) {
        Ok(()) => {}
        Err(Refusal::Closed) => {
            return refuse("PAIRING_CLOSED", "Open the connection window on the PC to get a new code.");
        }
        Err(Refusal::WrongCode) => return refuse("WRONG_CODE", "That code is not right."),
    }
    match server.config.add_client(&name) {
        Ok(token) => {
            tracing::info!(name, "paired a device");
            Json(json!({
                "token": token,
                "serverId": server.config.server_id(),
                "serverName": server.name,
            }))
            .into_response()
        }
        Err(error) => {
            tracing::error!(%error, "could not save the paired device");
            // The window must not claim success.
            server.pairing.close();
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// The name comes from the network and is shown on screen, so keep it tame.
fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    match name.trim() {
        "" => "Unnamed device".to_owned(),
        name => name.to_owned(),
    }
}

async fn connect(State(server): State<Arc<Server>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    // Subscribe before checking, so forgetting devices cannot slip in between.
    let revocations = server.config.revocations();
    let token_hash = match server.authorize(&headers) {
        Ok(hash) => hash,
        Err(status) => return status.into_response(),
    };
    let client_id = format!("c{}", server.clients_seen.fetch_add(1, Ordering::Relaxed) + 1);
    upgrade
        .max_message_size(MAX_REQUEST)
        .on_upgrade(move |socket| session::run(server, socket, client_id, token_hash, revocations))
}

async fn icon(State(server): State<Arc<Server>>, Path(file): Path<String>, headers: HeaderMap) -> Response {
    if let Err(status) = server.authorize(&headers) {
        return status.into_response();
    }
    let Some(id) = file.strip_suffix(".png") else { return StatusCode::NOT_FOUND.into_response() };
    let Ok(snapshot) = server.audio.snapshot().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let app = snapshot.state.apps.into_iter().find(|app| app.id == id);
    let Some((rev, program)) = app.and_then(|app| app.icon_rev.zip(app.program)) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let etag = format!("\"{rev}\"");
    let caching = [(header::ETAG, etag.clone()), (header::CACHE_CONTROL, "private, no-cache".to_owned())];
    if headers.get(header::IF_NONE_MATCH).is_some_and(|known| known.as_bytes() == etag.as_bytes()) {
        return (StatusCode::NOT_MODIFIED, caching).into_response();
    }
    match server.icons.get(&rev, program).await {
        Some(png) => (caching, [(header::CONTENT_TYPE, "image/png")], png.to_vec()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A cover picture. Its ID comes from its contents, so it never changes.
async fn art(State(server): State<Arc<Server>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    if let Err(status) = server.authorize(&headers) {
        return status.into_response();
    }
    let art = server.media.watch().borrow().art(&id);
    let Some(art) = art else { return StatusCode::NOT_FOUND.into_response() };
    let kind = HeaderValue::from_str(&art.kind)
        .ok()
        .filter(|_| art.kind.starts_with("image/"))
        .unwrap_or(HeaderValue::from_static("application/octet-stream"));
    let caching = (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400, immutable"));
    ([(header::CONTENT_TYPE, kind), caching], art.bytes.clone()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_made_presentable() {
        assert_eq!(clean_name("  Galaxy\nTab "), "GalaxyTab");
        assert_eq!(clean_name("\u{7}"), "Unnamed device");
        assert_eq!(clean_name(&"x".repeat(500)).len(), MAX_NAME_CHARS);
    }
}
