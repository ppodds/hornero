//! What every test needs: an app on its own in-memory database, logged-in users, and their
//! groups.

use std::ops::Deref;

use hornero::axum::http::StatusCode;
use hornero_testing::{TestApp, TestClient};
use ledger::app::DatabaseConfig;
use ledger::auth::dto::User;
use ledger::auth::session::COOKIE;
use ledger::auth::{AuthConfig, PasswordConfig};
use ledger::entity::Kind;
use ledger::entity::category::Category;
use ledger::group::dto::{CreatedInvite, Group, GroupSummary};
use ledger::settlement::dto::Balances;
use ledger::transaction::dto::Transaction;
use serde_json::{Value, json};
use tower_sessions::cookie::Cookie;

pub const PASSWORD: &str = "correct horse battery";

/// Every test gets its own in-memory database instead of the file configured in `config.toml`.
/// One connection: each connection to `sqlite::memory:` is a database of its own. A query that
/// waits for it while a database transaction holds it never gets it, so it fails fast instead of
/// after sqlx's 30 seconds: that is a service reaching for `self.db.conn()` in a transaction.
pub fn in_memory() -> DatabaseConfig {
    DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        acquire_timeout_secs: Some(2),
    }
}

/// Argon2 at its cheapest: the tests check the flow, not the cost.
pub fn cheap_auth() -> AuthConfig {
    AuthConfig {
        session_days: 30,
        cookie_secure: false,
        password: PasswordConfig {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        },
    }
}

pub async fn start() -> TestApp {
    TestApp::from_hornero(ledger::hornero())
        .override_value(in_memory())
        .override_value(cheap_auth())
        .build()
        .await
        .unwrap()
}

/// A logged-in user: their client keeps the session cookie, as a browser would.
pub struct Session {
    pub client: TestClient,
    pub user: User,
}

impl Deref for Session {
    type Target = TestClient;

    fn deref(&self) -> &TestClient {
        &self.client
    }
}

impl Session {
    pub fn id(&self) -> i32 {
        self.user.id
    }
}

/// The token of the session `client` holds.
pub fn session_token(client: &TestClient) -> String {
    client.cookie(COOKIE).expect("a session cookie")
}

/// A client that sends `token` whatever the responses say: a stolen or a kept cookie.
pub fn client_with(app: &TestApp, token: &str) -> TestClient {
    app.client()
        .with_header("cookie", &Cookie::new(COOKIE, token).to_string())
}

/// Registers `username` (display name: the same, capitalized) and logs them in.
pub async fn register(app: &TestApp, username: &str) -> Session {
    let mut display = username.to_owned();
    display[..1].make_ascii_uppercase();
    let client = app.client().with_cookies();
    let user = client
        .post("/api/auth/register")
        .json(&json!({ "username": username, "display_name": display, "password": PASSWORD }))
        .await
        .assert_status(StatusCode::CREATED)
        .json();
    Session { client, user }
}

pub async fn groups(user: &Session) -> Vec<GroupSummary> {
    user.get("/api/groups")
        .await
        .assert_status(StatusCode::OK)
        .json()
}

/// 「我的帳本」, made at registration.
pub async fn personal_group(user: &Session) -> i32 {
    groups(user).await[0].id
}

pub async fn create_group(user: &Session, name: &str) -> Group {
    user.post("/api/groups")
        .json(&json!({ "name": name }))
        .await
        .assert_status(StatusCode::CREATED)
        .json()
}

pub async fn invite(user: &Session, group: i32) -> CreatedInvite {
    user.post(&format!("/api/groups/{group}/invites"))
        .json(&json!({}))
        .await
        .assert_status(StatusCode::CREATED)
        .json()
}

pub async fn join(user: &Session, code: &str) {
    user.post(&format!("/api/invites/{code}/accept"))
        .await
        .assert_status(StatusCode::CREATED);
}

/// A group of `owner` and `others`, brought in with one invite.
pub async fn group_of(owner: &Session, others: &[&Session]) -> i32 {
    let group = create_group(owner, "Trip").await.id;
    let code = invite(owner, group).await.code;
    for other in others {
        join(other, &code).await;
    }
    group
}

pub async fn categories(user: &Session, group: i32) -> Vec<Category> {
    user.get(&format!("/api/groups/{group}/categories"))
        .await
        .assert_status(StatusCode::OK)
        .json()
}

/// A default category of the group: 餐飲 for expenses, 薪資 for incomes.
pub async fn category(user: &Session, group: i32, kind: Kind) -> i32 {
    let name = match kind {
        Kind::Expense => "餐飲",
        Kind::Income => "薪資",
    };
    categories(user, group)
        .await
        .into_iter()
        .find(|c| c.name == name)
        .unwrap()
        .id
}

pub async fn create_category(user: &Session, group: i32, name: &str, kind: &str) -> Category {
    user.post(&format!("/api/groups/{group}/categories"))
        .json(&json!({ "name": name, "kind": kind, "color": "#123456", "icon": "🧪" }))
        .await
        .assert_status(StatusCode::CREATED)
        .json()
}

/// Records a transaction: `body` adds to, or replaces, a 100-cent expense of today in 餐飲.
pub async fn record(user: &Session, group: i32, body: Value) -> Transaction {
    let mut full = json!({
        "category_id": category(user, group, Kind::Expense).await,
        "amount": 100,
        "date": "2026-12-06",
    });
    full.as_object_mut()
        .unwrap()
        .extend(body.as_object().unwrap().clone());
    user.post(&format!("/api/groups/{group}/transactions"))
        .json(&full)
        .await
        .assert_status(StatusCode::CREATED)
        .json()
}

/// `(username, balance)`, largest balance first.
pub async fn balances(user: &Session, group: i32) -> Vec<(String, i64)> {
    let balances: Balances = user
        .get(&format!("/api/groups/{group}/balances"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    balances
        .members
        .into_iter()
        .map(|m| (m.user.username, m.balance))
        .collect()
}

/// The `path` of every field error of a 422.
pub fn error_paths(problem: &Value) -> Vec<String> {
    problem["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap().to_owned())
        .collect()
}
