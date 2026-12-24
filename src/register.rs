//! `POST /register`: the registration, once, and what the Guild asks of
//! the civilization.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::civilization::{key, reference};
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{Grant, Reach, accounts, agents, tools};
use serde_json::{Value, json};

use crate::Arguments;

/// The registration, and its arguments, once they have come.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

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

/// What the Guild asks of the civilization: its own record, for the agents
/// that have it; to read them, for their names on the frontend; to
/// message them, for the notices; and to list the agents accounts hold,
/// for those with the Guild attached and whether each is connected.
fn permissions() -> Vec<Grant> {
    vec![
        Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Get], within: tools::Within::Itself }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get, agents::Over::Message], within: agents::Within::Attached }),
        Grant::Accounts(accounts::Permission::Over { actions: vec![accounts::Over::AgentsList], within: Reach::Any }),
    ]
}

/// A refusal, with its kind and why.
fn refused(kind: &str, error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": error })))
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`, as is
/// an owner that is not the template (a guild is one for its template);
/// a second registration is `409`. Otherwise `200`.
pub async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(Arguments::checked).map_err(|error| refused("arguments", &error))?;
    let Which::Owner(key::Owner::Template) = request.which else {
        return Err(refused("owner", "a Guild is its template's, and this registration says otherwise"));
    };
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "the Guild is registered, and it never changes" }))));
    }
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions: permissions() })))
}
