//! The document's metadata, and the one thing the handler signatures cannot say: the `Location`
//! header of a 201.

use hornero::openapi::OpenApiConfig;
use hornero::openapi::utoipa::openapi::schema::{Object, Type};
use hornero::openapi::utoipa::openapi::{Header, OpenApi, RefOr};

const DESCRIPTION: &str = "\
A shared expense tracker, built with hornero as an example of a RESTful API: groups of people \
record what they spend, split each expense among themselves, and settle up in as few \
transfers as possible.

- **Logging in** sets an HttpOnly cookie, `ledger_session`; every route but `/auth/register`, \
`/auth/login` and `/auth/logout` needs it. Swagger UI's *Authorize* cannot set a cookie: run \
`POST /api/auth/login` here instead, and the browser sends the cookie from then on.
- **Groups** hold everything else. A group you are not in answers 404, as if it did not exist; \
an action you may not take in your own group answers 403.
- **Amounts** are integers in minor units (cents): `12050` is 120.50. They are always positive; \
a transaction's `kind` says which way the money went. A split's shares always add up to the \
amount: cents left over go one each to the largest remainders, lower user ids first.
- **Balances** are positive for those owed money. Every write that changes one moves the \
group's `revision` on; a settlement is confirmed against the revision of the plan it saw.
- **Dates** are `YYYY-MM-DD` and **months** `YYYY-MM`. Ranges include both ends.
- **Errors** are [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem documents \
(`application/problem+json`). A 422 lists the invalid fields under `errors`, each with a `path` \
and a `message`.
- **Created** resources answer 201 with their URL in `Location`. `PATCH` changes only the fields \
it sends, and rejects fields it does not know.";

/// Shared by the `OpenApiModule` and the test that exports `openapi.json` for the front end.
pub fn config() -> OpenApiConfig {
    OpenApiConfig::new("Ledger API", env!("CARGO_PKG_VERSION"))
        .description(DESCRIPTION)
        .tag("Auth", "Accounts and the session cookie.")
        .tag(
            "Groups",
            "Shared ledgers. Every account starts with one of its own, 「我的帳本」.",
        )
        .tag("Members", "Who is in a group, and the invites that bring people in.")
        .tag(
            "Categories",
            "What a group's transactions are filed under. A category is an income or an expense category for good.",
        )
        .tag("Transactions", "Every income and expense, who paid it and how it is split.")
        .tag(
            "Settlements",
            "Who owes whom, and settling up in the fewest transfers.",
        )
        .tag(
            "Reports",
            "Read-only totals computed from a group's transactions.",
        )
        .modify(document_location)
}

/// Every 201 carries the URL of what it created.
fn document_location(doc: &mut OpenApi) {
    for item in doc.paths.paths.values_mut() {
        let Some(operation) = item.post.as_mut() else {
            continue;
        };
        let Some(RefOr::T(created)) = operation.responses.responses.get_mut("201") else {
            continue;
        };
        let mut location = Header::new(Object::with_type(Type::String));
        location.description = Some("The URL of the created resource".into());
        created
            .headers
            .insert("Location".into(), RefOr::T(location));
    }
}
