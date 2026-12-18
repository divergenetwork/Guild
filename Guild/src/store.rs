//! What the Guild keeps, in its template's compartment, schema `guild`: the
//! registered tools, the requests and their responses, and the notices
//! owed to accounts.
//!
//! The rules:
//!
//! 1. **A tool is its name, its owner, its description and its schema.**
//!    A member has one tool at most, and names are unique: one member's
//!    name is never another's. A member registering again replaces its
//!    tool, under the same name or another.
//! 2. **A request is made of one tool**, by one caller, of the tool's owner,
//!    with its arguments, and numbered: its index. It is unhandled until its
//!    owner replies, once.
//! 3. **A reply is a response**, the caller's, until the caller opens it,
//!    which deletes the request; or until it is given straight to the call
//!    that waited for it, which deletes it at once.
//! 4. **A notice owed to an account** is kept until its next call takes it.

use chrono::{DateTime, Utc};
use diverge_sdk::container_proxy::inside::{Client, Scope};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use sqlx::types::Json;
use tokio::sync::OnceCell;

use crate::caller::User;
use crate::failure::{Failure, refused};

/// The schema, made when the pool is.
const DDL: &str = "
CREATE SCHEMA IF NOT EXISTS guild;
CREATE TABLE IF NOT EXISTS guild.tools (
    name         TEXT PRIMARY KEY,
    owner_key    TEXT NOT NULL UNIQUE,
    owner        JSONB NOT NULL,
    description  TEXT NOT NULL,
    input_schema JSONB NOT NULL,
    registered   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS guild.requests (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tool       TEXT NOT NULL,
    owner_key  TEXT NOT NULL,
    owner      JSONB NOT NULL,
    caller_key TEXT NOT NULL,
    caller     JSONB NOT NULL,
    arguments  JSONB NOT NULL,
    created    TIMESTAMPTZ NOT NULL DEFAULT now(),
    reply      JSONB,
    replied    TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS requests_unhandled ON guild.requests (owner_key, id) WHERE replied IS NULL;
CREATE INDEX IF NOT EXISTS requests_responses ON guild.requests (caller_key, id) WHERE replied IS NOT NULL;
CREATE TABLE IF NOT EXISTS guild.notices (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_key TEXT NOT NULL,
    text        TEXT NOT NULL
);
";

/// The pool, made, and the schema with it, on first use.
#[derive(Default)]
pub struct Store {
    pool: OnceCell<PgPool>,
}

impl Store {
    /// The pool, as the compartment's owner.
    pub async fn pool(&self, client: &Client) -> Result<&PgPool, Failure> {
        self.pool
            .get_or_try_init(|| async {
                let pool = PgPoolOptions::new().max_connections(8).connect(&client.postgres_url(Scope::Template)).await?;
                sqlx::raw_sql(DDL).execute(&pool).await?;
                Ok::<_, sqlx::Error>(pool)
            })
            .await
            .map_err(Failure::from)
    }
}

/// A registered tool: rule 1.
#[derive(Debug, Clone)]
pub struct Registered {
    pub name: String,
    pub owner: User,
    pub description: String,
    pub input_schema: Value,
}

/// Every registered tool, by name.
pub async fn tools(pool: &PgPool) -> Result<Vec<Registered>, Failure> {
    let rows: Vec<(String, Json<User>, String, Json<Value>)> = sqlx::query_as("SELECT name, owner, description, input_schema FROM guild.tools ORDER BY name").fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(name, owner, description, input_schema)| Registered { name, owner: owner.0, description, input_schema: input_schema.0 }).collect())
}

/// The tool named `name`, if one is registered.
pub async fn tool(pool: &PgPool, name: &str) -> Result<Option<Registered>, Failure> {
    let row: Option<(String, Json<User>, String, Json<Value>)> = sqlx::query_as("SELECT name, owner, description, input_schema FROM guild.tools WHERE name = $1").bind(name).fetch_optional(pool).await?;
    Ok(row.map(|(name, owner, description, input_schema)| Registered { name, owner: owner.0, description, input_schema: input_schema.0 }))
}

/// `owner`'s one tool registered, replacing the one it had, under the same
/// name or another: rule 1. Refused where another member owns the name.
/// The name of the tool it replaced, if any.
pub async fn register(pool: &PgPool, tool: &Registered) -> Result<Option<String>, Failure> {
    let mut transaction = pool.begin().await?;
    let holder: Option<String> = sqlx::query_scalar("SELECT owner_key FROM guild.tools WHERE name = $1 FOR UPDATE").bind(&tool.name).fetch_optional(&mut *transaction).await?;
    if holder.is_some_and(|holder| holder != tool.owner.key()) {
        return Err(refused!("another member of the guild has registered a tool named {:?}", tool.name));
    }
    let replaced: Option<String> = sqlx::query_scalar("DELETE FROM guild.tools WHERE owner_key = $1 RETURNING name").bind(tool.owner.key()).fetch_optional(&mut *transaction).await?;
    sqlx::query("INSERT INTO guild.tools (name, owner_key, owner, description, input_schema) VALUES ($1, $2, $3, $4, $5)")
        .bind(&tool.name)
        .bind(tool.owner.key())
        .bind(Json(&tool.owner))
        .bind(&tool.description)
        .bind(Json(&tool.input_schema))
        .execute(&mut *transaction)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(database) if database.is_unique_violation() => refused!("another member of the guild has registered a tool named {:?}", tool.name),
            _ => Failure::from(error),
        })?;
    transaction.commit().await?;
    Ok(replaced)
}

/// `owner`'s tool taken away: its name. Refused where `owner` has none.
pub async fn unregister(pool: &PgPool, owner: &User) -> Result<String, Failure> {
    let removed: Option<String> = sqlx::query_scalar("DELETE FROM guild.tools WHERE owner_key = $1 RETURNING name").bind(owner.key()).fetch_optional(pool).await?;
    removed.ok_or_else(|| refused!("you have no tool registered in this guild"))
}

/// Every tool `owner` registered taken away: the names.
pub async fn unregister_all(pool: &PgPool, owner: &User) -> Result<Vec<String>, Failure> {
    Ok(sqlx::query_scalar("DELETE FROM guild.tools WHERE owner_key = $1 RETURNING name").bind(owner.key()).fetch_all(pool).await?)
}

/// Everyone who owns a registered tool.
pub async fn owners(pool: &PgPool) -> Result<Vec<User>, Failure> {
    let rows: Vec<(Json<User>,)> = sqlx::query_as("SELECT DISTINCT ON (owner_key) owner FROM guild.tools ORDER BY owner_key").fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(owner,)| owner.0).collect())
}

/// A request, as its owner lists it: rule 2.
#[derive(Debug, Clone, Serialize)]
pub struct Request {
    pub index: i64,
    pub tool: String,
    pub caller: User,
    pub arguments: Value,
    pub created: DateTime<Utc>,
}

/// A request's row.
type RequestRow = (i64, String, Json<User>, Json<Value>, DateTime<Utc>);

fn request((index, tool, caller, arguments, created): RequestRow) -> Request {
    Request { index, tool, caller: caller.0, arguments: arguments.0, created }
}

/// A request made of `tool`, which `owner` serves, by `caller`: its index.
pub async fn make(pool: &PgPool, tool: &str, owner: &User, caller: &User, arguments: &Value) -> Result<i64, Failure> {
    Ok(sqlx::query_scalar("INSERT INTO guild.requests (tool, owner_key, owner, caller_key, caller, arguments) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id")
        .bind(tool)
        .bind(owner.key())
        .bind(Json(owner))
        .bind(caller.key())
        .bind(Json(caller))
        .bind(Json(arguments))
        .fetch_one(pool)
        .await?)
}

/// `owner`'s unhandled requests, oldest first.
pub async fn unhandled(pool: &PgPool, owner: &User) -> Result<Vec<Request>, Failure> {
    let rows: Vec<RequestRow> = sqlx::query_as("SELECT id, tool, caller, arguments, created FROM guild.requests WHERE owner_key = $1 AND replied IS NULL ORDER BY id").bind(owner.key()).fetch_all(pool).await?;
    Ok(rows.into_iter().map(request).collect())
}

/// How many requests `owner` has not handled.
pub async fn unhandled_count(pool: &PgPool, owner: &User) -> Result<i64, Failure> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM guild.requests WHERE owner_key = $1 AND replied IS NULL").bind(owner.key()).fetch_one(pool).await?)
}

/// `owner`'s oldest unhandled request, if any.
pub async fn oldest_unhandled(pool: &PgPool, owner: &User) -> Result<Option<Request>, Failure> {
    let row: Option<RequestRow> = sqlx::query_as("SELECT id, tool, caller, arguments, created FROM guild.requests WHERE owner_key = $1 AND replied IS NULL ORDER BY id LIMIT 1").bind(owner.key()).fetch_optional(pool).await?;
    Ok(row.map(request))
}

/// A reply, as a response carries it: rule 3.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Reply {
    pub content: Vec<Value>,
    pub is_error: bool,
}

/// A request replied to: whose it is, and of which tool.
#[derive(Debug, Clone)]
pub struct Replied {
    pub caller: User,
    pub tool: String,
}

/// `owner`'s request `index` replied to with `reply`, once: rules 2 and 3.
/// Refused where it is not `owner`'s, or is replied to already.
pub async fn reply(pool: &PgPool, owner: &User, index: i64, reply: &Reply) -> Result<Replied, Failure> {
    let row: Option<(Json<User>, String)> = sqlx::query_as("UPDATE guild.requests SET reply = $3, replied = now() WHERE id = $1 AND owner_key = $2 AND replied IS NULL RETURNING caller, tool")
        .bind(index)
        .bind(owner.key())
        .bind(Json(reply))
        .fetch_optional(pool)
        .await?;
    let (caller, tool) = row.ok_or_else(|| refused!("you have no unhandled request {index}: it is another member's, it is replied to already, or there is none"))?;
    Ok(Replied { caller: caller.0, tool })
}

/// A request deleted: its response given straight to its call (rule 3).
pub async fn forget(pool: &PgPool, index: i64) -> Result<(), Failure> {
    sqlx::query("DELETE FROM guild.requests WHERE id = $1").bind(index).execute(pool).await?;
    Ok(())
}

/// The unhandled requests made of `owner`'s tools: index, caller and tool.
pub async fn orphaned(pool: &PgPool, owner: &User) -> Result<Vec<(i64, User, String)>, Failure> {
    let rows: Vec<(i64, Json<User>, String)> = sqlx::query_as("SELECT id, caller, tool FROM guild.requests WHERE owner_key = $1 AND replied IS NULL ORDER BY id").bind(owner.key()).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(index, caller, tool)| (index, caller.0, tool)).collect())
}

/// A response, as its caller lists it: rule 3.
#[derive(Debug, Clone, Serialize)]
pub struct Response {
    pub request: i64,
    pub tool: String,
    pub replied: DateTime<Utc>,
}

/// `caller`'s unopened responses, oldest first.
pub async fn responses(pool: &PgPool, caller: &User) -> Result<Vec<Response>, Failure> {
    let rows: Vec<(i64, String, DateTime<Utc>)> = sqlx::query_as("SELECT id, tool, replied FROM guild.requests WHERE caller_key = $1 AND replied IS NOT NULL ORDER BY id").bind(caller.key()).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(request, tool, replied)| Response { request, tool, replied }).collect())
}

/// A response opened: its request deleted, and its tool and reply.
pub type Opened = (i64, String, Reply);

/// `caller`'s response to request `index`, opened (rule 3); none where it
/// has none.
pub async fn open(pool: &PgPool, caller: &User, index: i64) -> Result<Option<Opened>, Failure> {
    let row: Option<(i64, String, Json<Reply>)> = sqlx::query_as("DELETE FROM guild.requests WHERE id = $1 AND caller_key = $2 AND replied IS NOT NULL RETURNING id, tool, reply").bind(index).bind(caller.key()).fetch_optional(pool).await?;
    Ok(row.map(|(index, tool, reply)| (index, tool, reply.0)))
}

/// `caller`'s oldest response, opened; none where it has none.
pub async fn open_oldest(pool: &PgPool, caller: &User) -> Result<Option<Opened>, Failure> {
    let row: Option<(i64, String, Json<Reply>)> = sqlx::query_as(
        "DELETE FROM guild.requests WHERE id = (SELECT id FROM guild.requests WHERE caller_key = $1 AND replied IS NOT NULL ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id, tool, reply",
    )
    .bind(caller.key())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(index, tool, reply)| (index, tool, reply.0)))
}

/// A notice owed to an account: rule 4.
pub async fn owe(pool: &PgPool, account: &User, text: &str) -> Result<(), Failure> {
    sqlx::query("INSERT INTO guild.notices (account_key, text) VALUES ($1, $2)").bind(account.key()).bind(text).execute(pool).await?;
    Ok(())
}

/// The notices owed to an account, taken, oldest first: rule 4.
pub async fn owed(pool: &PgPool, account: &User) -> Result<Vec<String>, Failure> {
    let rows: Vec<(i64, String)> = sqlx::query_as("DELETE FROM guild.notices WHERE account_key = $1 RETURNING id, text").bind(account.key()).fetch_all(pool).await?;
    let mut rows = rows;
    rows.sort_by_key(|(id, _)| *id);
    Ok(rows.into_iter().map(|(_, text)| text).collect())
}
