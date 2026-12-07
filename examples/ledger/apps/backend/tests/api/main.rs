//! The API end to end, through the router, on an in-memory database per test.
//!
//! * [`platform`] – the document, the default-deny security, storage failures, old databases.
//! * [`auth`] – accounts and sessions.
//! * [`groups`] – groups, members and invites.
//! * [`categories`], [`transactions`], [`reports`] – a group's books.
//! * [`settlements`] – balances, plans and settling up.

mod auth;
mod categories;
mod groups;
mod platform;
mod reports;
mod settlements;
mod support;
mod transactions;
