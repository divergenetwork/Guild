//! `POST /register`: the registration, once. What the Guild may ask of the
//! civilization is not said in it: the `authorizer` of its template decides
//! each request.

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::civilization::{key, reference};
use diverge_sdk::shared::containers::request::Which;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::Arguments;

/// The registration, and its arguments, once they have come.
static REGISTERED: OnceCell<(Request, Arguments)> = OnceCell::const_new();

/// The registration, if it has come.
pub fn registered() -> Option<&'static Request> {
    REGISTERED.get().map(|(request, _)| request)
}

/// The guild's arguments, once registered.
pub fn arguments() -> Option<&'static Arguments> {
    REGISTERED.get().map(|(_, arguments)| arguments)
}

/// The Guild itself, as the civilization names it: its template's, and
/// nobody's in particular.
pub fn own(registered: &Request) -> reference::Tool {
    reference::Tool { template: registered.template.clone(), owner: reference::Owner::Template }
}

/// A refusal, with its kind and why.
fn refused(kind: &str, error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": error })))
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`, as is
/// an owner that is not the template (a guild is one for its template);
/// a second registration is `409`. Otherwise `204`.
pub async fn register(Json(request): Json<Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(Arguments::checked).map_err(|error| refused("arguments", &error))?;
    let Which::Owner(key::Owner::Template) = request.which else {
        return Err(refused("owner", "a Guild is its template's, and this registration says otherwise"));
    };
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the Guild is registered, and it never changes" }))));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Register the Guild `legal`, for a test, where none has yet: the
/// registration is the program's one.
#[cfg(test)]
pub async fn faked() {
    let image = json!({ "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "references": [] });
    let request = json!({ "kind": "tool", "image": image, "template": "77aa", "owner": "template", "arguments": { "name": "legal" } });
    let _ = register(Json(serde_json::from_value(request).expect("a registration"))).await;
}
