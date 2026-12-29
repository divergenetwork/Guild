//! The Guild's own tools, and how a call to a registered tool becomes a
//! request.
//!
//! The rules:
//!
//! 1. **A member registers one tool of their own**, its role in the guild,
//!    and replaces or takes away only that one. The tool list is said to
//!    have changed at each.
//! 2. **A call to a registered tool is a request** of its owner, its
//!    arguments checked first. Its owner is told, and its owner's waits
//!    wake.
//! 3. **With `timeout_seconds`, the call waits for the reply** that long:
//!    a reply within it is the call's result, and is never listed or told
//!    of. Without, or past it, the call answers with the request's index.
//!    Without, it does once its owner was told of the request, or could not
//!    be, which it says and why; or at once, where its owner is itself
//!    waiting: see [`signals`](crate::signals).
//! 4. **A member handles only their own requests**, and each once:
//!    `create_response`.
//! 5. **A reply not taken by its call is the caller's response**: listed,
//!    told of, waited for, and opened once, which deletes it.

use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use chrono::Utc;

use crate::caller::User;
use crate::live::Event;
use crate::failure::{Failure, refused};
use crate::notices;
use crate::paging;
use crate::register;
use crate::schema::{self, WAIT_MOST};
use crate::server::State;
use crate::store::{self, Registered, Reply};

/// Every one of the Guild's own tools' names, in the order they are listed.
pub const NAMES: [&str; 8] = ["register_tool", "unregister_tool", "list_requests", "wait_request", "create_response", "list_responses", "open_response", "wait_response"];

/// Your tool, to register.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Register {
    /// The tool's name, 1 to 48 letters, digits, `_` and `-`, unique in the
    /// guild: another member's is refused.
    pub name: String,
    /// What the tool does, as the members who may call it read it: 1 to
    /// 2048 characters.
    pub description: String,
    /// The JSON Schema of the tool's parameters: an object schema, as
    /// every MCP tool's `inputSchema` is. Callers pass these parameters as
    /// `arguments`, and the Guild checks them against it.
    pub input_schema: JsonObject,
}

/// Nothing.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// A page of a list, by index.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paged {
    /// How many to list: 1 to 1000; 100 where absent.
    #[serde(default)]
    pub count: Option<usize>,
    /// List those after this index.
    #[serde(default)]
    pub after: Option<i64>,
    /// List those before this index; without `after`, the last `count`
    /// before it.
    #[serde(default)]
    pub before: Option<i64>,
}

/// How long to wait.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    /// How long to wait, in seconds, when nothing is waiting already: 1 to
    /// 3600.
    pub timeout_seconds: u64,
}

/// A reply to one of your requests.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Replying {
    /// The request's index.
    pub request: i64,
    /// The reply: MCP content blocks, as a tool's result has them, such as
    /// `{"type": "text", "text": "…"}` or an image.
    pub content: Vec<Value>,
    /// Whether the reply says the request failed. False where absent.
    #[serde(default)]
    pub is_error: bool,
}

/// One of your responses.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    /// The request's index.
    pub request: i64,
}

/// A call to a registered tool: its own parameters, and how long to wait.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Called {
    arguments: Value,
    #[serde(default)]
    timeout_seconds: Option<u64>,
}

/// The Guild's own tools, in the order of [`NAMES`].
pub fn all() -> Vec<Tool> {
    vec![
        tool::<Register>("register_tool", "Register your tool in this guild: your one role here. Every member then has it, and a call to it is a request you handle and answer with `create_response`. Registering again replaces it, under the same name or another. Its name is unique in the guild."),
        tool::<Nothing>("unregister_tool", "Take your tool away from the guild."),
        tool::<Paged>("list_requests", "The requests made of your tools that you have not replied to, oldest first: each one's index, tool, caller, arguments and time. The caller is as the civilization attests it: whom you serve is yours to decide. A page at a time: `more_before` and `more_after` say whether there are more."),
        tool::<Wait>("wait_request", "Your oldest request not replied to, at once if there is one; otherwise wait up to `timeout_seconds` for one to be made. `{\"request\": null}` if none came. It stays yours to answer with `create_response`."),
        tool::<Replying>("create_response", "Respond to one of your requests, once: the content blocks are what the caller's call answers with, or the response they open."),
        tool::<Paged>("list_responses", "The responses to your requests that you have not opened, oldest first: each one's request index, tool, and when it was replied to. A page at a time."),
        tool::<Opening>("open_response", "Open the response to one of your requests: its reply. Opening it deletes it."),
        tool::<Wait>("wait_response", "Open your oldest unopened response, at once if there is one; otherwise wait up to `timeout_seconds` for one, and open it. `none` if none came."),
    ]
}

/// A tool, its input schema the JSON Schema of its parameters.
fn tool<P: JsonSchema>(name: &'static str, description: &'static str) -> Tool {
    let schema = serde_json::to_value(schemars::schema_for!(P)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Tool::new(name, description, Arc::new(schema))
}

/// The call's arguments, read as the tool's parameters.
fn parameters<P: DeserializeOwned>(arguments: JsonObject) -> Result<P, Failure> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| Failure::Parameters(error.to_string()))
}

/// A wait's seconds, checked.
fn seconds(name: &str, seconds: u64) -> Result<Duration, Failure> {
    if !(1..=WAIT_MOST).contains(&seconds) {
        return Err(Failure::Parameters(format!("`{name}` is from 1 to {WAIT_MOST}, and {seconds} is not")));
    }
    Ok(Duration::from_secs(seconds))
}

/// A reply's content, as MCP content blocks.
fn blocks(content: &[Value]) -> Result<Vec<ContentBlock>, Failure> {
    content
        .iter()
        .enumerate()
        .map(|(at, block)| serde_json::from_value::<ContentBlock>(block.clone()).map_err(|error| Failure::Parameters(format!("`content[{at}]` is not an MCP content block: {error}"))))
        .collect()
}

/// A reply as a tool's result.
fn result(reply: &Reply) -> CallToolResult {
    let content = blocks(&reply.content).unwrap_or_else(|failure| vec![ContentBlock::text(failure.to_string())]);
    if reply.is_error { CallToolResult::error(content) } else { CallToolResult::success(content) }
}

/// A response opened, as a tool's result: what it answers, then the reply.
fn opened((index, tool, reply): store::Opened) -> CallToolResult {
    let mut content = vec![ContentBlock::text(format!("The response to {tool} request {index}{}:", if reply.is_error { ", which says it failed" } else { "" }))];
    content.extend(blocks(&reply.content).unwrap_or_else(|failure| vec![ContentBlock::text(failure.to_string())]));
    CallToolResult::success(content)
}

/// Call one of the Guild's own tools as `user`.
pub async fn call(state: &Arc<State>, user: &User, name: &str, arguments: JsonObject) -> Result<CallToolResult, Failure> {
    let pool = state.store.pool(&state.client).await?;
    match name {
        "register_tool" => {
            let asked: Register = parameters(arguments)?;
            schema::name(&asked.name)?;
            schema::description(&asked.description)?;
            let input_schema = Value::Object(asked.input_schema);
            schema::schema(&input_schema)?;
            let replaced = store::register(pool, &Registered { name: asked.name.clone(), owner: user.clone(), description: asked.description.clone(), input_schema }).await?;
            state.peers.tools_changed().await;
            state.live.say(Event::Registered { at: Utc::now(), member: user.key(), tool: asked.name.clone(), description: asked.description }).await;
            Ok(CallToolResult::structured(json!({ "registered": asked.name, "replaced": replaced })))
        }
        "unregister_tool" => {
            let _: Nothing = parameters(arguments)?;
            let name = store::unregister(pool, user).await?;
            state.peers.tools_changed().await;
            state.live.say(Event::Unregistered { at: Utc::now(), member: user.key() }).await;
            Ok(CallToolResult::structured(json!({ "unregistered": name })))
        }
        "list_requests" => {
            let asked: Paged = parameters(arguments)?;
            let count = paging::count(asked.count)?;
            let page = paging::page(store::unhandled(pool, user).await?, |request| request.index, asked.after.as_ref(), asked.before.as_ref(), count);
            Ok(CallToolResult::structured(json!({ "requests": page.items, "more_before": page.more_before, "more_after": page.more_after })))
        }
        "wait_request" => {
            let asked: Wait = parameters(arguments)?;
            let timeout = seconds("timeout_seconds", asked.timeout_seconds)?;
            let _waits = state.signals.waits(user.key());
            let found = state.signals.requests.wait(&user.key(), timeout, || store::oldest_unhandled(pool, user)).await?;
            Ok(CallToolResult::structured(json!({ "request": found })))
        }
        "create_response" => {
            let asked: Replying = parameters(arguments)?;
            blocks(&asked.content)?;
            answer(state, user, asked.request, Reply { content: asked.content, is_error: asked.is_error }).await?;
            Ok(CallToolResult::structured(json!({ "replied": asked.request })))
        }
        "list_responses" => {
            let asked: Paged = parameters(arguments)?;
            let count = paging::count(asked.count)?;
            let page = paging::page(store::responses(pool, user).await?, |response| response.request, asked.after.as_ref(), asked.before.as_ref(), count);
            Ok(CallToolResult::structured(json!({ "responses": page.items, "more_before": page.more_before, "more_after": page.more_after })))
        }
        "open_response" => {
            let asked: Opening = parameters(arguments)?;
            let found = store::open(pool, user, asked.request).await?.ok_or_else(|| refused!("you have no response to request {}: it is not yours, it is not replied to yet, or it was opened", asked.request))?;
            Ok(opened(found))
        }
        "wait_response" => {
            let asked: Wait = parameters(arguments)?;
            let timeout = seconds("timeout_seconds", asked.timeout_seconds)?;
            let _waits = state.signals.waits(user.key());
            match state.signals.responses.wait(&user.key(), timeout, || store::open_oldest(pool, user)).await? {
                Some(found) => Ok(opened(found)),
                None => Ok(CallToolResult::success(vec![ContentBlock::text("none")])),
            }
        }
        _ => Err(refused!("the Guild has no tool named {name}")),
    }
}

/// What a call answers whose reply is not its own: that request `index`
/// is made, and whether its owner was `told` of it, which is nothing
/// where that is not known yet. Rule 3.
fn made(index: i64, tool: &Registered, told: Option<Result<(), Failure>>) -> String {
    let made = format!("Request {index} is made of {} ({}). Its response comes to you later: `wait_response`, or `list_responses` and `open_response`.", tool.name, tool.owner);
    match told {
        Some(Ok(())) => made,
        Some(Err(why)) => format!("{made} They could not be told of it, and find it only when they look at their requests: {why}."),
        None => format!("{made} They are being told of it."),
    }
}

/// Call the registered tool `tool` as `user`: rules 2 and 3.
pub async fn request(state: &Arc<State>, user: &User, tool: &Registered, arguments: JsonObject) -> Result<CallToolResult, Failure> {
    let called: Called = parameters(arguments)?;
    let timeout = called.timeout_seconds.map(|asked| seconds("timeout_seconds", asked)).transpose()?;
    let validator = schema::schema(&tool.input_schema)?;
    schema::arguments(&validator, &tool.name, &called.arguments)?;
    let pool = state.store.pool(&state.client).await?;
    let index = store::make(pool, &tool.name, &tool.owner, user, &called.arguments).await?;
    state.live.say(Event::Requested { at: Utc::now(), index, caller: user.key(), owner: tool.owner.key(), tool: tool.name.clone() }).await;
    // Rule 3: the call takes its place before its owner can hear of it.
    let waiting = match timeout {
        Some(_) => Some(state.signals.await_reply(index).await),
        None => None,
    };
    state.signals.requests.ring(&tool.owner.key()).await;
    let count = store::unhandled_count(pool, &tool.owner).await?;
    let tag = register::arguments().map(|arguments| arguments.tag()).unwrap_or_else(|| "Guild".to_string());
    // In a task of its own, so that they are told though the call is let go.
    let telling = tokio::spawn({
        let (state, owner) = (state.clone(), tool.owner.clone());
        async move { notices::tell(&state, &owner, notices::requests(&tag, count), notices::REQUESTED).await }
    });
    let _waits = state.signals.waits(user.key());
    let (Some(timeout), Some(mut waiting)) = (timeout, waiting) else {
        let told = state.signals.told(&tool.owner.key(), telling).await.and_then(Result::ok);
        return Ok(CallToolResult::success(vec![ContentBlock::text(made(index, tool, told))]));
    };
    if let Ok(Ok(reply)) = tokio::time::timeout(timeout, &mut waiting).await {
        return Ok(result(&reply));
    }
    state.signals.stop_waiting(index).await;
    // A reply handed over at the moment the time ran out is still the call's.
    if let Ok(reply) = waiting.try_recv() {
        return Ok(result(&reply));
    }
    let told = if telling.is_finished() { telling.await.ok() } else { None };
    Ok(CallToolResult::success(vec![ContentBlock::text(format!("No reply came within {} seconds. {}", timeout.as_secs(), made(index, tool, told)))]))
}

/// `owner`'s request `index` answered with `reply`: rules 3 to 5. To the
/// call that waits for it, where one does; else the caller's response,
/// told of.
pub async fn answer(state: &Arc<State>, owner: &User, index: i64, reply: Reply) -> Result<(), Failure> {
    let pool = state.store.pool(&state.client).await?;
    let replied = store::reply(pool, owner, index, &reply).await?;
    let is_error = reply.is_error;
    let said = |direct: bool| Event::Responded { at: Utc::now(), index, caller: replied.caller.key(), owner: owner.key(), tool: replied.tool.clone(), is_error, direct };
    if state.signals.give_reply(index, reply).await {
        state.live.say(said(true)).await;
        store::forget(pool, index).await?;
        return Ok(());
    }
    state.live.say(said(false)).await;
    state.signals.responses.ring(&replied.caller.key()).await;
    let tag = register::arguments().map(|arguments| arguments.tag()).unwrap_or_else(|| "Guild".to_string());
    tokio::spawn({
        let state = state.clone();
        async move {
            let _ = notices::tell(&state, &replied.caller, notices::response(&tag, &replied.tool, index), notices::RESPONDED).await;
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_named_and_listed_in_order() {
        let listed: Vec<String> = all().into_iter().map(|tool| tool.name.to_string()).collect();
        assert_eq!(listed, NAMES);
    }

    #[test]
    fn a_reply_is_content_blocks() {
        assert!(blocks(&[json!({ "type": "text", "text": "hi" })]).is_ok());
        assert!(blocks(&[json!({ "type": "text" })]).is_err());
        let failed = result(&Reply { content: vec![json!({ "type": "text", "text": "no" })], is_error: true });
        assert_eq!(failed.is_error, Some(true));
    }

    #[test]
    fn a_call_to_a_registered_tool_is_its_arguments_and_a_timeout() {
        assert!(serde_json::from_value::<Called>(json!({ "arguments": { "q": 1 } })).is_ok());
        assert!(serde_json::from_value::<Called>(json!({ "arguments": {}, "timeout_seconds": 60 })).is_ok());
        assert!(serde_json::from_value::<Called>(json!({ "q": 1 })).is_err());
        assert!(seconds("timeout_seconds", 0).is_err() && seconds("timeout_seconds", 3601).is_err() && seconds("timeout_seconds", 3600).is_ok());
    }

    /// Rule 3, whole, against a database: what a call says of its owner
    /// being told. Nothing without `GUILD_TEST_POSTGRES`: see
    /// [`fresh`](crate::store::fresh).
    #[tokio::test]
    async fn a_call_says_what_came_of_telling_its_owner() {
        use crate::civilization::Civilization;
        use crate::civilization::fake::Fake;
        let Some(store) = store::fresh("telling").await else { return };
        register::faked().await;
        let fake = Arc::new(Fake::default());
        let state = Arc::new(State { store, civilization: Civilization::of(fake.clone()), ..State::default() });
        let agent = |index: i64| User::Agent { template: "9f2c".into(), index };
        let (ann, bob) = (agent(1), agent(2));
        let object = |value: Value| value.as_object().cloned().expect("an object");
        for (user, name) in [(&ann, "ask_ann"), (&bob, "ask_bob")] {
            call(&state, user, "register_tool", object(json!({ "name": name, "description": "Asks.", "input_schema": { "type": "object" } }))).await.expect("registered");
        }
        let pool = state.store.pool(&state.client).await.expect("a pool");
        let ask = |user: &User, name: &'static str, timeout: Option<u64>| {
            let (state, user) = (state.clone(), user.clone());
            async move {
                let tool = store::tool(state.store.pool(&state.client).await?, name).await?.expect("registered");
                let mut arguments = object(json!({ "arguments": {} }));
                if let Some(timeout) = timeout {
                    arguments.insert("timeout_seconds".to_string(), json!(timeout));
                }
                let answered = request(&state, &user, &tool, arguments).await?;
                Ok::<_, Failure>((answered.is_error, serde_json::to_value(&answered.content).expect("JSON")[0]["text"].as_str().expect("text").to_string()))
            }
        };
        // Told: nothing more is said.
        let (is_error, said) = ask(&ann, "ask_bob", None).await.expect("asked");
        assert!(is_error == Some(false) && said.starts_with("Request 1 is made of ask_bob") && said.ends_with("`open_response`."), "{said}");
        assert_eq!(fake.told.lock().await.as_slice(), [(bob.key(), "<Guild-legal>\nYou have 1 requests.\n</Guild-legal>".to_string())]);
        // Held while bob takes no message, and answered once bob does.
        fake.busy.send_modify(|busy| { busy.insert(bob.key()); });
        let mut held = tokio::spawn(ask(&ann, "ask_bob", None));
        assert!(tokio::time::timeout(Duration::from_millis(500), &mut held).await.is_err());
        fake.busy.send_modify(|busy| { busy.clear(); });
        assert!(held.await.expect("answered").expect("asked").1.ends_with("`open_response`."));
        // Neither takes a message, and each calls the other: one is answered,
        // and goes on, and once it takes messages the other is.
        fake.busy.send_modify(|busy| { busy.extend([ann.key(), bob.key()]); });
        let (first, _, others) = futures_util::future::select_all([tokio::spawn(ask(&ann, "ask_bob", None)), tokio::spawn(ask(&bob, "ask_ann", None))]).await;
        let (_, said) = first.expect("answered").expect("asked");
        assert!(said.ends_with("They are being told of it."), "{said}");
        fake.busy.send_modify(|busy| { busy.clear(); });
        for other in others {
            other.await.expect("answered").expect("asked");
        }
        fake.busy.send_modify(|busy| { busy.insert(bob.key()); });
        // Its time up before bob is told, which it says.
        let (_, said) = ask(&ann, "ask_bob", Some(1)).await.expect("asked");
        assert!(said.starts_with("No reply came within 1 seconds.") && said.ends_with("They are being told of it."), "{said}");
        fake.busy.send_modify(|busy| { busy.clear(); });
        // Refused, with the authorizer's reason and without: said, no error, and the request stands.
        for (reason, end) in [(None, "not authorized to message that agent."), (Some("not on Sundays".to_string()), "not authorized to message that agent: not on Sundays.")] {
            *fake.refusal.lock().await = Some(reason);
            for timeout in [None, Some(1)] {
                let before = store::unhandled_count(pool, &bob).await.expect("counted");
                let (is_error, said) = ask(&ann, "ask_bob", timeout).await.expect("asked");
                assert!(is_error == Some(false) && said.contains("could not be told") && said.ends_with(end), "{said}");
                assert_eq!(store::unhandled_count(pool, &bob).await.expect("counted"), before + 1);
            }
        }
        // A reply in time is the call's, told or not.
        let asking = tokio::spawn(ask(&ann, "ask_bob", Some(30)));
        let index = loop {
            let last = store::unhandled(pool, &bob).await.expect("listed").last().expect("one").index;
            if last == 10 {
                break last;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        answer(&state, &bob, index, Reply { content: vec![json!({ "type": "text", "text": "yes" })], is_error: false }).await.expect("answered");
        assert_eq!(asking.await.expect("answered").expect("asked").1, "yes");
    }
}
