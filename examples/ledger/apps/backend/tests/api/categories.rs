use hornero::axum::http::StatusCode;
use ledger::entity::Kind;
use ledger::entity::category::Category;
use serde_json::{Value, json};

use crate::support::*;

#[tokio::test]
async fn a_new_group_starts_with_default_categories() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let all = categories(&alice, group).await;
    assert!(
        all.iter()
            .any(|c| c.name == "餐飲" && c.kind == Kind::Expense)
    );
    assert!(
        all.iter()
            .any(|c| c.name == "薪資" && c.kind == Kind::Income)
    );
    assert!(all.iter().all(|c| c.group_id == group));

    let incomes: Vec<Category> = alice
        .get(&format!("/api/groups/{group}/categories?kind=income"))
        .await
        .json();
    assert!(!incomes.is_empty());
    assert!(incomes.iter().all(|c| c.kind == Kind::Income));
}

#[tokio::test]
async fn categories_round_trip() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let base = format!("/api/groups/{group}/categories");

    let response = alice
        .post(&base)
        .json(&json!({ "name": "  Pets ", "kind": "expense", "color": "#AABBCC", "icon": "🐈" }))
        .await
        .assert_status(StatusCode::CREATED);
    let created: Category = response.json();
    assert_eq!(
        response.header("location"),
        Some(format!("{base}/{}", created.id).as_str())
    );
    assert_eq!(created.name, "Pets", "the name is trimmed");
    assert_eq!(created.color, "#aabbcc", "the color is lowercased");

    let found: Category = alice
        .get(&format!("{base}/{}", created.id))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(found, created);

    let renamed: Category = alice
        .patch(&format!("{base}/{}", created.id))
        .json(&json!({ "name": "Cats" }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(renamed.name, "Cats");
    assert_eq!(renamed.icon, "🐈", "absent fields stay");

    // The same name is fine on the other side of the ledger, and in another group; not on the
    // same side of the same group.
    create_category(&alice, group, "Cats", "income").await;
    let other = create_group(&alice, "Other").await.id;
    create_category(&alice, other, "Cats", "expense").await;
    let conflict: Value = alice
        .post(&base)
        .json(&json!({ "name": "Cats", "kind": "expense", "color": "#000000", "icon": "x" }))
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(
        conflict["detail"],
        "a category of this kind is already named \"Cats\""
    );

    alice
        .delete(&format!("{base}/{}", created.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    let missing: Value = alice
        .get(&format!("{base}/{}", created.id))
        .await
        .assert_status(StatusCode::NOT_FOUND)
        .json();
    assert_eq!(
        missing["detail"],
        format!("category {} not found", created.id)
    );
    alice
        .delete(&format!("{base}/{}", created.id))
        .await
        .assert_status(StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn categories_stay_in_their_group() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let mine = personal_group(&alice).await;
    let other = create_group(&alice, "Other").await.id;
    let theirs = category(&alice, other, Kind::Expense).await;

    // Another group's category is not found through this one, even by a member of both.
    let path = format!("/api/groups/{mine}/categories/{theirs}");
    alice.get(&path).await.assert_status(StatusCode::NOT_FOUND);
    alice
        .patch(&path)
        .json(&json!({ "name": "Taken" }))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    alice
        .delete(&path)
        .await
        .assert_status(StatusCode::NOT_FOUND);
    assert!(
        categories(&alice, other)
            .await
            .iter()
            .any(|c| c.id == theirs)
    );
}

#[tokio::test]
async fn category_input_is_validated() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let problem: Value = alice
        .post(&format!("/api/groups/{group}/categories"))
        .json(&json!({ "name": "   ", "kind": "expense", "color": "red", "icon": "" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .json();
    assert_eq!(error_paths(&problem), ["color", "icon", "name"]);

    // The kind is fixed at creation: PATCH rejects it like any unknown field.
    let category = create_category(&alice, group, "Fixed", "expense").await;
    alice
        .patch(&format!("/api/groups/{group}/categories/{}", category.id))
        .json(&json!({ "kind": "income" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_category_in_use_cannot_be_deleted() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let rent = create_category(&alice, group, "Rent", "expense").await;
    let paid = record(
        &alice,
        group,
        json!({ "category_id": rent.id, "amount": 2_000_000 }),
    )
    .await;

    let path = format!("/api/groups/{group}/categories/{}", rent.id);
    let conflict: Value = alice
        .delete(&path)
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(
        conflict["detail"],
        format!(
            "category {} still has transactions; move or delete them first",
            rent.id
        )
    );

    alice
        .delete(&format!("/api/groups/{group}/transactions/{}", paid.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    alice
        .delete(&path)
        .await
        .assert_status(StatusCode::NO_CONTENT);
}
