use std::path::Path;

use hornero::axum::http::StatusCode;
use hornero_sea_orm::Db;
use hornero_testing::TestApp;
use ledger::app::DatabaseConfig;
use ledger::auth::Public;
use sea_orm::{ConnectionTrait, Database};
use serde_json::{Value, json};

use crate::support::*;

#[test]
fn dependency_graph_is_valid() {
    ledger::hornero().validate().unwrap();
}

#[test]
fn every_route_is_fully_documented() {
    let routes = ledger::hornero().routes().unwrap();
    assert_eq!(
        hornero::openapi::warnings(&routes, &ledger::openapi::config()),
        Vec::<String>::new()
    );
}

/// A handler's body is read from the syntax of its return type: a type alias hides `Json<T>`, and
/// the response goes undocumented without a warning. Every success but a 204 has a body.
#[test]
fn every_success_but_204_documents_its_body() {
    let routes = ledger::hornero().routes().unwrap();
    let doc = hornero::openapi::document(&routes, &ledger::openapi::config());
    let doc: Value = serde_json::from_str(&doc.to_pretty_json().unwrap()).unwrap();
    let mut bodiless = Vec::new();
    for (path, operations) in doc["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            for (status, response) in operation["responses"].as_object().unwrap() {
                if status.starts_with('2') && status != "204" && response.get("content").is_none() {
                    bodiless.push(format!("{method} {path} {status}"));
                }
            }
        }
    }
    assert_eq!(bodiless, Vec::<String>::new());
}

/// The front end generates its API types from `examples/ledger/openapi.json`, which sits between
/// the two apps, so the committed file must match the code.
/// `LEDGER_UPDATE_OPENAPI=1 cargo test -p ledger` rewrites it.
#[test]
fn the_committed_openapi_document_is_current() {
    let routes = ledger::hornero().routes().unwrap();
    let doc = hornero::openapi::document(&routes, &ledger::openapi::config());
    let generated = doc.to_pretty_json().unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../openapi.json");
    if std::env::var_os("LEDGER_UPDATE_OPENAPI").is_some() {
        std::fs::write(&path, generated).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "openapi.json is stale: run `LEDGER_UPDATE_OPENAPI=1 cargo test -p ledger`, then \
         `pnpm generate:api` in apps/frontend"
    );
}

/// A route path with every parameter filled in: `group_id` with `group`, the others with 1.
fn concrete(path: &str, group: i32) -> String {
    path.split('/')
        .map(|segment| match segment {
            "{group_id}" => group.to_string(),
            s if s.starts_with('{') => "1".to_owned(),
            s => s.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Security by default: the session guard is global, so a route nobody marked `Public` cannot
/// be reached without logging in, whatever its module.
#[tokio::test]
async fn every_route_but_the_public_ones_needs_a_session() {
    let app = start().await;
    let anonymous = app.client();
    let routes = ledger::hornero().routes().unwrap();
    let mut protected = 0;
    for route in &routes {
        if route.meta::<Public>().is_some() {
            continue;
        }
        let response = anonymous
            .request(route.method().clone(), &concrete(route.path(), 1))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{} {}",
            route.method(),
            route.path()
        );
        assert!(response.header("www-authenticate").is_none());
        protected += 1;
    }
    assert!(protected > 30, "only {protected} routes checked");

    let publics: Vec<String> = routes
        .iter()
        .filter(|r| r.meta::<Public>().is_some())
        .map(|r| format!("{} {}", r.method(), r.path()))
        .collect();
    assert_eq!(
        publics,
        [
            "POST /api/auth/register",
            "POST /api/auth/login",
            "POST /api/auth/logout"
        ]
    );
}

/// A group you are not in does not exist, as far as you can tell: every route under it answers
/// exactly as for a group that never was, before looking at the rest of the request.
#[tokio::test]
async fn groups_are_invisible_to_strangers() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let carol = register(&app, "carol").await;
    let group = personal_group(&alice).await;
    record(&alice, group, json!({})).await;

    let routes = ledger::hornero().routes().unwrap();
    let mut checked = 0;
    for route in routes.iter().filter(|r| r.path().contains("{group_id}")) {
        let label = format!("{} {}", route.method(), route.path());
        let hidden: Value = carol
            .request(route.method().clone(), &concrete(route.path(), group))
            .await
            .assert_status(StatusCode::NOT_FOUND)
            .json();
        let missing: Value = carol
            .request(route.method().clone(), &concrete(route.path(), 9999))
            .await
            .assert_status(StatusCode::NOT_FOUND)
            .json();
        assert_eq!(
            hidden["detail"],
            format!("group {group} not found"),
            "{label}"
        );
        assert_eq!(missing["detail"], "group 9999 not found", "{label}");
        checked += 1;
    }
    assert!(checked > 20, "only {checked} routes checked");
}

/// The group guard reads `group_id` from the path, as the handler would: a non-number is the
/// same 400.
#[tokio::test]
async fn the_group_guard_reads_the_path() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    alice
        .get("/api/groups/abc/categories")
        .await
        .assert_status(StatusCode::BAD_REQUEST);
    alice
        .get("/api/groups/abc")
        .await
        .assert_status(StatusCode::BAD_REQUEST);
    let group = personal_group(&alice).await;
    alice
        .get(&format!("/api/groups/{group}/categories"))
        .await
        .assert_status(StatusCode::OK);
}

#[tokio::test]
async fn storage_failures_are_opaque_500s() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let db = app.get::<Db>();
    db.conn()
        .execute_unprepared(
            "DROP TABLE transaction_shares; DROP TABLE transactions; DROP TABLE categories",
        )
        .await
        .unwrap();

    // A domain error's filter, a raw `DbErr` without one, and a write: none of them may tell the
    // client about the SQL behind them.
    let base = format!("/api/groups/{group}");
    for (method, path) in [
        ("GET", format!("{base}/categories")),
        ("GET", format!("{base}/transactions")),
        ("GET", format!("{base}/reports/summary")),
        ("GET", format!("{base}/balances")),
        ("POST", format!("{base}/categories")),
    ] {
        let response = match method {
            "GET" => alice.get(&path).await,
            _ => alice
                .post(&path)
                .json(
                    &json!({ "name": "Food", "kind": "expense", "color": "#123456", "icon": "🧪" }),
                )
                .await,
        };
        let body = response
            .assert_status(StatusCode::INTERNAL_SERVER_ERROR)
            .text();
        assert!(
            !body.contains("no such table") && !body.contains("categories"),
            "{method} {path} leaked: {body}"
        );
    }

    // The session guard's own queries fail the same way.
    db.conn()
        .execute_unprepared("DROP TABLE sessions")
        .await
        .unwrap();
    let body = alice
        .get("/api/auth/me")
        .await
        .assert_status(StatusCode::INTERNAL_SERVER_ERROR)
        .text();
    assert!(!body.contains("sessions"), "the guard leaked: {body}");
}

/// The single-user ledger made `categories` and `transactions` without a schema version. Its
/// file must stop the boot with instructions, not turn into 500s at the first request.
#[tokio::test]
async fn an_old_database_stops_the_boot() {
    let path = std::env::temp_dir().join(format!("ledger-schema-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let config = || DatabaseConfig {
        url: url.clone(),
        max_connections: 1,
    };
    let boot = || async {
        TestApp::from_hornero(ledger::hornero())
            .override_value(config())
            .override_value(cheap_auth())
            .build()
            .await
    };

    // A new file is set up, and starts again fine.
    drop(boot().await.unwrap());
    drop(boot().await.unwrap());

    std::fs::remove_file(&path).unwrap();
    let old = Database::connect(&url).await.unwrap();
    old.execute_unprepared("CREATE TABLE categories (id INTEGER PRIMARY KEY, name TEXT)")
        .await
        .unwrap();
    old.close().await.unwrap();
    let err = boot().await.err().expect("an old database stops the boot");
    let message = format!("{err:#}");
    assert!(
        message.contains("ledger.db was created by an older version")
            && message.contains("delete it"),
        "{message}"
    );
    std::fs::remove_file(&path).unwrap();
}

#[tokio::test]
async fn the_api_documents_itself() {
    let app = start().await;
    // The document is public, and so is Swagger UI.
    let anonymous = app.client();
    let doc: Value = anonymous
        .get("/api/docs/openapi.json")
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(doc["info"]["title"], "Ledger API");
    let tags: Vec<&str> = doc["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        tags,
        [
            "Auth",
            "Groups",
            "Members",
            "Categories",
            "Transactions",
            "Settlements",
            "Reports"
        ]
    );
    let ui = anonymous
        .get("/api/docs/")
        .await
        .assert_status(StatusCode::OK);
    assert!(ui.text().contains("swagger-ui"));

    // The session cookie is the security scheme, required everywhere but the public routes.
    assert_eq!(
        doc["components"]["securitySchemes"]["session"],
        json!({ "type": "apiKey", "in": "cookie", "name": "ledger_session", "description": "Set by `POST /api/auth/login` and `POST /api/auth/register`" })
    );
    let login = &doc["paths"]["/api/auth/login"]["post"];
    assert!(login.get("security").is_none());
    assert!(login["responses"]["401"].is_object(), "a wrong password");
    let me = &doc["paths"]["/api/auth/me"]["get"];
    assert_eq!(me["security"], json!([{ "session": [] }]));
    assert!(me["responses"]["401"].is_object(), "from AuthErrorFilter");
    assert!(me["responses"].get("404").is_none(), "not a group route");

    let create = &doc["paths"]["/api/groups/{group_id}/transactions"]["post"];
    assert_eq!(create["tags"], json!(["Transactions"]));
    assert_eq!(create["security"], json!([{ "session": [] }]));
    for status in ["401", "404", "422"] {
        assert!(create["responses"][status].is_object(), "{status}");
    }
    assert_eq!(
        create["responses"]["404"]["description"],
        "No such group, or you are not a member of it"
    );
    assert_eq!(
        create["requestBody"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/CreateTransaction" })
    );
    assert_eq!(
        create["responses"]["201"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/Transaction" })
    );
    assert_eq!(
        create["responses"]["201"]["headers"]["Location"]["schema"]["type"],
        "string"
    );
    let group_id = &create["parameters"][0];
    assert_eq!(
        (group_id["name"].as_str(), group_id["in"].as_str()),
        (Some("group_id"), Some("path"))
    );
    assert_eq!(group_id["schema"]["type"], "integer");

    // On routes that look something up by id, the feature's 404 covers the group's too.
    let remove = &doc["paths"]["/api/groups/{group_id}/categories/{id}"]["delete"];
    assert_eq!(
        remove["responses"]["404"]["description"],
        "No such category in the group, or no such group for you"
    );
    assert!(remove["responses"]["409"].is_object());

    let rename = &doc["paths"]["/api/groups/{group_id}"]["patch"];
    assert!(rename["responses"]["403"].is_object(), "owner only");

    let schemas = &doc["components"]["schemas"];
    assert_eq!(schemas["Kind"]["enum"], json!(["income", "expense"]));
    assert_eq!(
        schemas["SplitMethod"]["enum"],
        json!(["equal", "exact", "shares"])
    );
    assert!(
        !doc.to_string().contains("password_hash"),
        "the users table stays out of the document"
    );
}
