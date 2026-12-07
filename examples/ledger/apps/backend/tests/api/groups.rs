use hornero::axum::http::StatusCode;
use hornero_sea_orm::Db;
use ledger::entity::{Kind, Role};
use ledger::group::dto::{Group, Invite, InvitePreview, Member};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

use crate::support::*;

#[tokio::test]
async fn a_new_group_is_owned_by_its_creator_and_has_its_own_categories() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let response = alice
        .post("/api/groups")
        .json(&json!({ "name": "  東京五日遊 " }))
        .await
        .assert_status(StatusCode::CREATED);
    let trip: Group = response.json();
    assert_eq!(
        response.header("location"),
        Some(format!("/api/groups/{}", trip.id).as_str())
    );
    assert_eq!(trip.name, "東京五日遊");
    assert_eq!(trip.my_role, Role::Owner);
    assert_eq!(trip.members.len(), 1);
    assert_eq!(trip.members[0].user.username, "alice");

    // Every group starts with the defaults, and they are its own: renaming one changes
    // nothing elsewhere.
    let personal = personal_group(&alice).await;
    let food = category(&alice, trip.id, Kind::Expense).await;
    assert_ne!(food, category(&alice, personal, Kind::Expense).await);
    assert_eq!(categories(&alice, trip.id).await.len(), 12);
    alice
        .patch(&format!("/api/groups/{}/categories/{food}", trip.id))
        .json(&json!({ "name": "Food" }))
        .await
        .assert_status(StatusCode::OK);
    assert!(
        categories(&alice, personal)
            .await
            .iter()
            .any(|c| c.name == "餐飲")
    );

    let listed = groups(&alice).await;
    let names: Vec<&str> = listed.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["我的帳本", "東京五日遊"]);

    let renamed: Group = alice
        .patch(&format!("/api/groups/{}", trip.id))
        .json(&json!({ "name": "大阪" }))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(renamed.name, "大阪");
    alice
        .post("/api/groups")
        .json(&json!({ "name": " " }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn invites_bring_people_in() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = create_group(&alice, "Trip").await.id;

    let response = alice
        .post(&format!("/api/groups/{group}/invites"))
        .json(&json!({ "expires_in_days": 3 }))
        .await
        .assert_status(StatusCode::CREATED);
    let invite: Value = response.json();
    let code = invite["code"].as_str().unwrap();
    assert_eq!(code.len(), 22);
    assert_eq!(
        response.header("location"),
        Some(format!("/api/groups/{group}/invites/{}", invite["id"]).as_str())
    );

    let preview: InvitePreview = bob
        .get(&format!("/api/invites/{code}"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(preview.group.id, group);
    assert_eq!(preview.group.member_count, 1);
    assert_eq!(preview.invited_by.username, "alice");
    assert!(!preview.already_member);

    let response = bob
        .post(&format!("/api/invites/{code}/accept"))
        .await
        .assert_status(StatusCode::CREATED);
    assert_eq!(
        response.header("location"),
        Some(format!("/api/groups/{group}/members/{}", bob.id()).as_str())
    );
    let member: Member = response.json();
    assert_eq!(
        (member.user.username.as_str(), member.role),
        ("bob", Role::Member)
    );

    // Bob is in: he sees the group, and accepting again is a conflict.
    let seen: Group = bob
        .get(&format!("/api/groups/{group}"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(seen.my_role, Role::Member);
    let usernames: Vec<&str> = seen
        .members
        .iter()
        .map(|m| m.user.username.as_str())
        .collect();
    assert_eq!(usernames, ["alice", "bob"], "the owner first");
    let preview: InvitePreview = bob.get(&format!("/api/invites/{code}")).await.json();
    assert!(preview.already_member);
    bob.post(&format!("/api/invites/{code}/accept"))
        .await
        .assert_status(StatusCode::CONFLICT);

    // The code is not stored, so the list does not have it.
    let invites: Vec<Value> = bob
        .get(&format!("/api/groups/{group}/invites"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(invites.len(), 1);
    assert!(invites[0].get("code").is_none());
    assert!(!serde_json::to_string(&invites).unwrap().contains(code));
}

#[tokio::test]
async fn bad_codes_all_look_the_same() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let carol = register(&app, "carol").await;
    let group = create_group(&alice, "Trip").await.id;
    let revoked = invite(&alice, group).await;
    let expired = invite(&alice, group).await;

    // Bob may not revoke Alice's invite; Alice may.
    join(&bob, &invite(&alice, group).await.code).await;
    let mine = invite(&bob, group).await;
    bob.delete(&format!("/api/groups/{group}/invites/{}", revoked.id))
        .await
        .assert_status(StatusCode::FORBIDDEN);
    alice
        .delete(&format!("/api/groups/{group}/invites/{}", revoked.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    alice
        .delete(&format!("/api/groups/{group}/invites/{}", revoked.id))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    // The owner may revoke anyone's.
    alice
        .delete(&format!("/api/groups/{group}/invites/{}", mine.id))
        .await
        .assert_status(StatusCode::NO_CONTENT);

    app.get::<Db>()
        .conn()
        .execute_unprepared(&format!(
            "UPDATE group_invites SET expires_at = '2020-01-01T00:00:00+00:00' WHERE id = {}",
            expired.id
        ))
        .await
        .unwrap();
    let listed: Vec<Invite> = alice
        .get(&format!("/api/groups/{group}/invites"))
        .await
        .json();
    assert!(
        listed.iter().all(|i| i.id != expired.id),
        "expired invites are not listed"
    );

    for code in [
        revoked.code.as_str(),
        expired.code.as_str(),
        mine.code.as_str(),
        "made-up",
    ] {
        for response in [
            carol.get(&format!("/api/invites/{code}")).await,
            carol.post(&format!("/api/invites/{code}/accept")).await,
        ] {
            let problem: Value = response.assert_status(StatusCode::NOT_FOUND).json();
            assert_eq!(problem["detail"], "this invite is invalid or has expired");
        }
    }
    assert_eq!(groups(&carol).await.len(), 1, "only her own");
}

#[tokio::test]
async fn only_the_owner_runs_the_group() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let carol = register(&app, "carol").await;
    let group = group_of(&alice, &[&bob, &carol]).await;

    let refused: Value = bob
        .patch(&format!("/api/groups/{group}"))
        .json(&json!({ "name": "Mine" }))
        .await
        .assert_status(StatusCode::FORBIDDEN)
        .json();
    assert_eq!(refused["detail"], "only the group's owner may do this");
    bob.delete(&format!("/api/groups/{group}"))
        .await
        .assert_status(StatusCode::FORBIDDEN);
    bob.delete(&format!("/api/groups/{group}/members/{}", carol.id()))
        .await
        .assert_status(StatusCode::FORBIDDEN);
    alice
        .delete(&format!("/api/groups/{group}/members/{}", alice.id()))
        .await
        .assert_status(StatusCode::CONFLICT);

    // The owner removes Carol; from then on the group does not exist for her.
    alice
        .delete(&format!("/api/groups/{group}/members/{}", carol.id()))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    carol
        .get(&format!("/api/groups/{group}"))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    alice
        .get(&format!("/api/groups/{group}/members/{}", carol.id()))
        .await
        .assert_status(StatusCode::NOT_FOUND);
    alice
        .delete(&format!("/api/groups/{group}/members/{}", carol.id()))
        .await
        .assert_status(StatusCode::NOT_FOUND);

    // Bob leaves on his own.
    bob.delete(&format!("/api/groups/{group}/members/{}", bob.id()))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    let members: Vec<Member> = alice
        .get(&format!("/api/groups/{group}/members"))
        .await
        .assert_status(StatusCode::OK)
        .json();
    assert_eq!(members.len(), 1);
}

#[tokio::test]
async fn nobody_leaves_owing_money() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    // Bob paid for both: Alice owes him 50.
    record(&bob, group, json!({ "amount": 100 })).await;

    for (who, user) in [(&bob, bob.id()), (&alice, bob.id())] {
        let problem: Value = who
            .delete(&format!("/api/groups/{group}/members/{user}"))
            .await
            .assert_status(StatusCode::CONFLICT)
            .json();
        assert_eq!(
            problem["detail"],
            "this member still owes or is owed money; settle up first"
        );
    }
    alice
        .delete(&format!("/api/groups/{group}"))
        .await
        .assert_status(StatusCode::CONFLICT);
    assert_eq!(
        balances(&alice, group).await,
        [("bob".into(), 50), ("alice".into(), -50)]
    );
}

#[tokio::test]
async fn deleting_a_group_deletes_everything_in_it() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    let pets = create_category(&alice, group, "Pets", "expense").await;
    record(
        &bob,
        group,
        json!({ "category_id": pets.id, "amount": 300 }),
    )
    .await;
    let plan: Value = alice
        .get(&format!("/api/groups/{group}/settlement-plan"))
        .await
        .json();
    alice
        .post(&format!("/api/groups/{group}/settlements"))
        .json(&json!({ "revision": plan["revision"] }))
        .await
        .assert_status(StatusCode::CREATED);

    // Categories with transactions, the transactions, their shares, a settlement and its
    // transfers: the foreign keys cascade, and the category's own `NO ACTION` does not object.
    alice
        .delete(&format!("/api/groups/{group}"))
        .await
        .assert_status(StatusCode::NO_CONTENT);
    for user in [&alice, &bob] {
        user.get(&format!("/api/groups/{group}"))
            .await
            .assert_status(StatusCode::NOT_FOUND);
        assert_eq!(groups(user).await.len(), 1);
    }
    let db = app.get::<Db>();
    for table in [
        "categories",
        "transactions",
        "transaction_shares",
        "settlements",
        "settlement_transfers",
        "group_members",
        "group_invites",
    ] {
        let row = db
            .conn()
            .query_one_raw(sea_orm::Statement::from_string(
                db.conn().get_database_backend(),
                format!(
                    "SELECT COUNT(*) FROM {table} WHERE {}",
                    match table {
                        "transaction_shares" =>
                            "transaction_id NOT IN (SELECT id FROM transactions)".to_owned(),
                        "settlement_transfers" =>
                            "settlement_id NOT IN (SELECT id FROM settlements)".to_owned(),
                        _ => format!("group_id = {group}"),
                    }
                ),
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0, "{table}");
    }
}

#[tokio::test]
async fn the_group_list_shows_my_balance_in_each() {
    let app = start().await;
    let alice = register(&app, "alice").await;
    let bob = register(&app, "bob").await;
    let group = group_of(&alice, &[&bob]).await;
    record(&alice, group, json!({ "amount": 1000 })).await;

    let mine = groups(&alice).await;
    let trip = mine.iter().find(|g| g.id == group).unwrap();
    assert_eq!((trip.my_balance, trip.member_count), (500, 2));
    let his = groups(&bob).await;
    let trip = his.iter().find(|g| g.id == group).unwrap();
    assert_eq!((trip.my_balance, trip.my_role), (-500, Role::Member));
}
