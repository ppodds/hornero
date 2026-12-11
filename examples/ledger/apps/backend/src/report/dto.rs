use chrono::NaiveDate;
use garde::Validate;
use hornero::openapi::{IntoParams, ToSchema};
use hornero_validation::ValidationDoc;
use serde::{Deserialize, Serialize};

use super::month::Month;
use crate::common::not_before;
use crate::entity::Kind;
use crate::entity::category::Category;

/// The most months one monthly report covers.
pub const MAX_MONTHS: u32 = 120;

/// A period, both ends inclusive and optional: without them it is all time.
#[derive(Deserialize, Validate, IntoParams, ValidationDoc)]
#[into_params(parameter_in = Query)]
pub struct ReportRange {
    /// The first day counted.
    #[garde(skip)]
    pub from: Option<NaiveDate>,
    /// The last day counted; not before `from`.
    #[garde(custom(not_before(&self.from)))]
    pub to: Option<NaiveDate>,
}

/// A period and, optionally, one side of the ledger.
#[derive(Deserialize, Validate, IntoParams, ValidationDoc)]
#[into_params(parameter_in = Query)]
pub struct CategoryReportQuery {
    /// The first day counted.
    #[garde(skip)]
    pub from: Option<NaiveDate>,
    /// The last day counted; not before `from`.
    #[garde(custom(not_before(&self.from)))]
    pub to: Option<NaiveDate>,
    /// Only the categories of this kind.
    #[garde(skip)]
    pub kind: Option<Kind>,
}

fn months_from(from: &Month) -> impl FnOnce(&Month, &()) -> garde::Result + '_ {
    move |to, _| match from.count_through(*to) {
        0 => Err(garde::Error::new("must not be before `from`")),
        n if n > MAX_MONTHS => Err(garde::Error::new(format!(
            "spans {n} months; at most {MAX_MONTHS} are allowed"
        ))),
        _ => Ok(()),
    }
}

/// A range of months, both ends inclusive.
#[derive(Deserialize, Validate, IntoParams, ValidationDoc)]
#[into_params(parameter_in = Query)]
pub struct MonthlyQuery {
    /// The first month, `YYYY-MM`.
    #[garde(skip)]
    #[param(value_type = String, pattern = r"^[0-9]{4}-(0[1-9]|1[0-2])$", example = "2026-01")]
    pub from: Month,
    /// The last month, `YYYY-MM`: not before `from`, and at most 120 months after it.
    #[garde(custom(months_from(&self.from)))]
    #[param(value_type = String, pattern = r"^[0-9]{4}-(0[1-9]|1[0-2])$", example = "2026-12")]
    pub to: Month,
}

/// The totals of a period. Amounts are in minor units.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Summary {
    /// The first day counted, as requested.
    pub from: Option<NaiveDate>,
    /// The last day counted, as requested.
    pub to: Option<NaiveDate>,
    /// The sum of the incomes.
    pub income: i64,
    /// The sum of the expenses.
    pub expense: i64,
    /// `income - expense`: negative when more went out than came in.
    pub balance: i64,
    /// How many transactions the period has.
    pub count: u64,
}

/// One category's part of a period.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CategoryTotal {
    pub category: Category,
    /// The sum of its transactions, in minor units.
    pub total: i64,
    /// How many transactions it has in the period.
    pub count: u64,
    /// `total` over the total of every category of the same kind, from 0 to 1.
    #[schema(minimum = 0, maximum = 1, example = 0.25)]
    pub share: f64,
}

/// The totals of one month. Amounts are in minor units.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MonthTotal {
    /// `YYYY-MM`.
    #[schema(value_type = String, pattern = r"^[0-9]{4}-(0[1-9]|1[0-2])$", example = "2026-12")]
    pub month: Month,
    pub income: i64,
    pub expense: i64,
    /// `income - expense`.
    pub balance: i64,
    /// How many transactions the month has.
    pub count: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::invalid_fields;

    fn monthly(from: &str, to: &str) -> MonthlyQuery {
        MonthlyQuery {
            from: from.parse().unwrap(),
            to: to.parse().unwrap(),
        }
    }

    #[test]
    fn a_monthly_report_covers_one_to_120_months() {
        assert!(invalid_fields(&monthly("2026-12", "2026-12")).is_empty());
        assert!(
            invalid_fields(&monthly("2017-01", "2026-12")).is_empty(),
            "exactly 120 months"
        );
        assert_eq!(invalid_fields(&monthly("2016-12", "2026-12")), ["to"]);
        assert_eq!(invalid_fields(&monthly("2026-12", "2026-11")), ["to"]);
    }

    #[test]
    fn a_too_long_range_says_how_long_it_is() {
        let report = monthly("2016-12", "2026-12").validate().unwrap_err();
        let (_, error) = report.iter().next().unwrap();
        assert_eq!(error.message(), "spans 121 months; at most 120 are allowed");
    }

    #[test]
    fn report_ranges_may_not_end_before_they_start() {
        let day = |text: &str| Some(text.parse().unwrap());
        let range = ReportRange {
            from: day("2026-12-02"),
            to: day("2026-12-01"),
        };
        assert_eq!(invalid_fields(&range), ["to"]);
        let by_category = CategoryReportQuery {
            from: day("2026-12-02"),
            to: day("2026-12-01"),
            kind: None,
        };
        assert_eq!(invalid_fields(&by_category), ["to"]);
    }
}
