use chrono::{DateTime, NaiveDate, Utc};
use garde::Validate;
use hornero::openapi::{IntoParams, ToSchema};
use serde::{Deserialize, Serialize};

use super::split::Part;
use crate::auth::dto::UserRef;
use crate::common::{MAX_MEMBERS, not_before};
use crate::entity::{Kind, SplitMethod};

/// The largest amount, in minor units: one billion in major units.
pub const MAX_AMOUNT: i64 = 100_000_000_000;

/// A new transaction.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTransaction {
    /// The category to file it under; the transaction takes the category's kind.
    #[garde(skip)]
    #[schema(example = 1)]
    pub category_id: i32,
    /// In minor units (cents): 1 to 100,000,000,000.
    #[garde(range(min = 1, max = MAX_AMOUNT))]
    #[schema(minimum = 1, maximum = 100_000_000_000_i64, example = 12050)]
    pub amount: i64,
    /// The day the money moved, `YYYY-MM-DD`.
    #[garde(skip)]
    pub date: NaiveDate,
    /// Up to 200 characters, trimmed; empty when omitted.
    #[serde(default)]
    #[garde(length(chars, max = 200))]
    #[schema(max_length = 200, example = "Lunch with the team")]
    pub note: String,
    /// Who paid the expense, or received the income: a member. The caller when absent.
    #[garde(skip)]
    #[schema(nullable = false)]
    pub payer_id: Option<i32>,
    /// Who shares it, and how. Every member, equally, when absent.
    #[garde(dive)]
    #[schema(nullable = false)]
    pub split: Option<SplitInput>,
}

/// Changes to a transaction; absent fields stay as they are.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateTransaction {
    /// Moving it to a category of the other kind turns an expense into an income, or back.
    #[garde(skip)]
    #[schema(nullable = false)]
    pub category_id: Option<i32>,
    /// In minor units (cents): 1 to 100,000,000,000.
    #[garde(inner(range(min = 1, max = MAX_AMOUNT)))]
    #[schema(nullable = false, minimum = 1, maximum = 100_000_000_000_i64)]
    pub amount: Option<i64>,
    /// `YYYY-MM-DD`.
    #[garde(skip)]
    #[schema(nullable = false)]
    pub date: Option<NaiveDate>,
    /// Up to 200 characters, trimmed; an empty string clears it.
    #[garde(inner(length(chars, max = 200)))]
    #[schema(nullable = false, max_length = 200)]
    pub note: Option<String>,
    /// A member.
    #[garde(skip)]
    #[schema(nullable = false)]
    pub payer_id: Option<i32>,
    /// Replaces the split. Without it, a new `amount` is divided as before: by the same
    /// participants and weights for `equal` and `shares`; an `exact` split must be resent.
    #[garde(dive)]
    #[schema(nullable = false)]
    pub split: Option<SplitInput>,
}

/// Who shares a transaction, and how. The cents left over by `equal` and `shares` go one each
/// to the largest remainders, lower user ids first: the shares always add up to the amount.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitInput {
    #[garde(skip)]
    pub method: SplitMethod,
    /// 1 to 50 members of the group, each once.
    #[garde(length(min = 1, max = MAX_MEMBERS), dive)]
    #[schema(min_items = 1, max_items = 50)]
    pub participants: Vec<ParticipantInput>,
}

impl SplitInput {
    pub fn parts(&self) -> Vec<Part> {
        self.participants
            .iter()
            .map(|p| Part {
                user_id: p.user_id,
                value: p.value,
            })
            .collect()
    }
}

/// One member's part of a split.
#[derive(Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ParticipantInput {
    #[garde(skip)]
    pub user_id: i32,
    /// Cents for `exact` (0 to the amount; together exactly the amount), a weight from 1 to
    /// 1000 for `shares`; absent for `equal`.
    #[garde(skip)]
    #[schema(nullable = false, minimum = 0)]
    pub value: Option<i64>,
}

/// One income or expense of a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Transaction {
    pub id: i32,
    pub category_id: i32,
    /// The kind of the category.
    pub kind: Kind,
    /// In minor units (cents), always positive: `kind` says which way the money went.
    #[schema(example = 12050, minimum = 1)]
    pub amount: i64,
    /// The day the money moved.
    pub date: NaiveDate,
    /// Free text; empty when there is none.
    pub note: String,
    /// Who paid the expense, or received the income.
    pub payer: UserRef,
    /// Who recorded it. They and the group's owner may change it.
    pub created_by: UserRef,
    pub split_method: SplitMethod,
    /// By user id; the amounts add up to `amount`.
    pub shares: Vec<Share>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A member's part of a transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Share {
    pub user: UserRef,
    /// What the split gave: cents for `exact`, a weight for `shares`, nothing for `equal`.
    pub value: Option<i64>,
    /// What it works out to, in cents.
    pub amount: i64,
}

/// The order of the transaction list: a field name, `-` first for descending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, ToSchema)]
pub enum TransactionSort {
    #[serde(rename = "date")]
    DateAsc,
    #[default]
    #[serde(rename = "-date")]
    DateDesc,
    #[serde(rename = "amount")]
    AmountAsc,
    #[serde(rename = "-amount")]
    AmountDesc,
}

fn first_page() -> u64 {
    1
}

fn default_per_page() -> u64 {
    20
}

/// Filters, order and page of the transaction list. Every filter is optional, and they combine.
#[derive(Deserialize, Validate, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TransactionQuery {
    /// Only transactions on or after this day.
    #[garde(skip)]
    pub from: Option<NaiveDate>,
    /// Only transactions on or before this day; not before `from`.
    #[garde(custom(not_before(&self.from)))]
    pub to: Option<NaiveDate>,
    /// Only incomes or only expenses.
    #[garde(skip)]
    pub kind: Option<Kind>,
    /// Only the transactions of this category.
    #[garde(skip)]
    pub category_id: Option<i32>,
    /// Only transactions whose note contains this text.
    #[garde(inner(length(chars, max = 100)))]
    #[param(max_length = 100)]
    pub q: Option<String>,
    /// `-date` (newest first) when absent. Ties are broken by id, in the same direction.
    // No `default = ..` here: on an inlined enum, utoipa wraps it in an `allOf` with an object.
    #[serde(default)]
    #[garde(skip)]
    #[param(inline)]
    pub sort: TransactionSort,
    /// 1-based.
    #[serde(default = "first_page")]
    #[garde(range(min = 1))]
    #[param(minimum = 1, default = 1)]
    pub page: u64,
    /// 1 to 100.
    #[serde(default = "default_per_page")]
    #[garde(range(min = 1, max = 100))]
    #[param(minimum = 1, maximum = 100, default = 20)]
    pub per_page: u64,
}

/// One page of the transaction list.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TransactionPage {
    pub items: Vec<Transaction>,
    /// How many transactions match the filters, on all pages.
    pub total: u64,
    /// The page number, 1-based.
    pub page: u64,
    pub per_page: u64,
    /// 0 when nothing matches.
    pub total_pages: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::common::invalid_fields;

    fn create(changes: Value) -> CreateTransaction {
        let mut body = json!({ "category_id": 1, "amount": 12050, "date": "2026-12-06" });
        body.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        serde_json::from_value(body).unwrap()
    }

    fn query(body: Value) -> TransactionQuery {
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn amounts_run_from_one_cent_to_the_maximum() {
        for amount in [1, MAX_AMOUNT] {
            assert!(invalid_fields(&create(json!({ "amount": amount }))).is_empty());
        }
        for amount in [0, -100, MAX_AMOUNT + 1] {
            assert_eq!(
                invalid_fields(&create(json!({ "amount": amount }))),
                ["amount"],
                "{amount}"
            );
        }
    }

    #[test]
    fn the_note_is_optional_and_at_most_200_characters() {
        assert_eq!(create(json!({})).note, "");
        assert!(invalid_fields(&create(json!({ "note": "備".repeat(200) }))).is_empty());
        assert_eq!(
            invalid_fields(&create(json!({ "note": "備".repeat(201) }))),
            ["note"]
        );
    }

    #[test]
    fn an_update_checks_only_the_fields_it_sends() {
        let update = |body: Value| serde_json::from_value::<UpdateTransaction>(body).unwrap();
        assert!(invalid_fields(&update(json!({}))).is_empty());
        assert_eq!(invalid_fields(&update(json!({ "amount": 0 }))), ["amount"]);
        assert_eq!(
            invalid_fields(&update(json!({ "note": "x".repeat(201) }))),
            ["note"]
        );
        // The kind follows the category; it is not a field of its own.
        assert!(serde_json::from_value::<UpdateTransaction>(json!({ "kind": "income" })).is_err());
    }

    #[test]
    fn the_list_defaults_to_the_first_20_newest() {
        let defaults = query(json!({}));
        assert_eq!(
            (defaults.page, defaults.per_page, defaults.sort),
            (1, 20, TransactionSort::DateDesc)
        );
        assert!(invalid_fields(&defaults).is_empty());
    }

    #[test]
    fn sort_names_a_field_with_an_optional_minus() {
        for (text, sort) in [
            ("date", TransactionSort::DateAsc),
            ("-date", TransactionSort::DateDesc),
            ("amount", TransactionSort::AmountAsc),
            ("-amount", TransactionSort::AmountDesc),
        ] {
            assert_eq!(
                serde_json::from_value::<TransactionSort>(json!(text)).unwrap(),
                sort
            );
        }
        assert!(serde_json::from_value::<TransactionSort>(json!("note")).is_err());
    }

    #[test]
    fn paging_and_search_have_bounds() {
        for valid in [
            json!({ "per_page": 1 }),
            json!({ "per_page": 100 }),
            json!({ "q": "x".repeat(100) }),
            json!({ "from": "2026-12-01", "to": "2026-12-01" }),
        ] {
            assert!(invalid_fields(&query(valid.clone())).is_empty(), "{valid}");
        }
        for (invalid, field) in [
            (json!({ "page": 0 }), "page"),
            (json!({ "per_page": 0 }), "per_page"),
            (json!({ "per_page": 101 }), "per_page"),
            (json!({ "q": "x".repeat(101) }), "q"),
            (json!({ "from": "2026-12-02", "to": "2026-12-01" }), "to"),
        ] {
            assert_eq!(
                invalid_fields(&query(invalid.clone())),
                [field],
                "{invalid}"
            );
        }
    }
}
