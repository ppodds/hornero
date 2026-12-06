//! The SeaORM entities. They live outside the feature modules because more than one module
//! queries most tables: balances add up transactions, shares and transfers; every group-scoped
//! module checks memberships. Code may share entities; providers still go through DI.
//!
//! Categories double as the API's response schema (`#[derive(ToSchema)]`, renamed with
//! `#[schema(as = ..)]`). The other tables answer through DTOs: a transaction's response carries
//! its shares and the names of the people involved, and a user's row has a password hash.

pub mod category;
pub mod group;
pub mod invite;
pub mod member;
pub mod session;
pub mod settlement;
pub mod share;
pub mod transaction;
pub mod transfer;
pub mod user;

use hornero::openapi::ToSchema;
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// Which way money moves. A transaction takes the kind of its category.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::N(8))")]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[sea_orm(string_value = "income")]
    Income,
    #[sea_orm(string_value = "expense")]
    Expense,
}

/// How a transaction is divided among the members it is shared with.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::N(8))")]
#[serde(rename_all = "lowercase")]
pub enum SplitMethod {
    /// Everyone pays the same; the cents left over go to the lowest user ids.
    #[sea_orm(string_value = "equal")]
    Equal,
    /// Each participant's `value` is what they pay, in cents; the values add up to the amount.
    #[sea_orm(string_value = "exact")]
    Exact,
    /// Each participant's `value` is a weight from 1 to 1000; the amount is divided in
    /// proportion.
    #[sea_orm(string_value = "shares")]
    Shares,
}

impl SplitMethod {
    pub fn name(self) -> &'static str {
        match self {
            SplitMethod::Equal => "equal",
            SplitMethod::Exact => "exact",
            SplitMethod::Shares => "shares",
        }
    }
}

/// What a member may do in a group. The owner renames and deletes it and removes members.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    EnumIter,
    DeriveActiveEnum,
    Serialize,
    Deserialize,
    ToSchema,
)]
#[sea_orm(rs_type = "String", db_type = "String(StringLen::N(8))")]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[sea_orm(string_value = "owner")]
    Owner,
    #[sea_orm(string_value = "member")]
    Member,
}
