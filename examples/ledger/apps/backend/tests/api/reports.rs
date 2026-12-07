use hornero::axum::http::StatusCode;
use ledger::report::dto::{CategoryTotal, MonthTotal, Summary};
use serde_json::{Value, json};

use crate::support::*;

#[tokio::test]
async fn reports_add_up_the_transactions() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let group = personal_group(&alice).await;
    let food = create_category(&alice, group, "Food", "expense").await.id;
    let fun = create_category(&alice, group, "Fun", "expense").await.id;
    let pay = create_category(&alice, group, "Pay", "income").await.id;
    for (category, amount, date) in [
        (food, 300, "2026-10-15"),
        (food, 100, "2026-12-01"),
        (fun, 300, "2026-12-03"),
        (pay, 5000, "2026-12-05"),
    ] {
        record(
            &alice,
            group,
            json!({ "category_id": category, "amount": amount, "date": date }),
        )
        .await;
    }
    let base = format!("/api/groups/{group}/reports");

    let december: Summary = alice
        .get(&format!("{base}/summary?from=2026-12-01&to=2026-12-31"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(
        (
            december.income,
            december.expense,
            december.balance,
            december.count
        ),
        (5000, 400, 4600, 3)
    );
    let all_time: Summary = alice.get(&format!("{base}/summary")).await.json();
    assert_eq!((all_time.expense, all_time.count), (700, 4));

    let expenses: Vec<CategoryTotal> = alice
        .get(&format!("{base}/by-category?from=2026-12-01&kind=expense"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    let rows: Vec<(&str, i64, u64, f64)> = expenses
        .iter()
        .map(|t| (t.category.name.as_str(), t.total, t.count, t.share))
        .collect();
    assert_eq!(rows, [("Fun", 300, 1, 0.75), ("Food", 100, 1, 0.25)]);

    let months: Vec<MonthTotal> = alice
        .get(&format!("{base}/monthly?from=2026-09&to=2027-01"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    let rows: Vec<(String, i64, i64, i64)> = months
        .iter()
        .map(|m| (m.month.to_string(), m.income, m.expense, m.balance))
        .collect();
    assert_eq!(
        rows,
        [
            ("2026-09".into(), 0, 0, 0),
            ("2026-10".into(), 0, 300, -300),
            ("2026-11".into(), 0, 0, 0),
            ("2026-12".into(), 5000, 400, 4600),
            ("2027-01".into(), 0, 0, 0),
        ]
    );

    for (query, status) in [
        (
            "monthly?from=2026-12&to=2026-01",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "monthly?from=2000-01&to=2026-01",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        ("monthly?from=2026-13&to=2027-01", StatusCode::BAD_REQUEST),
        ("monthly", StatusCode::BAD_REQUEST),
    ] {
        alice
            .get(&format!("{base}/{query}"))
            .await
            .assert_status(status);
    }
}

/// A report is a group's: what the trip cost. Other groups' transactions are not in it, and
/// neither are settlements, which are not incomes or expenses.
#[tokio::test]
async fn reports_stay_in_their_group_and_leave_settlements_out() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    record(&alice, group, json!({ "amount": 1000 })).await;
    record(
        &alice,
        personal_group(&alice).await,
        json!({ "amount": 777 }),
    )
    .await;
    let plan: Value = bob
        .get(&format!("/api/groups/{group}/settlement-plan"))
        .await
        .json();
    bob.post(&format!("/api/groups/{group}/settlements"))
        .json(&json!({ "revision": plan["revision"] }))
        .await
        .assert_status(StatusCode::CREATED);

    let summary: Summary = bob
        .get(&format!("/api/groups/{group}/reports/summary"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(
        (summary.income, summary.expense, summary.count),
        (0, 1000, 1)
    );
}
