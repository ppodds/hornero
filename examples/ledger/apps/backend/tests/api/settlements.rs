use hornero::axum::http::StatusCode;
use ledger::entity::Kind;
use ledger::settlement::dto::{Balances, Settlement, SettlementPlan};
use serde_json::{Value, json};

use crate::support::*;

async fn plan(user: &Session, group: i32) -> SettlementPlan {
    user.get(&format!("/api/groups/{group}/settlement-plan"))
        .await
        .assert_status(StatusCode::OK)
        .json()
}

/// `(from, to, amount)` by username.
fn transfers(plan: &SettlementPlan) -> Vec<(&str, &str, i64)> {
    plan.transfers
        .iter()
        .map(|t| (t.from.username.as_str(), t.to.username.as_str(), t.amount))
        .collect()
}

fn exact(payer: i32, amount: i64, owed: &[(i32, i64)]) -> Value {
    json!({
        "amount": amount,
        "payer_id": payer,
        "split": {
            "method": "exact",
            "participants": owed.iter().map(|&(user_id, value)| json!({ "user_id": user_id, "value": value })).collect::<Vec<_>>(),
        },
    })
}

/// The spec's vector: six people whose balances split into two groups that each add up to
/// zero, with no two opposite balances. Greedy settling takes five transfers; the plan, four.
#[tokio::test]
async fn the_plan_takes_the_fewest_transfers() {
    let app = start().await;
    let mut people = Vec::new();
    for name in ["ann", "ben", "cat", "dan", "eve", "fay"] {
        people.push(register(&app, name).await);
    }
    let others: Vec<&Session> = people[1..].iter().collect();
    let group = group_of(&people[0], &others).await;
    let id = |i: usize| people[i].id();
    // ann +700 (dan 400, eve 300 owe it), ben +600 (cat 500, fay 100).
    record(
        &people[0],
        group,
        exact(id(0), 700, &[(id(3), 400), (id(4), 300)]),
    )
    .await;
    record(
        &people[0],
        group,
        exact(id(1), 600, &[(id(2), 500), (id(5), 100)]),
    )
    .await;

    let plan = plan(&people[4], group).await;
    assert!(plan.optimal);
    assert_eq!(
        transfers(&plan),
        [
            ("cat", "ben", 500),
            ("dan", "ann", 400),
            ("eve", "ann", 300),
            ("fay", "ben", 100)
        ]
    );
}

#[tokio::test]
async fn incomes_are_expenses_in_reverse() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    // Alice pays a 1200 dinner for both; Bob receives a 300 refund that belongs to both.
    record(&alice, group, json!({ "amount": 1200 })).await;
    let refunds = category(&bob, group, Kind::Income).await;
    record(
        &bob,
        group,
        json!({ "amount": 300, "category_id": refunds }),
    )
    .await;

    let balances: Balances = alice
        .get(&format!("/api/groups/{group}/balances"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    let rows: Vec<(&str, i64, i64, i64, i64, bool)> = balances
        .members
        .iter()
        .map(|m| {
            (
                m.user.username.as_str(),
                m.paid,
                m.owed,
                m.transfers,
                m.balance,
                m.is_member,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("alice", 1200, 450, 0, 750, true),
            ("bob", -300, 450, 0, -750, true)
        ]
    );
    assert_eq!(transfers(&plan(&bob, group).await), [("bob", "alice", 750)]);
}

#[tokio::test]
async fn settling_up_evens_everyone_out_until_it_is_undone() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let carol = register(&app, "carol").await;
    let group = group_of(&alice, &[&bob, &carol]).await;
    let base = format!("/api/groups/{group}");
    let dinner = record(&bob, group, json!({ "amount": 900 })).await;
    record(&carol, group, json!({ "amount": 300 })).await;
    // bob +900-300-100 = 500, carol +300-300-100 = -100, alice -300-100 = -400.

    let first = plan(&alice, group).await;
    assert_eq!(
        transfers(&first),
        [("alice", "bob", 400), ("carol", "bob", 100)]
    );

    // An old revision is refused: the plan it came from is not the one the server would make.
    let stale: Value = alice
        .post(&format!("{base}/settlements"))
        .json(&json!({ "revision": first.revision - 1 }))
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(
        stale["detail"],
        "the balances changed since the plan was made; review the new plan"
    );

    let response = alice
        .post(&format!("{base}/settlements"))
        .json(&json!({ "revision": first.revision }))
        .await
        .assert_status(StatusCode::CREATED);
    let settlement: Settlement = response.json();
    assert_eq!(
        response.header("location"),
        Some(format!("{base}/settlements/{}", settlement.id).as_str())
    );
    assert_eq!(settlement.created_by.username, "alice");
    assert_eq!(settlement.transfers.len(), 2);
    assert!(balances(&bob, group).await.iter().all(|(_, b)| *b == 0));
    assert!(plan(&bob, group).await.transfers.is_empty());

    // Confirming the same plan twice settles nothing twice.
    let again = plan(&carol, group).await;
    alice
        .post(&format!("{base}/settlements"))
        .json(&json!({ "revision": first.revision }))
        .await
        .assert_status(StatusCode::CONFLICT);
    let nothing: Value = alice
        .post(&format!("{base}/settlements"))
        .json(&json!({ "revision": again.revision }))
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(nothing["detail"], "nothing to settle: nobody owes anybody");

    let history: Vec<Settlement> = carol
        .get(&format!("{base}/settlements"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(history.len(), 1);
    let found: Settlement = carol
        .get(&format!("{base}/settlements/{}", settlement.id))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(found.transfers, settlement.transfers);

    // Settled transactions stay editable (decision D3): the difference is owed again.
    bob.patch(&format!("{base}/transactions/{}", dinner.id))
        .json(&json!({ "amount": 1200 }))
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(
        balances(&bob, group).await,
        [
            ("bob".into(), 200),
            ("alice".into(), -100),
            ("carol".into(), -100)
        ]
    );

    // Only whoever confirmed it, or the owner, undoes it.
    carol
        .delete(&format!("{base}/settlements/{}", settlement.id))
        .await
        .assert_status(StatusCode::FORBIDDEN);
    alice
        .delete(&format!("{base}/settlements/{}", settlement.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    assert_eq!(
        balances(&bob, group).await,
        [
            ("bob".into(), 700),
            ("carol".into(), -200),
            ("alice".into(), -500)
        ]
    );
    carol
        .get(&format!("{base}/settlements/{}", settlement.id))
        .await
        .assert_status(StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_settlement_with_a_former_member_stays() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    record(&alice, group, json!({ "amount": 100 })).await;
    let plan = plan(&alice, group).await;
    let settlement: Settlement = alice
        .post(&format!("/api/groups/{group}/settlements"))
        .json(&json!({ "revision": plan.revision }))
        .await
        .assert_status(StatusCode::CREATED)
        .json();
    bob.delete(&format!("/api/groups/{group}/members/{}", bob.id()))
        .await
        .assert_status(StatusCode::NO_CONTENT);

    let problem: Value = alice
        .delete(&format!(
            "/api/groups/{group}/settlements/{}",
            settlement.id
        ))
        .await
        .assert_status(StatusCode::CONFLICT)
        .json();
    assert_eq!(
        problem["detail"],
        "a member it involves has left the group, so the settlement can no longer be undone"
    );
    // Bob is gone, and so is his balance: the balances list only members.
    assert_eq!(balances(&alice, group).await, [("alice".into(), 0)]);
}

async fn revision(user: &Session, group: i32) -> i64 {
    user.get(&format!("/api/groups/{group}/balances"))
        .await
        .json::<Balances>()
        .revision
}

#[tokio::test]
async fn every_write_to_the_books_moves_the_revision() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;

    let start = revision(&alice, group).await;
    let lunch = record(&alice, group, json!({ "amount": 100 })).await;
    assert_eq!(revision(&alice, group).await, start + 1);
    let path = format!("/api/groups/{group}/transactions/{}", lunch.id);
    // A PATCH that changes nothing moves nothing.
    alice
        .patch(&path)
        .json(&json!({ "amount": 100 }))
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(revision(&alice, group).await, start + 1);
    alice
        .patch(&path)
        .json(&json!({ "amount": 200 }))
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(revision(&alice, group).await, start + 2);
    // Neither does a failed write.
    alice
        .patch(&path)
        .json(&json!({ "payer_id": 9999 }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(revision(&bob, group).await, start + 2);
    alice
        .delete(&path)
        .await
        .assert_status(StatusCode::NO_CONTENT);
    assert_eq!(revision(&bob, group).await, start + 3);
}
