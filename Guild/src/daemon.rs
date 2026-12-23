//! The daemon, as the Guild reaches it: the agents that have it, the agents
//! accounts hold with it attached, and a chat message to one of them.
//!
//! The connection is dialled on first use, kept, and dialled again when an
//! ask finds it gone. One list is held open: the agents accounts hold with
//! the Guild attached ([`held`](crate::held)), for as long as it is read.

use std::collections::BTreeSet;

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::daemon::client::Cancel;
use diverge_sdk::daemon::endpoints::accounts;
use diverge_sdk::daemon::endpoints::agents::{self, message};
use diverge_sdk::daemon::endpoints::tools;
use diverge_sdk::daemon::reference;
use diverge_sdk::wire::client::handle::Handle;
use rmcp::model::ContentBlock;
use tokio::sync::Mutex;

use crate::caller::User;
use crate::failure::Failure;
use crate::register;

/// The connection to the daemon.
#[derive(Default)]
pub struct Daemon {
    handle: Mutex<Option<Handle>>,
}

impl Daemon {
    /// The handle held, or a new one dialled.
    async fn handle(&self, client: &Client) -> Result<Handle, Failure> {
        let mut held = self.handle.lock().await;
        if let Some(handle) = held.as_ref() {
            return Ok(handle.clone());
        }
        let handle = client.daemon().await.map_err(|error| Failure::Daemon(error.to_string()))?;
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
            Ok(tools::get::server::response::Frame::NotFound) => return Err(Failure::Daemon("the daemon has no record of the Guild".to_string())),
            Ok(tools::get::server::response::Frame::Forbidden) => return Err(Failure::Daemon("the daemon does not let the Guild read its own record".to_string())),
            Ok(tools::get::server::response::Frame::Error(error)) => return Err(Failure::Daemon(error.0.to_string())),
            Err(error) => {
                self.forget().await;
                return Err(Failure::Daemon(error.to_string()));
            }
        };
        Ok(found.agents.iter().map(|attached| User::Agent { template: attached.agent.template.clone(), index: attached.agent.index as i64 }).collect())
    }

    /// The agent's name, where it has one.
    pub async fn name(&self, client: &Client, agent: reference::Agent) -> Result<Option<String>, Failure> {
        let handle = self.handle(client).await?;
        let request = agents::get::client::request::Frame { agent, relay: None };
        match agents::get::client::execute::execute(&handle, &request).await {
            // An agent deleted, still held elsewhere, is named no longer.
            Ok(agents::get::server::response::Frame::Found(item)) => Ok(item.agent().and_then(|agent| agent.name.clone())),
            Ok(_) => Ok(None),
            Err(error) => {
                self.forget().await;
                Err(Failure::Daemon(error.to_string()))
            }
        }
    }

    /// Send `user` `text` as a chat message, unwatched: `Ok` once the daemon
    /// says its program has it. An agent of this daemon's is named by its
    /// template and index; an account's agent by its four members, beside
    /// the account, and reached over the connect its daemon holds for it.
    pub async fn message(&self, client: &Client, user: &User, text: &str) -> Result<(), Failure> {
        let (agent, account) = match (user.agent(), user.held()) {
            (Some(agent), _) => (message::client::request::Recipient::Here(agent), None),
            (None, Some((account, agent))) => (message::client::request::Recipient::Held(agent), Some(message::client::request::Account { identity: account })),
            (None, None) => return Err(Failure::Daemon(format!("{user} cannot be messaged"))),
        };
        let handle = self.handle(client).await?;
        let request = message::client::request::Frame { agent, account, message: message::client::request::Message::Chat { content: vec![ContentBlock::text(text)] }, watch: None, relay: None };
        match message::client::execute::execute(&handle, &request).await {
            Ok(message::server::response::Frame::Delivered) => Ok(()),
            Ok(message::server::response::Frame::Forbidden) => Err(Failure::Daemon("the daemon does not let the Guild message that agent".to_string())),
            Ok(message::server::response::Frame::Error(error)) => Err(Failure::Daemon(error.0.to_string())),
            Ok(message::server::response::Frame::NoChat) => Err(Failure::Daemon("the agent's image takes no chat message".to_string())),
            Ok(message::server::response::Frame::NotConnected) => Err(Failure::Daemon("the agent's daemon holds no connect to the Guild for it now".to_string())),
            Ok(other) => Err(Failure::Daemon(format!("the message was not delivered: {other:?}"))),
            Err(error) => {
                self.forget().await;
                Err(Failure::Daemon(error.to_string()))
            }
        }
    }

    /// The agents accounts hold with the Guild, of `template`, attached:
    /// a list held open, every one now and then each change, and what
    /// lets it go. See [`held`](crate::held).
    pub async fn held(&self, client: &Client, template: &str) -> Result<(accounts::agents::list::client::execute::ExecuteStream, Cancel), Failure> {
        let request = accounts::agents::list::client::request::Frame {
            filter: accounts::agents::list::client::request::Filter { tools: vec![template.to_string()], ..Default::default() },
            count: None,
            relay: None,
        };
        let handle = self.handle(client).await?;
        match accounts::agents::list::client::execute::execute(&handle, &request).await {
            Ok(opened) => Ok(opened),
            Err(error) => {
                self.forget().await;
                Err(Failure::Daemon(error.to_string()))
            }
        }
    }
}
