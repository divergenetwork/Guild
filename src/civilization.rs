//! The civilization, as the Guild reaches it: the agents that have it, and a chat
//! message to one of them.
//!
//! Nothing is held open. The connection is dialled on first use, kept, and
//! dialled again when an ask finds it gone.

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
        let request = tools::get::client::request::Frame { tool: register::own(registered), arguments: false, relay: None };
        let found = match tools::get::client::execute::execute(&handle, &request).await {
            Ok(tools::get::server::response::Frame::Found(found)) => found,
            Ok(tools::get::server::response::Frame::NotFound) => return Err(Failure::Civilization("the civilization has no record of the Guild".to_string())),
            Ok(tools::get::server::response::Frame::Forbidden) => return Err(Failure::Civilization("the civilization does not let the Guild read its own record".to_string())),
            Ok(tools::get::server::response::Frame::Error(error)) => return Err(Failure::Civilization(error.0.to_string())),
            Err(error) => {
                self.forget().await;
                return Err(Failure::Civilization(error.to_string()));
            }
        };
        Ok(found.agents.iter().map(|attached| User::Agent { template: attached.agent.template.clone(), index: attached.agent.index as i64 }).collect())
    }

    /// The agent's name, where it has one.
    pub async fn name(&self, client: &Client, agent: reference::Agent) -> Result<Option<String>, Failure> {
        let handle = self.handle(client).await?;
        let request = agents::get::client::request::Frame { agent, relay: None };
        match agents::get::client::execute::execute(&handle, &request).await {
            Ok(agents::get::server::response::Frame::Found(found)) => Ok(found.name),
            Ok(_) => Ok(None),
            Err(error) => {
                self.forget().await;
                Err(Failure::Civilization(error.to_string()))
            }
        }
    }

    /// Send the agent `text` as a chat message, unwatched: `Ok` once the
    /// civilization says its program has it.
    pub async fn message(&self, client: &Client, agent: reference::Agent, text: &str) -> Result<(), Failure> {
        let handle = self.handle(client).await?;
        let request = message::client::request::Frame { agent, message: message::client::request::Message::Chat { content: vec![ContentBlock::text(text)] }, watch: None, relay: None };
        match message::client::execute::execute(&handle, &request).await {
            Ok(message::server::response::Frame::Delivered) => Ok(()),
            Ok(message::server::response::Frame::Forbidden) => Err(Failure::Civilization("the civilization does not let the Guild message that agent".to_string())),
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
