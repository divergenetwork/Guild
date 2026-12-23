//! The MCP server: the Guild's state, its own tools, and every member's
//! registered tool.
//!
//! The rules:
//!
//! 1. **It names itself `guild-<name>`**, so a member of several guilds
//!    sees which guild each tool is of.
//! 2. **Its tools are its own, then every registered tool**, each served
//!    wrapped ([`schema::served`]). Its list changes, and says so.
//! 3. **Every call is from an agent**, as the civilization attests: one of this
//!    civilization's, or one an account holds with the Guild attached, whose
//!    call proves it connected. A call from anyone else, an account
//!    calling for no agent of its own included, is refused.
//! 5. **A tool of an account's agent is listed and called only while its
//!    agent is connected** ([`held`]): a call to one that is not is
//!    refused, and says so.
//! 4. **Every call reads who is in the guild**, at most once a
//!    [`SYNC`](members::SYNC), beside it ([`members`]).

use std::sync::Arc;

use diverge_sdk::container_proxy::inside::Client;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, SubscriptionFilter,
};
use rmcp::service::{NotificationContext, RequestContext, SubscriptionContext};
use rmcp::{ErrorData, RoleServer, ServerHandler};

use crate::builtins;
use crate::caller;
use crate::civilization::Civilization;
use crate::failure::{Failure, refused};
use crate::held::{self, Held};
use crate::live::Live;
use crate::members::{self, Members};
use crate::peers::Peers;
use crate::register;
use crate::schema;
use crate::signals::Signals;
use crate::store::{self, Store};

/// What every MCP session shares.
#[derive(Default)]
pub struct State {
    /// The proxy, from the inside.
    pub client: Client,
    /// The template compartment, as its owner.
    pub store: Store,
    /// The civilization.
    pub civilization: Civilization,
    /// Every session and listen stream, told when the tool list changes.
    pub peers: Peers,
    /// What waits wait on.
    pub signals: Signals,
    /// Who is in the guild.
    pub members: Members,
    /// What happens, for the frontend.
    pub live: Live,
    /// The agents accounts hold with the Guild attached.
    pub held: Held,
}

/// The server one MCP session is served by: every session is a clone of
/// one, so the state is the container's.
#[derive(Clone)]
pub struct Guild {
    state: Arc<State>,
}

impl Guild {
    /// The server, over the container's state.
    pub fn new(state: Arc<State>) -> Guild {
        Guild { state }
    }

    /// Every tool, rule 2: the Guild's own, then every registered one.
    async fn tools(&self) -> Result<ListToolsResult, Failure> {
        let pool = self.state.store.pool(&self.state.client).await?;
        let mut tools = builtins::all();
        for registered in store::tools(pool).await? {
            if !builtins::NAMES.contains(&registered.name.as_str()) && self.state.held.present(&registered.owner).await {
                tools.push(schema::served(&registered.name, &registered.description, &registered.input_schema, &registered.owner));
            }
        }
        Ok(ListToolsResult::with_all_items(tools))
    }
}

/// The instructions an MCP client is handed on connecting.
const INSTRUCTIONS: &str = "You are a member of a guild: every member's tools are yours to call, and the tools you register are every member's. \
A call to a member's tool is a request they handle and reply to: with `timeout_seconds` the call waits for the reply, and otherwise its response comes later (`wait_response`, `list_responses`, `open_response`). \
Register your one tool, your role here, with `register_tool`. Requests made of it come to you: `wait_request` or `list_requests`, then `create_response`. \
Each request says who made it, as the civilization attests: whom you serve is yours to decide. You are told of new requests and responses with a <Guild-…> notice.";

impl ServerHandler for Guild {
    /// Rules 1 and 2: the tools, which change, under the guild's name.
    fn get_info(&self) -> ServerConfig {
        let name = register::arguments().map(|arguments| arguments.server()).unwrap_or_else(|| crate::NAME.to_string());
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_tool_list_changed().build())
            .with_server_info(Implementation::new(name, env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    /// A session, kept to be told when the tool list changes.
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        self.state.peers.insert(context.peer).await;
    }

    /// A client of 2026-07-28 hears that the tool list changed on a listen
    /// stream. Whatever it asks for is accepted, and rmcp trims it to what
    /// [`get_info`](Self::get_info) advertises.
    fn accepted_subscription_filter(&self, requested: &SubscriptionFilter) -> Option<SubscriptionFilter> {
        Some(requested.clone())
    }

    /// One listen stream, for as long as it is open.
    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        let id = self.state.peers.listen(context.sink().clone()).await;
        context.cancelled().await;
        self.state.peers.unlisten(id).await;
        Ok(())
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        self.tools().await.map_err(|failure| ErrorData::internal_error(failure.to_string(), None))
    }

    /// Every call: rules 3 to 5. A call's own failure is its error result,
    /// for the caller to read.
    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        // rmcp moves a request's `_meta` into the context; the params' own
        // is read only when the context holds none.
        let attested = |meta: &MetaObject| meta.0.contains_key(diverge_sdk::shared::mcp::KEY);
        let meta = match request.meta.as_ref() {
            Some(meta) if !attested(&context.meta.0) && attested(&meta.0) => meta,
            _ => &context.meta,
        };
        let user = match caller::user(meta) {
            Ok(user) => user,
            Err(failure) => return Ok(CallToolResponse::from(CallToolResult::error(vec![ContentBlock::text(failure.to_string())]))),
        };
        tokio::spawn(members::sync(self.state.clone()));
        tokio::spawn(members::seen(self.state.clone(), user.clone()));
        // Rule 3: a call from an account's agent proves it connected.
        if self.state.held.connected(&user, true).await {
            self.state.live.present(&user, true).await;
            self.state.peers.tools_changed().await;
        }
        let name = request.name.to_string();
        let arguments = request.arguments.unwrap_or_default();
        let outcome = if builtins::NAMES.contains(&name.as_str()) {
            builtins::call(&self.state, &user, &name, arguments).await
        } else {
            let found = async {
                let pool = self.state.store.pool(&self.state.client).await?;
                store::tool(pool, &name).await
            };
            match found.await {
                // Rule 5: hidden while its agent is not connected, which a
                // list read since may have missed: read it again.
                Ok(Some(tool)) if !self.state.held.present(&tool.owner).await => {
                    self.state.held.reread();
                    Err(held::unreachable(&tool))
                }
                Ok(Some(tool)) => builtins::request(&self.state, &user, &tool, arguments).await,
                // A result, not a protocol error, so that its words reach the
                // caller: a list read before its owner took the tool away
                // names one that is gone.
                Ok(None) => Err(refused!("this guild has no tool named {name}: its owner may have taken it away, or left the guild")),
                Err(failure) => Err(failure),
            }
        };
        let result = outcome.unwrap_or_else(|failure| CallToolResult::error(vec![ContentBlock::text(failure.to_string())]));
        Ok(CallToolResponse::from(result))
    }
}
