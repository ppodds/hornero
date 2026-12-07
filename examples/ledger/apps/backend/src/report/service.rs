use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, DbErr, EntityTrait, QueryFilter, QuerySelect, Select};

use super::dto::{CategoryTotal, MonthTotal, Summary};
use super::month::Month;
use crate::category::service::CategoryService;
use crate::entity::Kind;
use crate::entity::category::Category;
use crate::entity::transaction::{self, Column};

/// Aggregates a group's transactions in SQL (`SUM`, `COUNT`, `GROUP BY`), then shapes the rows
/// in Rust. The totals are the group's: what the trip cost, not what each member's share was.
/// Settlement transfers are not incomes or expenses, so they are not in them. Reports only
/// read, so storage errors stay `DbErr`: with no filter for it, a raised `DbErr` is an opaque 500.
#[derive(Injectable)]
pub struct ReportService {
    db: Arc<Db>,
    categories: Arc<CategoryService>,
}

impl ReportService {
    pub async fn summary(
        &self,
        group_id: i32,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Summary, DbErr> {
        let rows: Vec<(Kind, i64, i64)> = between(group_id, from, to)
            .select_only()
            .column(Column::Kind)
            .column_as(Expr::col(Column::Amount).sum(), "total")
            .column_as(Expr::col(Column::Id).count(), "count")
            .group_by(Column::Kind)
            .into_tuple()
            .all(self.db.conn())
            .await?;
        let mut summary = Summary {
            from,
            to,
            income: 0,
            expense: 0,
            balance: 0,
            count: 0,
        };
        for (kind, total, count) in rows {
            match kind {
                Kind::Income => summary.income = total,
                Kind::Expense => summary.expense = total,
            }
            summary.count += count as u64;
        }
        summary.balance = summary.income - summary.expense;
        Ok(summary)
    }

    /// Largest first. Categories without transactions in the period are left out.
    pub async fn by_category(
        &self,
        group_id: i32,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        kind: Option<Kind>,
    ) -> Result<Vec<CategoryTotal>, DbErr> {
        let mut query = between(group_id, from, to);
        if let Some(kind) = kind {
            query = query.filter(Column::Kind.eq(kind));
        }
        let rows: Vec<(i32, i64, i64)> = query
            .select_only()
            .column(Column::CategoryId)
            .column_as(Expr::col(Column::Amount).sum(), "total")
            .column_as(Expr::col(Column::Id).count(), "count")
            .group_by(Column::CategoryId)
            .into_tuple()
            .all(self.db.conn())
            .await?;

        Ok(rank(rows, self.categories.list(group_id, kind).await?))
    }

    /// Every month of the range, oldest first; months without transactions are zeros.
    pub async fn monthly(
        &self,
        group_id: i32,
        from: Month,
        to: Month,
    ) -> Result<Vec<MonthTotal>, DbErr> {
        // Grouping by day keeps the SQL portable; `fold_months` folds the days into months.
        let rows: Vec<(NaiveDate, Kind, i64, i64)> =
            between(group_id, Some(from.first_day()), Some(to.last_day()))
                .select_only()
                .column(Column::Date)
                .column(Column::Kind)
                .column_as(Expr::col(Column::Amount).sum(), "total")
                .column_as(Expr::col(Column::Id).count(), "count")
                .group_by(Column::Date)
                .group_by(Column::Kind)
                .into_tuple()
                .all(self.db.conn())
                .await?;
        Ok(fold_months(from, to, rows))
    }
}

/// Pairs `(category id, total, count)` rows with their categories, works out each total's share
/// of its kind, and ranks them largest first, ties by id. With both kinds present, incomes and
/// expenses each add up to 1 on their own.
fn rank(rows: Vec<(i32, i64, i64)>, categories: Vec<Category>) -> Vec<CategoryTotal> {
    let mut categories: HashMap<i32, Category> = categories
        .into_iter()
        .map(|category| (category.id, category))
        .collect();
    // The foreign key guarantees every row a category; `filter_map` only keeps the types honest.
    let mut totals: Vec<CategoryTotal> = rows
        .into_iter()
        .filter_map(|(id, total, count)| {
            Some(CategoryTotal {
                category: categories.remove(&id)?,
                total,
                count: count as u64,
                share: 0.0,
            })
        })
        .collect();

    let mut per_kind: HashMap<Kind, i64> = HashMap::new();
    for total in &totals {
        *per_kind.entry(total.category.kind).or_default() += total.total;
    }
    for total in &mut totals {
        let whole = per_kind[&total.category.kind];
        total.share = if whole == 0 {
            0.0
        } else {
            total.total as f64 / whole as f64
        };
    }
    totals.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then(a.category.id.cmp(&b.category.id))
    });
    totals
}

/// Folds `(day, kind, total, count)` rows into every month from `from` through `to`, oldest
/// first. Months without rows are zeros; rows outside the range are ignored.
fn fold_months(
    from: Month,
    to: Month,
    rows: impl IntoIterator<Item = (NaiveDate, Kind, i64, i64)>,
) -> Vec<MonthTotal> {
    let mut months = BTreeMap::new();
    let mut month = from;
    while month <= to {
        months.insert(
            month,
            MonthTotal {
                month,
                income: 0,
                expense: 0,
                balance: 0,
                count: 0,
            },
        );
        month = month.next();
    }
    for (date, kind, total, count) in rows {
        let Some(entry) = months.get_mut(&Month::of(date)) else {
            continue;
        };
        match kind {
            Kind::Income => entry.income += total,
            Kind::Expense => entry.expense += total,
        }
        entry.count += count as u64;
    }
    months
        .into_values()
        .map(|mut entry| {
            entry.balance = entry.income - entry.expense;
            entry
        })
        .collect()
}

/// The group's transactions of a period, both ends inclusive.
fn between(
    group_id: i32,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Select<transaction::Entity> {
    let mut query = transaction::Entity::find().filter(Column::GroupId.eq(group_id));
    if let Some(from) = from {
        query = query.filter(Column::Date.gte(from));
    }
    if let Some(to) = to {
        query = query.filter(Column::Date.lte(to));
    }
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(id: i32, kind: Kind) -> Category {
        Category {
            id,
            group_id: 1,
            name: format!("category {id}"),
            kind,
            color: "#123456".into(),
            icon: "🧪".into(),
        }
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn shares_are_worked_out_within_each_kind() {
        let categories = vec![
            category(1, Kind::Expense),
            category(2, Kind::Expense),
            category(3, Kind::Income),
        ];
        let ranked = rank(vec![(1, 300, 2), (2, 100, 1), (3, 5000, 1)], categories);
        let rows: Vec<(i32, i64, u64, f64)> = ranked
            .iter()
            .map(|t| (t.category.id, t.total, t.count, t.share))
            .collect();
        // The income is the whole of the incomes, however small the expenses are next to it.
        assert_eq!(
            rows,
            [(3, 5000, 1, 1.0), (1, 300, 2, 0.75), (2, 100, 1, 0.25)]
        );
    }

    #[test]
    fn equal_totals_are_ranked_by_id() {
        let categories = vec![category(7, Kind::Expense), category(4, Kind::Expense)];
        let ranked = rank(vec![(7, 100, 1), (4, 100, 1)], categories);
        let ids: Vec<i32> = ranked.iter().map(|t| t.category.id).collect();
        assert_eq!(ids, [4, 7]);
        assert!(ranked.iter().all(|t| t.share == 0.5));
    }

    #[test]
    fn rows_without_a_listed_category_are_left_out() {
        // `by_category` lists the categories of one kind only; rows of the other are dropped.
        let ranked = rank(
            vec![(1, 100, 1), (9, 500, 1)],
            vec![category(1, Kind::Expense)],
        );
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].share, 1.0);
    }

    #[test]
    fn days_fold_into_months_across_a_year_boundary() {
        let rows = [
            (day("2026-12-01"), Kind::Expense, 300, 2),
            (day("2026-12-31"), Kind::Expense, 200, 1),
            (day("2026-12-31"), Kind::Income, 100, 1),
            (day("2027-01-01"), Kind::Income, 5000, 1),
        ];
        let months = fold_months("2026-11".parse().unwrap(), "2027-02".parse().unwrap(), rows);
        let rows: Vec<(String, i64, i64, i64, u64)> = months
            .iter()
            .map(|m| (m.month.to_string(), m.income, m.expense, m.balance, m.count))
            .collect();
        assert_eq!(
            rows,
            [
                ("2026-11".into(), 0, 0, 0, 0),
                ("2026-12".into(), 100, 500, -400, 4),
                ("2027-01".into(), 5000, 0, 5000, 1),
                ("2027-02".into(), 0, 0, 0, 0),
            ]
        );
    }

    #[test]
    fn rows_outside_the_range_are_ignored() {
        let months = fold_months(
            "2026-12".parse().unwrap(),
            "2026-12".parse().unwrap(),
            [
                (day("2026-11-30"), Kind::Expense, 300, 1),
                (day("2027-01-01"), Kind::Expense, 300, 1),
            ],
        );
        assert_eq!(months.len(), 1);
        assert_eq!((months[0].expense, months[0].count), (0, 0));
    }
}
