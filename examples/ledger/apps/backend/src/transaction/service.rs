use std::collections::{BTreeSet, HashMap};

use chrono::Utc;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::sea_query::LikeExpr;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DbErr, EntityTrait,
    ItemsAndPagesNumber, PaginatorTrait, QueryFilter, QueryOrder, Select, TransactionTrait,
};

use super::dto::{
    CreateTransaction, Share, Transaction, TransactionPage, TransactionQuery, TransactionSort,
    UpdateTransaction,
};
use super::error::TransactionError;
use super::split::{self, Part};
use crate::access::{Membership, member_ids};
use crate::auth::dto::People;
use crate::balance::BalanceService;
use crate::category::service::CategoryService;
use crate::common::FieldError;
use crate::entity::{SplitMethod, share, transaction};

const NOT_A_MEMBER: &str = "is not a member of this group";

/// Transaction business logic, always within one group. Categories come from the exported
/// `CategoryService`, so this module never queries their table itself.
///
/// Every write runs in a database transaction that starts by moving the group's revision on
/// (`BalanceService::bump`): the write lock is taken first, so membership and category checks
/// read what the write will see.
#[derive(Injectable)]
pub struct TransactionService {
    db: Arc<Db>,
    categories: Arc<CategoryService>,
    balances: Arc<BalanceService>,
}

impl TransactionService {
    pub async fn list(
        &self,
        group_id: i32,
        query: TransactionQuery,
    ) -> Result<TransactionPage, TransactionError> {
        let conn = self.db.conn();
        let paginator = filtered(group_id, &query).paginate(conn, query.per_page);
        let ItemsAndPagesNumber {
            number_of_items,
            number_of_pages,
        } = paginator.num_items_and_pages().await?;
        let models = paginator.fetch_page(query.page - 1).await?;
        Ok(TransactionPage {
            items: responses(conn, models).await?,
            total: number_of_items,
            page: query.page,
            per_page: query.per_page,
            total_pages: number_of_pages,
        })
    }

    pub async fn get(&self, group_id: i32, id: i32) -> Result<Transaction, TransactionError> {
        let conn = self.db.conn();
        let model = find(conn, group_id, id).await?;
        Ok(response(conn, model).await?)
    }

    pub async fn create(
        &self,
        me: &Membership,
        input: CreateTransaction,
    ) -> Result<Transaction, TransactionError> {
        let txn = self.db.begin().await?;
        self.balances.bump(&txn, me.group_id, None).await?;
        let members = member_ids(&txn, me.group_id).await?;

        let mut errors = Vec::new();
        let category = self
            .categories
            .find(&txn, me.group_id, input.category_id)
            .await?;
        if category.is_none() {
            errors.push(unknown_category(input.category_id));
        }
        let payer_id = input.payer_id.unwrap_or(me.user_id());
        if !members.contains(&payer_id) {
            errors.push(FieldError::new("payer_id", NOT_A_MEMBER));
        }
        let (method, parts) = match &input.split {
            Some(split) => (split.method, split.parts()),
            None => (SplitMethod::Equal, everyone(&members)),
        };
        let shares = resolve(input.amount, method, &parts, &members, &mut errors);
        let Some(category) = category.filter(|_| errors.is_empty()) else {
            return Err(TransactionError::Invalid(errors));
        };

        let now = Utc::now();
        let model = transaction::ActiveModel {
            id: ActiveValue::NotSet,
            group_id: ActiveValue::Set(me.group_id),
            category_id: ActiveValue::Set(category.id),
            kind: ActiveValue::Set(category.kind),
            amount: ActiveValue::Set(input.amount),
            date: ActiveValue::Set(input.date),
            note: ActiveValue::Set(input.note.trim().to_owned()),
            payer_id: ActiveValue::Set(payer_id),
            created_by: ActiveValue::Set(me.user_id()),
            split_method: ActiveValue::Set(method),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(&txn)
        .await?;
        insert_shares(&txn, model.id, &shares).await?;
        let created = response(&txn, model).await?;
        txn.commit().await?;
        Ok(created)
    }

    pub async fn update(
        &self,
        me: &Membership,
        id: i32,
        input: UpdateTransaction,
    ) -> Result<Transaction, TransactionError> {
        let existing = find(self.db.conn(), me.group_id, id).await?;
        authorize(me, &existing)?;

        let txn = self.db.begin().await?;
        self.balances.bump(&txn, me.group_id, None).await?;
        let members = member_ids(&txn, me.group_id).await?;
        let old_shares = shares_of(&txn, &[id]).await?;
        ensure_involved_are_members(&existing, &old_shares, &members)?;

        let mut errors = Vec::new();
        // `set_if_not_equals` leaves equal values unchanged: a PATCH that changes nothing writes
        // nothing, and keeps `updated_at`.
        let mut model: transaction::ActiveModel = existing.clone().into();
        if let Some(category_id) = input.category_id {
            match self.categories.find(&txn, me.group_id, category_id).await? {
                Some(category) => {
                    model.category_id.set_if_not_equals(category.id);
                    model.kind.set_if_not_equals(category.kind);
                }
                None => errors.push(unknown_category(category_id)),
            }
        }
        let amount = input.amount.unwrap_or(existing.amount);
        model.amount.set_if_not_equals(amount);
        if let Some(date) = input.date {
            model.date.set_if_not_equals(date);
        }
        if let Some(note) = input.note {
            model.note.set_if_not_equals(note.trim().to_owned());
        }
        if let Some(payer_id) = input.payer_id {
            if !members.contains(&payer_id) {
                errors.push(FieldError::new("payer_id", NOT_A_MEMBER));
            }
            model.payer_id.set_if_not_equals(payer_id);
        }
        let new_shares = match &input.split {
            Some(split) => {
                model.split_method.set_if_not_equals(split.method);
                Some(resolve(
                    amount,
                    split.method,
                    &split.parts(),
                    &members,
                    &mut errors,
                ))
            }
            None if amount != existing.amount => {
                if existing.split_method == SplitMethod::Exact {
                    errors.push(FieldError::new(
                        "split",
                        "resend the split when the amount of an exact split changes",
                    ));
                    None
                } else {
                    let parts = old_shares
                        .iter()
                        .map(|s| Part {
                            user_id: s.user_id,
                            value: s.value,
                        })
                        .collect::<Vec<_>>();
                    Some(resolve(
                        amount,
                        existing.split_method,
                        &parts,
                        &members,
                        &mut errors,
                    ))
                }
            }
            None => None,
        };
        if !errors.is_empty() {
            return Err(TransactionError::Invalid(errors));
        }
        let new_shares = new_shares.filter(|new| !same_shares(new, &old_shares));

        if !model.is_changed() && new_shares.is_none() {
            // Nothing to write: rolling back undoes the revision bump too.
            let unchanged = response(&txn, existing).await?;
            txn.rollback().await?;
            return Ok(unchanged);
        }
        model.updated_at = ActiveValue::Set(Utc::now());
        let model = model.update(&txn).await?;
        if let Some(shares) = new_shares {
            share::Entity::delete_many()
                .filter(share::Column::TransactionId.eq(id))
                .exec(&txn)
                .await?;
            insert_shares(&txn, id, &shares).await?;
        }
        let updated = response(&txn, model).await?;
        txn.commit().await?;
        Ok(updated)
    }

    pub async fn delete(&self, me: &Membership, id: i32) -> Result<(), TransactionError> {
        let existing = find(self.db.conn(), me.group_id, id).await?;
        authorize(me, &existing)?;

        let txn = self.db.begin().await?;
        self.balances.bump(&txn, me.group_id, None).await?;
        let members = member_ids(&txn, me.group_id).await?;
        let shares = shares_of(&txn, &[id]).await?;
        ensure_involved_are_members(&existing, &shares, &members)?;
        // The shares go with it: their foreign key cascades.
        transaction::Entity::delete_by_id(id).exec(&txn).await?;
        txn.commit().await?;
        Ok(())
    }
}

/// A transaction of the group. Another group's is as missing as one that never was.
async fn find(
    conn: &impl ConnectionTrait,
    group_id: i32,
    id: i32,
) -> Result<transaction::Model, TransactionError> {
    transaction::Entity::find_by_id(id)
        .filter(transaction::Column::GroupId.eq(group_id))
        .one(conn)
        .await?
        .ok_or(TransactionError::NotFound(id))
}

/// Decision D5: whoever recorded it, or the owner.
fn authorize(me: &Membership, existing: &transaction::Model) -> Result<(), TransactionError> {
    if existing.created_by == me.user_id() || me.is_owner() {
        Ok(())
    } else {
        Err(TransactionError::NotAllowed)
    }
}

/// Changing a transaction changes the balances of its payer and participants. Someone who left
/// has a balance of zero, and must keep it.
fn ensure_involved_are_members(
    existing: &transaction::Model,
    shares: &[share::Model],
    members: &BTreeSet<i32>,
) -> Result<(), TransactionError> {
    let involved = std::iter::once(existing.payer_id).chain(shares.iter().map(|s| s.user_id));
    for user in involved {
        if !members.contains(&user) {
            return Err(TransactionError::FormerMember);
        }
    }
    Ok(())
}

fn unknown_category(id: i32) -> FieldError {
    FieldError::new("category_id", format!("category {id} not found"))
}

/// Every member, for the default split.
fn everyone(members: &BTreeSet<i32>) -> Vec<Part> {
    members
        .iter()
        .map(|&user_id| Part {
            user_id,
            value: None,
        })
        .collect()
}

/// Checks a split's participants are members and its numbers add up, adding what is wrong to
/// `errors` with paths under `split`.
fn resolve(
    amount: i64,
    method: SplitMethod,
    parts: &[Part],
    members: &BTreeSet<i32>,
    errors: &mut Vec<FieldError>,
) -> Vec<split::Share> {
    for (index, part) in parts.iter().enumerate() {
        if !members.contains(&part.user_id) {
            errors.push(FieldError::new(
                format!("split.participants[{index}].user_id"),
                NOT_A_MEMBER,
            ));
        }
    }
    match split::split(amount, method, parts) {
        Ok(shares) => shares,
        Err(problems) => {
            errors.extend(problems.into_iter().map(|p| p.within("split")));
            Vec::new()
        }
    }
}

fn same_shares(new: &[split::Share], old: &[share::Model]) -> bool {
    let key = |user_id: i32, value: Option<i64>, amount: i64| (user_id, value, amount);
    let mut old: Vec<_> = old
        .iter()
        .map(|s| key(s.user_id, s.value, s.amount))
        .collect();
    old.sort_unstable();
    let new: Vec<_> = new
        .iter()
        .map(|s| key(s.user_id, s.value, s.amount))
        .collect();
    new == old
}

async fn insert_shares(
    conn: &impl ConnectionTrait,
    transaction_id: i32,
    shares: &[split::Share],
) -> Result<(), DbErr> {
    let rows = shares.iter().map(|s| share::ActiveModel {
        transaction_id: ActiveValue::Set(transaction_id),
        user_id: ActiveValue::Set(s.user_id),
        value: ActiveValue::Set(s.value),
        amount: ActiveValue::Set(s.amount),
    });
    share::Entity::insert_many(rows).exec(conn).await?;
    Ok(())
}

/// The shares of some transactions, by transaction and user.
async fn shares_of(conn: &impl ConnectionTrait, ids: &[i32]) -> Result<Vec<share::Model>, DbErr> {
    share::Entity::find()
        .filter(share::Column::TransactionId.is_in(ids.iter().copied()))
        .order_by_asc(share::Column::TransactionId)
        .order_by_asc(share::Column::UserId)
        .all(conn)
        .await
}

async fn response(
    conn: &impl ConnectionTrait,
    model: transaction::Model,
) -> Result<Transaction, DbErr> {
    let mut responses = responses(conn, vec![model]).await?;
    Ok(responses.remove(0))
}

/// The responses of some transactions, in their order: two queries for all of them, one for the
/// shares and one for the people named.
async fn responses(
    conn: &impl ConnectionTrait,
    models: Vec<transaction::Model>,
) -> Result<Vec<Transaction>, DbErr> {
    let ids: Vec<i32> = models.iter().map(|m| m.id).collect();
    let mut shares: HashMap<i32, Vec<share::Model>> = HashMap::new();
    for share in shares_of(conn, &ids).await? {
        shares.entry(share.transaction_id).or_default().push(share);
    }
    let people = People::load(
        conn,
        models
            .iter()
            .flat_map(|m| [m.payer_id, m.created_by])
            .chain(shares.values().flatten().map(|s| s.user_id)),
    )
    .await?;
    Ok(models
        .into_iter()
        .map(|m| Transaction {
            shares: shares
                .remove(&m.id)
                .unwrap_or_default()
                .into_iter()
                .map(|s| Share {
                    user: people.get(s.user_id),
                    value: s.value,
                    amount: s.amount,
                })
                .collect(),
            payer: people.get(m.payer_id),
            created_by: people.get(m.created_by),
            id: m.id,
            category_id: m.category_id,
            kind: m.kind,
            amount: m.amount,
            date: m.date,
            note: m.note,
            split_method: m.split_method,
            created_at: m.created_at,
            updated_at: m.updated_at,
        })
        .collect())
}

/// The list query without its page: the group, filters and order.
fn filtered(group_id: i32, query: &TransactionQuery) -> Select<transaction::Entity> {
    use transaction::Column;

    let mut select = transaction::Entity::find().filter(Column::GroupId.eq(group_id));
    if let Some(from) = query.from {
        select = select.filter(Column::Date.gte(from));
    }
    if let Some(to) = query.to {
        select = select.filter(Column::Date.lte(to));
    }
    if let Some(kind) = query.kind {
        select = select.filter(Column::Kind.eq(kind));
    }
    if let Some(category_id) = query.category_id {
        select = select.filter(Column::CategoryId.eq(category_id));
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        // `%` and `_` in the search text are literal characters, not wildcards.
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        select =
            select.filter(Column::Note.like(LikeExpr::new(format!("%{escaped}%")).escape('\\')));
    }
    let (column, ascending) = match query.sort {
        TransactionSort::DateAsc => (Column::Date, true),
        TransactionSort::DateDesc => (Column::Date, false),
        TransactionSort::AmountAsc => (Column::Amount, true),
        TransactionSort::AmountDesc => (Column::Amount, false),
    };
    if ascending {
        select.order_by_asc(column).order_by_asc(Column::Id)
    } else {
        select.order_by_desc(column).order_by_desc(Column::Id)
    }
}
