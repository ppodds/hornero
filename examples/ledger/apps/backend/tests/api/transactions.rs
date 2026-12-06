use hornero::axum::http::StatusCode;
use ledger::entity::{Kind, SplitMethod};
use ledger::transaction::dto::{Transaction, TransactionPage};
use serde_json::{Value, json};

use crate::support::*;

/// `(username, value, amount)` of each share.
fn shares(transaction: &Transaction) -> Vec<(&str, Option<i64>, i64)> {
    transaction
        .shares
        .iter()
        .map(|s| (s.user.username.as_str(), s.value, s.amount))
        .collect()
}

#[tokio::test]
async fn transactions_round_trip() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let base = format!("/api/groups/{group}/transactions");
    let food = category(&alice, group, Kind::Expense).await;
    let pay = category(&alice, group, Kind::Income).await;

    let response = alice
        .post(&base)
        .json(&json!({ "category_id": food, "amount": 12050, "date": "2026-12-06", "note": " lunch " }))
        .await
        .assert_status(StatusCode::CREATED);
    let lunch: Transaction = response.json();
    assert_eq!(
        response.header("location"),
        Some(format!("{base}/{}", lunch.id).as_str())
    );
    assert_eq!(
        lunch.kind,
        Kind::Expense,
        "the kind comes from the category"
    );
    assert_eq!(lunch.note, "lunch");
    assert_eq!(lunch.created_at, lunch.updated_at);
    // Paid by the caller, shared by every member: here, just Alice.
    assert_eq!(lunch.payer.username, "alice");
    assert_eq!(lunch.created_by.username, "alice");
    assert_eq!(lunch.split_method, SplitMethod::Equal);
    assert_eq!(shares(&lunch), [("alice", None, 12050)]);

    // A PATCH that changes nothing writes nothing.
    let same: Transaction = alice
        .patch(&format!("{base}/{}", lunch.id))
        .json(&json!({ "amount": 12050 }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(same, lunch);

    // Moving it to an income category turns it into an income.
    let refund: Transaction = alice
        .patch(&format!("{base}/{}", lunch.id))
        .json(&json!({ "category_id": pay, "note": "" }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(refund.kind, Kind::Income);
    assert_eq!(refund.category_id, pay);
    assert_eq!(refund.note, "");
    assert_eq!(refund.amount, 12050);
    assert!(refund.updated_at >= lunch.updated_at);

    let found: Transaction = alice
        .get(&format!("{base}/{}", lunch.id))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(found, refund);

    alice
        .delete(&format!("{base}/{}", lunch.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    let missing: Value = alice
        .get(&format!("{base}/{}", lunch.id))
        .await
        .assert_status(StatusCode::NOT_FOUND)
        .json();
    assert_eq!(
        missing["detail"],
        format!("transaction {} not found", lunch.id)
    );
}

#[tokio::test]
async fn transaction_input_is_validated() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let base = format!("/api/groups/{group}/transactions");
    let food = category(&alice, group, Kind::Expense).await;

    let problem: Value = alice
        .post(&base)
        .json(&json!({ "category_id": food, "amount": 0, "date": "2026-12-06" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .json();
    assert_eq!(error_paths(&problem), ["amount"]);

    // An unknown category is reported like a field error, and so is another group's.
    let other = create_group(&alice, "Other").await.id;
    let theirs = category(&alice, other, Kind::Expense).await;
    for id in [9999, theirs] {
        let problem: Value = alice
            .post(&base)
            .json(&json!({ "category_id": id, "amount": 100, "date": "2026-12-06" }))
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
            .json();
        assert_eq!(
            problem["errors"],
            json!([{ "path": "category_id", "message": format!("category {id} not found") }])
        );
    }

    // Not a date: serde rejects it before validation.
    alice
        .post(&base)
        .json(&json!({ "category_id": food, "amount": 100, "date": "2026-02-30" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);

    let lunch = record(&alice, group, json!({})).await;
    for body in [json!({ "category_id": 9999 }), json!({ "kind": "income" })] {
        alice
            .patch(&format!("{base}/{}", lunch.id))
            .json(&body)
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn the_transaction_list_filters_sorts_and_pages() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let food = create_category(&alice, group, "Food", "expense").await.id;
    let salary = create_category(&alice, group, "Pay", "income").await.id;
    let at = |category: i32, amount: i64, date: &str, note: &str| json!({ "category_id": category, "amount": amount, "date": date, "note": note });
    let a = record(&alice, group, at(food, 300, "2026-11-30", "dinner")).await;
    let b = record(&alice, group, at(food, 100, "2026-12-01", "100% juice")).await;
    let c = record(
        &alice,
        group,
        at(salary, 5000, "2026-12-05", "December pay"),
    )
    .await;
    let d = record(&alice, group, at(food, 200, "2026-12-05", "lunch_box")).await;
    // Another group's transactions never show up.
    let other = create_group(&alice, "Other").await.id;
    record(&alice, other, json!({ "note": "elsewhere" })).await;

    let list = |query: String| {
        let alice = &alice;
        async move {
            alice
                .get(&format!("/api/groups/{group}/transactions?{query}"))
                .await
                .assert_status(StatusCode::OK)
                .json::<TransactionPage>()
        }
    };
    let ids = |page: &TransactionPage| page.items.iter().map(|t| t.id).collect::<Vec<_>>();

    // Newest first; the same day is ordered by id.
    let all = list(String::new()).await;
    assert_eq!(ids(&all), [d.id, c.id, b.id, a.id]);
    assert_eq!(
        (all.total, all.page, all.per_page, all.total_pages),
        (4, 1, 20, 1)
    );
    assert_eq!(all.items[0].shares.len(), 1, "items carry their shares");

    assert_eq!(
        ids(&list("from=2026-12-01&to=2026-12-04".into()).await),
        [b.id]
    );
    assert_eq!(ids(&list("kind=income".into()).await), [c.id]);
    assert_eq!(
        ids(&list(format!("category_id={food}")).await),
        [d.id, b.id, a.id]
    );
    assert_eq!(
        ids(&list("sort=amount".into()).await),
        [b.id, d.id, a.id, c.id]
    );
    assert_eq!(
        ids(&list("sort=-amount&kind=expense".into()).await),
        [a.id, d.id, b.id]
    );

    // `%` and `_` are literal in the search text.
    assert_eq!(ids(&list("q=100%25".into()).await), [b.id]);
    assert_eq!(ids(&list("q=_".into()).await), [d.id]);
    assert_eq!(
        ids(&list("q=DINNER".into()).await),
        [a.id],
        "ASCII is case-insensitive"
    );

    let second = list("per_page=3&page=2".into()).await;
    assert_eq!(ids(&second), [a.id]);
    assert_eq!((second.total, second.total_pages), (4, 2));
    assert!(list("per_page=3&page=9".into()).await.items.is_empty());
    let empty = list("from=2030-01-01".into()).await;
    assert_eq!((empty.total, empty.total_pages), (0, 0));

    for bad in ["from=2026-12-02&to=2026-12-01", "per_page=101", "page=0"] {
        alice
            .get(&format!("/api/groups/{group}/transactions?{bad}"))
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    for bad in ["sort=name", "from=yesterday", "kind=transfer"] {
        alice
            .get(&format!("/api/groups/{group}/transactions?{bad}"))
            .await
            .assert_status(StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn splits_are_kept_as_given_and_add_up() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let carol = register(&app, "carol").await;
    let group = group_of(&alice, &[&bob, &carol]).await;
    let (a, b, c) = (alice.id(), bob.id(), carol.id());

    // By default: paid by the caller, everyone equally; the cent left over goes to the lowest id.
    let dinner = record(&bob, group, json!({ "amount": 1000 })).await;
    assert_eq!(dinner.payer.username, "bob");
    assert_eq!(
        shares(&dinner),
        [
            ("alice", None, 334),
            ("bob", None, 333),
            ("carol", None, 333)
        ]
    );

    let taxi = record(
        &alice,
        group,
        json!({
            "amount": 1200,
            "payer_id": c,
            "split": { "method": "exact", "participants": [
                { "user_id": b, "value": 500 }, { "user_id": a, "value": 700 },
            ] },
        }),
    )
    .await;
    assert_eq!(taxi.payer.username, "carol");
    assert_eq!(taxi.created_by.username, "alice");
    assert_eq!(taxi.split_method, SplitMethod::Exact);
    assert_eq!(
        shares(&taxi),
        [("alice", Some(700), 700), ("bob", Some(500), 500)]
    );

    let hotel = record(
        &alice,
        group,
        json!({
            "amount": 10,
            "split": { "method": "shares", "participants": [
                { "user_id": a, "value": 3 }, { "user_id": b, "value": 3 }, { "user_id": c, "value": 1 },
            ] },
        }),
    )
    .await;
    assert_eq!(
        shares(&hotel),
        [
            ("alice", Some(3), 4),
            ("bob", Some(3), 4),
            ("carol", Some(1), 2)
        ]
    );

    // Every balance follows: payers +amount, participants -share.
    // alice: -334 -700 +10-4 = -1028; bob: +1000-333 -500 -4 = 163; carol: -333 +1200 -2 = 865.
    assert_eq!(
        balances(&carol, group).await,
        [
            ("carol".into(), 865),
            ("bob".into(), 163),
            ("alice".into(), -1028)
        ]
    );
}

#[tokio::test]
async fn a_split_names_members_and_adds_up() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let outsider = register(&app, "carol").await;
    let group = group_of(&alice, &[&bob]).await;
    let (a, b, c) = (alice.id(), bob.id(), outsider.id());
    let base = format!("/api/groups/{group}/transactions");
    let food = category(&alice, group, Kind::Expense).await;
    let attempt = |body: Value| {
        let mut full = json!({ "category_id": food, "amount": 1200, "date": "2026-12-06" });
        full.as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        full
    };
    let paths = |problem: Value| error_paths(&problem);

    for (body, expected) in [
        (
            json!({ "split": { "method": "exact", "participants": [{ "user_id": a, "value": 700 }, { "user_id": b, "value": 400 }] } }),
            vec!["split"],
        ),
        (json!({ "payer_id": c }), vec!["payer_id"]),
        (
            json!({ "split": { "method": "equal", "participants": [{ "user_id": a }, { "user_id": c }] } }),
            vec!["split.participants[1].user_id"],
        ),
        (
            json!({ "split": { "method": "equal", "participants": [{ "user_id": a }, { "user_id": a }] } }),
            vec!["split.participants[1].user_id"],
        ),
        (
            json!({ "split": { "method": "shares", "participants": [{ "user_id": a, "value": 0 }] } }),
            vec!["split.participants[0].value"],
        ),
        (
            json!({ "split": { "method": "equal", "participants": [] } }),
            vec!["split.participants"],
        ),
    ] {
        let problem: Value = alice
            .post(&base)
            .json(&attempt(body.clone()))
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
            .json();
        assert_eq!(paths(problem), expected, "{body}");
    }
    // Nothing was recorded, and nothing moved.
    assert_eq!(
        balances(&alice, group).await,
        [("alice".into(), 0), ("bob".into(), 0)]
    );
}

#[tokio::test]
async fn transactions_stay_in_their_group() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let mine = personal_group(&alice).await;
    let other = create_group(&alice, "Other").await.id;
    let theirs = record(&alice, other, json!({})).await;

    let path = format!("/api/groups/{mine}/transactions/{}", theirs.id);
    alice.get(&path).await.assert_status(StatusCode::NOT_FOUND);
    alice
        .patch(&path)
        .json(&json!({ "amount": 1 }))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    alice
        .delete(&path)
        .await
        .assert_status(StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_whoever_recorded_it_or_the_owner_changes_a_transaction() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let carol = register(&app, "carol").await;
    let group = group_of(&alice, &[&bob, &carol]).await;
    let base = format!("/api/groups/{group}/transactions");
    let bobs = record(&bob, group, json!({ "amount": 300 })).await;

    let refused: Value = carol
        .patch(&format!("{base}/{}", bobs.id))
        .json(&json!({ "amount": 1 }))
        .await
        .assert_status(StatusCode::FORBIDDEN)
        .json();
    assert_eq!(
        refused["detail"],
        "only whoever recorded the transaction, or the group's owner, may change it"
    );
    carol
        .delete(&format!("{base}/{}", bobs.id))
        .await
        .assert_status(StatusCode::FORBIDDEN);
    // Everyone sees it, though.
    carol
        .get(&format!("{base}/{}", bobs.id))
        .await
        .assert_status(StatusCode::OK);

    bob.patch(&format!("{base}/{}", bobs.id))
        .json(&json!({ "note": "mine" }))
        .await
        .assert_status(StatusCode::OK);
    alice
        .patch(&format!("{base}/{}", bobs.id))
        .json(&json!({ "note": "the owner's" }))
        .await
        .assert_status(StatusCode::OK);
    alice
        .delete(&format!("{base}/{}", bobs.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_new_amount_is_split_as_before() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    let (a, b) = (alice.id(), bob.id());
    let base = format!("/api/groups/{group}/transactions");
    let patch = |id: i32, body: Value| {
        let alice = &alice;
        let path = format!("{base}/{id}");
        async move { alice.patch(&path).json(&body).await }
    };

    let equal = record(&alice, group, json!({ "amount": 100 })).await;
    let updated: Transaction = patch(equal.id, json!({ "amount": 301 }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(shares(&updated), [("alice", None, 151), ("bob", None, 150)]);

    let weighted = record(
        &alice,
        group,
        json!({ "amount": 300, "split": { "method": "shares", "participants": [
            { "user_id": a, "value": 1 }, { "user_id": b, "value": 2 },
        ] } }),
    )
    .await;
    let updated: Transaction = patch(weighted.id, json!({ "amount": 30 }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(
        shares(&updated),
        [("alice", Some(1), 10), ("bob", Some(2), 20)]
    );

    // An exact split cannot guess: the client resends it.
    let exact = record(
        &alice,
        group,
        json!({ "amount": 300, "split": { "method": "exact", "participants": [
            { "user_id": a, "value": 100 }, { "user_id": b, "value": 200 },
        ] } }),
    )
    .await;
    let problem: Value = patch(exact.id, json!({ "amount": 400 }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .json();
    assert_eq!(
        problem["errors"],
        json!([{ "path": "split", "message": "resend the split when the amount of an exact split changes" }])
    );
    let updated: Transaction = patch(
        exact.id,
        json!({ "amount": 400, "split": { "method": "exact", "participants": [
            { "user_id": a, "value": 150 }, { "user_id": b, "value": 250 },
        ] } }),
    )
    .await
    .assert_status(StatusCode::OK)
    .json();
    assert_eq!(
        shares(&updated),
        [("alice", Some(150), 150), ("bob", Some(250), 250)]
    );

    // A new split replaces the old one, method and all.
    let updated: Transaction = patch(
        exact.id,
        json!({ "split": { "method": "equal", "participants": [{ "user_id": b }] }, "payer_id": b }),
    )
    .await
    .assert_status(StatusCode::OK)
    .json();
    assert_eq!(updated.split_method, SplitMethod::Equal);
    assert_eq!(updated.payer.username, "bob");
    assert_eq!(shares(&updated), [("bob", None, 400)]);
}

#[tokio::test]
async fn transactions_of_former_members_are_frozen() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    let base = format!("/api/groups/{group}/transactions");
    // Bob pays 100 for both, then Alice pays 100 for both: even.
    let his = record(&bob, group, json!({ "amount": 100 })).await;
    let hers = record(&alice, group, json!({ "amount": 100 })).await;
    bob.delete(&format!("/api/groups/{group}/members/{}", bob.id()))
        .await
        .assert_status(StatusCode::NO_CONTENT);

    // Changing either would give Bob, who is gone, a balance.
    for id in [his.id, hers.id] {
        let problem: Value = alice
            .patch(&format!("{base}/{id}"))
            .json(&json!({ "amount": 50 }))
            .await
            .assert_status(StatusCode::CONFLICT)
            .json();
        assert_eq!(
            problem["detail"],
            "a member involved has left the group, so the transaction can no longer change"
        );
        alice
            .delete(&format!("{base}/{id}"))
            .await
            .assert_status(StatusCode::CONFLICT);
    }
    // Bob is still named in them.
    let kept: Transaction = alice.get(&format!("{base}/{}", his.id)).await.json();
    assert_eq!(kept.payer.username, "bob");
}
