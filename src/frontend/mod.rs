//! The frontend: a page that shows the guild as it works. Its members, each
//! with its role (its tool), and every call between them, as it happens.
//!
//! The rules:
//!
//! 1. **The caller is the civilization's to say, on every request**: the header
//!    the civilization sets in place of any the browser sent. An agent, a
//!    tool or an account may look, though only agents are members; the
//!    public may not.
//! 2. **The page is static, and drawn by the browser**: the files the
//!    frontend's build makes, read from [`files`]'s folder as they are
//!    asked for, and held in no memory of the program's. What it shows it
//!    reads: `GET /frontend/state`, then `GET /frontend/events`.
//! 3. **The state is the guild now**: its name, its members with their
//!    tools, and the latest events ([`live`](crate::live)).
//! 4. **The stream** (`GET /frontend/events`) sends every event as it
//!    happens, named for its kind; `resync` where the page fell behind, to
//!    read the state again. A comment every [`HEARTBEAT`] finds a page that
//!    has gone, so that the stream ends.
//! 5. **In development only** (the `dev` feature), the stream also sends
//!    `reload` whenever the page's files are built again, and the page
//!    reloads itself. No release has it.

use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State as Shared};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use diverge_sdk::shared::mcp::attestation::Caller;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::live;
use crate::members;
use crate::register;
use crate::server::State;
use crate::store;

/// Where the frontend's built files are in the image: rule 2.
const FILES: &str = "/usr/share/guild/frontend";

/// The folder of the frontend's built files: `GUILD_FRONTEND` where it is
/// set, as when the program runs outside its image; otherwise [`FILES`].
fn files() -> PathBuf {
    std::env::var_os("GUILD_FRONTEND").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(FILES))
}

/// How often an open stream says it is open: rule 4.
const HEARTBEAT: Duration = Duration::from_secs(15);

/// The frontend's routes.
pub fn routes(state: Arc<State>) -> Router {
    #[cfg(feature = "dev")]
    dev::watch();
    Router::new()
        .route("/frontend", get(|| async { Redirect::permanent("/frontend/") }))
        .route("/frontend/", get(|| file(String::new())))
        .route("/frontend/state", get(snapshot))
        .route("/frontend/events", get(events))
        .route("/frontend/{*path}", get(|Path(path): Path<String>| file(path)))
        .with_state(state)
}

/// One of the built files, by its path beneath the folder: `index.html`
/// for none. A path that leaves the folder, or names no file, is `404`.
/// The built assets are named by their content, so they are kept by the
/// browser for good; the page itself never is.
async fn file(path: String) -> Response {
    let path = if path.is_empty() { "index.html".to_string() } else { path };
    let safe = path.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains('\\'));
    if !safe {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(bytes) = tokio::fs::read(files().join(&path)).await else {
        return (StatusCode::NOT_FOUND, "the frontend is not built into this image").into_response();
    };
    let kind = match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-store" };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, cache)], bytes).into_response()
}

/// Rule 1: who is looking, or why they may not.
fn admitted(headers: &HeaderMap) -> Result<(), Response> {
    let refused = |why: &str| (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], axum::Json(json!({ "error": why }))).into_response();
    let value = headers.get(diverge_sdk::shared::mcp::KEY).ok_or_else(|| refused("the request has no caller: open the Guild from Diverge"))?;
    let caller: Caller = value.to_str().ok().and_then(|value| serde_json::from_str(value).ok()).ok_or_else(|| refused("the caller could not be read"))?;
    match caller {
        Caller::Agent(_) | Caller::Client { .. } | Caller::Tool { .. } => Ok(()),
        Caller::Public { .. } => Err(refused("the public may not look at a guild")),
    }
}

/// Rule 3: the guild now.
async fn snapshot(Shared(state): Shared<Arc<State>>, headers: HeaderMap) -> Response {
    if let Err(refusal) = admitted(&headers) {
        return refusal;
    }
    // The members' names, where they are owed: after a restart none is known.
    members::sync(Arc::clone(&state)).await;
    let tools = match state.store.pool(&state.client).await {
        Ok(pool) => store::tools(pool).await,
        Err(failure) => Err(failure),
    };
    let tools = match tools {
        Ok(tools) => tools,
        Err(failure) => return (StatusCode::SERVICE_UNAVAILABLE, [(header::CACHE_CONTROL, "no-store")], axum::Json(json!({ "error": failure.to_string() }))).into_response(),
    };
    // Everyone who owns a tool is a member.
    for tool in &tools {
        state.live.owner(&tool.owner).await;
    }
    let by_owner: HashMap<String, Value> = tools.iter().map(|tool| (tool.owner.key(), json!({ "name": tool.name, "description": tool.description }))).collect();
    let members: Vec<Value> = state
        .live
        .members()
        .await
        .into_iter()
        .map(|member| json!({ "key": member.key, "kind": member.kind, "label": member.label, "tool": by_owner.get(&member.key).cloned().unwrap_or(Value::Null) }))
        .collect();
    let name = register::arguments().map(|arguments| arguments.name.clone()).unwrap_or_default();
    let body = json!({ "guild": name, "members": members, "recent": state.live.recent().await });
    ([(header::CACHE_CONTROL, "no-store")], axum::Json(body)).into_response()
}

/// Rule 4: every event as it happens.
async fn events(Shared(state): Shared<Arc<State>>, headers: HeaderMap) -> Response {
    if let Err(refusal) = admitted(&headers) {
        return refusal;
    }
    let mut heard = state.live.hear();
    #[cfg(feature = "dev")]
    let mut rebuilt = dev::rebuilds().await.subscribe();
    #[cfg(not(feature = "dev"))]
    let mut rebuilt = ();
    let (sent, taken) = mpsc::channel::<Bytes>(64);
    tokio::spawn(async move {
        if sent.send(Bytes::from_static(b"event: hello\ndata: {}\n\n")).await.is_err() {
            return;
        }
        let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + HEARTBEAT, HEARTBEAT);
        loop {
            let piece = tokio::select! {
                event = heard.recv() => match event {
                    Ok(event) => Bytes::from(live::frame(&event)),
                    Err(broadcast::error::RecvError::Lagged(_)) => Bytes::from_static(b"event: resync\ndata: {}\n\n"),
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                _ = beat.tick() => Bytes::from_static(b": live\n\n"),
                () = dev::rebuilt(&mut rebuilt) => Bytes::from_static(b"event: reload\ndata: {}\n\n"),
                () = sent.closed() => return,
            };
            if sent.send(piece).await.is_err() {
                return;
            }
        }
    });
    let stream = futures_util::stream::unfold(taken, |mut taken| async move { taken.recv().await.map(|piece| (Ok::<_, Infallible>(piece), taken)) });
    let mut response = Response::new(Body::from_stream(stream));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Rule 5: development only. The page's files are watched, and each new
/// build of them is said to every open page.
#[cfg(feature = "dev")]
mod dev {
    use std::time::{Duration, SystemTime};

    use tokio::sync::{OnceCell, watch};

    /// How often the files are looked at.
    const LOOK: Duration = Duration::from_millis(400);

    /// The latest build, by its page's time.
    static REBUILT: OnceCell<watch::Sender<Option<SystemTime>>> = OnceCell::const_new();

    /// [`REBUILT`], made on first use.
    pub async fn rebuilds() -> &'static watch::Sender<Option<SystemTime>> {
        REBUILT.get_or_init(async || watch::Sender::new(None)).await
    }

    /// Watch the built page for the program's life: each new build, once
    /// it has stood still for a moment, is a new value of [`REBUILT`].
    pub fn watch() {
        tokio::spawn(async {
            let page = super::files().join("index.html");
            let mut seen = None;
            loop {
                tokio::time::sleep(LOOK).await;
                let Ok(time) = tokio::fs::metadata(&page).await.and_then(|meta| meta.modified()) else { continue };
                if seen.is_some() && seen != Some(time) {
                    // The build may still be writing: it is said once settled.
                    tokio::time::sleep(LOOK).await;
                    rebuilds().await.send_replace(Some(time));
                }
                seen = Some(time);
            }
        });
    }

    /// Resolves at the next build.
    pub async fn rebuilt(receiver: &mut watch::Receiver<Option<SystemTime>>) {
        if receiver.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Never resolves: there is no build to watch outside development.
#[cfg(not(feature = "dev"))]
mod dev {
    pub async fn rebuilt(_: &mut ()) {
        std::future::pending::<()>().await;
    }
}
