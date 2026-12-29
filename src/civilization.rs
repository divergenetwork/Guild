//! The civilization, as the Guild reaches it: the agents that have it, and a chat
//! message to one of them.
//!
//! Nothing is held open. The connection is dialled on first use, kept, and
//! dialled again when an ask finds it gone. Each request says why it is
//! made, for the authorizer that decides it.

use std::collections::BTreeSet;

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::civilization::endpoints::agents::{self, message};
use diverge_sdk::civilization::endpoints::tools;
use diverge_sdk::civilization::reference;
use diverge_sdk::wire::client::handle::Handle;
use rmcp::model::ContentBlock;
use tokio::sync::Mutex;

use crate::caller::User;
use crate::failure::Failure;
use crate::register;

/// Why the Guild reads its own record.
const MEMBERS: &str = "Reading which agents have this Guild, to know its members and notice who left";

/// Why the Guild reads an agent.
const NAMING: &str = "Reading the name of a member of this Guild, to show it on the Guild's page";

/// A request the authorizer refused: what it was for, and what was said
/// of it, if anything was.
fn unauthorized(what: &str, why: Option<String>) -> Failure {
    let why = why.map(|why| format!(": {why}")).unwrap_or_default();
    Failure::Civilization(format!("the Guild is not authorized to {what}{why}"))
}

/// A request the authorizer gave no answer to, and why.
fn unanswered(what: &str, why: &str) -> Failure {
    Failure::Civilization(format!("whether the Guild may {what} could not be asked of its authorizer: {why}"))
}

/// The connection to the civilization.
#[derive(Default)]
pub struct Civilization {
    handle: Mutex<Option<Handle>>,
}

impl Civilization {
    /// The handle held, or a new one dialled.
    async fn handle(&self, client: &Client) -> Result<Handle, Failure> {
        let mut held = self.handle.lock().await;
        if let Some(handle) = held.as_ref() {
            return Ok(handle.clone());
        }
        let handle = client.civilization().await.map_err(|error| Failure::Civilization(error.to_string()))?;
        *held = Some(handle.clone());
        Ok(handle)
    }

    /// Forget the held connection, so the next ask dials again.
    async fn forget(&self) {
        *self.handle.lock().await = None;
    }

    /// The agents that have the Guild now, from its own record.
    pub async fn agents(&self, client: &Client, registered: &Request) -> Result<BTreeSet<User>, Failure> {
        let handle = self.handle(client).await?;
        let request = tools::get::client::request::Frame { tool: register::own(registered), arguments: false, justification: Some(MEMBERS.to_string()), relay: None };
        let found = match tools::get::client::execute::execute(&handle, &request).await {
            Ok(tools::get::server::response::Frame::Found(found)) => found,
            Ok(tools::get::server::response::Frame::NotFound) => return Err(Failure::Civilization("the civilization has no record of the Guild".to_string())),
            Ok(tools::get::server::response::Frame::Unauthorized) => return Err(unauthorized("read its own record", None)),
            Ok(tools::get::server::response::Frame::UnauthorizedWithMessage(why)) => return Err(unauthorized("read its own record", Some(why))),
            Ok(tools::get::server::response::Frame::UnauthorizedWithError(error)) => return Err(unanswered("read its own record", &error.0.to_string())),
            Ok(tools::get::server::response::Frame::Error(error)) => return Err(Failure::Civilization(error.0.to_string())),
            Err(error) => {
                self.forget().await;
                return Err(Failure::Civilization(error.to_string()));
            }
        };
        Ok(found.agents.iter().map(|attached| User::Agent { template: attached.template.clone(), index: attached.index as i64 }).collect())
    }

    /// The agent's name, where it has one.
    pub async fn name(&self, client: &Client, agent: reference::Agent) -> Result<Option<String>, Failure> {
        let handle = self.handle(client).await?;
        let request = agents::get::client::request::Frame { agent, justification: Some(NAMING.to_string()), relay: None };
        match agents::get::client::execute::execute(&handle, &request).await {
            Ok(agents::get::server::response::Frame::Found(found)) => Ok(found.name),
            Ok(_) => Ok(None),
            Err(error) => {
                self.forget().await;
                Err(Failure::Civilization(error.to_string()))
            }
        }
    }

    /// Send the agent `text` as a chat message, unwatched, made for the
    /// reason `justification`: `Ok` once the civilization says its program
    /// has it.
    pub async fn message(&self, client: &Client, agent: reference::Agent, text: &str, justification: &str) -> Result<(), Failure> {
        let handle = self.handle(client).await?;
        let request = message::client::request::Frame { agent, message: message::client::request::Message::Chat { content: vec![ContentBlock::text(text)] }, watch: None, justification: Some(justification.to_string()), relay: None };
        match message::client::execute::execute(&handle, &request).await {
            Ok(message::server::response::Frame::Delivered) => Ok(()),
            Ok(message::server::response::Frame::Unauthorized) => Err(unauthorized("message that agent", None)),
            Ok(message::server::response::Frame::UnauthorizedWithMessage(why)) => Err(unauthorized("message that agent", Some(why))),
            Ok(message::server::response::Frame::UnauthorizedWithError(error)) => Err(unanswered("message that agent", &error.0.to_string())),
            Ok(message::server::response::Frame::Error(error)) => Err(Failure::Civilization(error.0.to_string())),
            Ok(message::server::response::Frame::NoChat) => Err(Failure::Civilization("the agent's image takes no chat message".to_string())),
            Ok(other) => Err(Failure::Civilization(format!("the message was not delivered: {other:?}"))),
            Err(error) => {
                self.forget().await;
                Err(Failure::Civilization(error.to_string()))
            }
        }
    }
}
