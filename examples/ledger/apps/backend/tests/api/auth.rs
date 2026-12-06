use hornero::axum::http::StatusCode;
use hornero_sea_orm::Db;
use ledger::auth::dto::User;
use ledger::entity::Role;
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

use crate::support::*;

#[tokio::test]
async fn registering_logs_in_and_starts_a_personal_ledger() {
    let app = start().await;
    let response = app
        .client()
        .post("/api/auth/register")
        .json(&json!({ "username": "  Alice ", "display_name": " Alice Chen ", "password": PASSWORD }))
        .await
        .assert_status(StatusCode::CREATED);
    assert_eq!(response.header("location"), Some("/api/auth/me"));
    let cookie = response.header("set-cookie").unwrap();
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/api", "Max-Age=2592000"] {
        assert!(cookie.contains(attribute), "{cookie} lacks {attribute}");
    }
    assert!(!cookie.contains("Secure"), "plain HTTP unless configured");
    assert!(!response.text().contains("password"), "{}", response.text());
    let user: User = response.json();
    assert_eq!(
        (user.username.as_str(), user.display_name.as_str()),
        ("alice", "Alice Chen")
    );

    let alice = client_with(&app, &session_token(&response));
    let me: User = alice
        .get("/api/auth/me")
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(me, user);

    let groups: Vec<Value> = alice.get("/api/groups").await.json();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["name"], "我的帳本");
    assert_eq!(groups[0]["my_role"], json!(Role::Owner));
    assert_eq!(groups[0]["member_count"], 1);
    assert_eq!(groups[0]["my_balance"], 0);
}

#[tokio::test]
async fn usernames_are_unique_in_any_case() {
    let app = start().await;
    register(&app, "alice").await;
    let conflict: Value = app
        .client()
        .post("/api/auth/register")
        .json(&json!({ "username": "ALICE", "display_name": "Other", "password": PASSWORD }))
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(conflict["detail"], "the username \"alice\" is taken");
}

#[tokio::test]
async fn registration_is_validated() {
    let app = start().await;
    let problem: Value = app
        .client()
        .post("/api/auth/register")
        .json(&json!({ "username": "a b", "display_name": " ", "password": "short" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .json();
    assert_eq!(
        error_paths(&problem),
        ["display_name", "password", "username"]
    );
}

#[tokio::test]
async fn logging_in_says_nothing_about_which_part_was_wrong() {
    let app = start().await;
    register(&app, "alice").await;
    let login = |username: &str, password: &str| {
        app.client()
            .post("/api/auth/login")
            .json(&json!({ "username": username, "password": password }))
    };

    let wrong_password: Value = login("alice", "not the password")
        .await
        .assert_status(StatusCode::UNAUTHORIZED)
        .json();
    let unknown_user: Value = login("nobody", PASSWORD)
        .await
        .assert_status(StatusCode::UNAUTHORIZED)
        .json();
    assert_eq!(wrong_password, unknown_user);
    assert_eq!(wrong_password["detail"], "invalid username or password");

    // Any case logs in, and every login is a new session.
    let first = login("Alice", PASSWORD).await.assert_status(StatusCode::OK);
    let second = login("alice", PASSWORD).await.assert_status(StatusCode::OK);
    assert_eq!(first.json::<User>().username, "alice");
    assert_ne!(session_token(&first), session_token(&second));
    for token in [session_token(&first), session_token(&second)] {
        client_with(&app, &token)
            .get("/api/auth/me")
            .await
            .assert_status(StatusCode::OK);
    }
}

#[tokio::test]
async fn logging_out_ends_the_session() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let response = alice
        .post("/api/auth/logout")
        .await
        .assert_status(StatusCode::NO_CONTENT);
    let cleared = response.header("set-cookie").unwrap();
    assert!(cleared.starts_with("ledger_session=;") && cleared.contains("Max-Age=0"));
    alice
        .get("/api/auth/me")
        .await
        .assert_status(StatusCode::UNAUTHORIZED);

    // Logging out is idempotent, with a session or without.
    alice
        .post("/api/auth/logout")
        .await
        .assert_status(StatusCode::NO_CONTENT);
    app.client()
        .post("/api/auth/logout")
        .await
        .assert_status(StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn sessions_expire() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    alice
        .get("/api/auth/me")
        .await
        .assert_status(StatusCode::OK);
    app.get::<Db>()
        .conn()
        .execute_unprepared("UPDATE sessions SET expires_at = '2020-01-01T00:00:00+00:00'")
        .await
        .unwrap();
    let problem: Value = alice
        .get("/api/auth/me")
        .await
        .assert_status(StatusCode::UNAUTHORIZED)
        .json();
    assert_eq!(problem["detail"], "log in first");
}

#[tokio::test]
async fn a_made_up_session_is_refused() {
    let app = start().await;
    register(&app, "alice").await;
    for cookie in ["ledger_session=made-up", "ledger_session=", "other=1"] {
        app.client()
            .with_header("cookie", cookie)
            .get("/api/auth/me")
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
    }
}
