use chrono::{Duration, Utc};
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    TransactionTrait,
};

use super::AuthConfig;
use super::dto::{Login, Register, User, normalize};
use super::error::AuthError;
use super::password::Passwords;
use crate::entity::{session, user};
use crate::group::service::GroupService;

/// The group every account starts with (decision D1): personal bookkeeping is a group of one.
pub const PERSONAL_GROUP: &str = "我的帳本";

/// Accounts and sessions. Depends on the group module for D1, which is why auth imports groups
/// and not the other way around.
#[derive(Injectable)]
pub struct AuthService {
    db: Arc<Db>,
    passwords: Arc<Passwords>,
    groups: Arc<GroupService>,
    config: Arc<AuthConfig>,
}

impl AuthService {
    /// Creates the account and its personal group, and logs in: one database transaction, so a
    /// failure leaves no account without its group. Returns the session token.
    pub async fn register(&self, input: Register) -> Result<(User, String), AuthError> {
        let username = normalize(&input.username);
        let password_hash = self.passwords.hash(input.password).await?;

        let txn = self.db.begin().await?;
        let user = user::ActiveModel {
            id: ActiveValue::NotSet,
            username: ActiveValue::Set(username.clone()),
            display_name: ActiveValue::Set(input.display_name.trim().to_owned()),
            password_hash: ActiveValue::Set(password_hash),
            created_at: ActiveValue::Set(Utc::now()),
        }
        .insert(&txn)
        .await
        .map_err(|err| AuthError::from_insert(err, &username))?;
        self.groups.create_in(&txn, user.id, PERSONAL_GROUP).await?;
        let token = self.start_session(&txn, user.id).await?;
        txn.commit().await?;
        Ok((user.into(), token))
    }

    /// A new session on every login, so a token planted before it is worth nothing after.
    /// Clears the user's expired sessions on the way.
    pub async fn login(&self, input: Login) -> Result<(User, String), AuthError> {
        let found = user::Entity::find()
            .filter(user::Column::Username.eq(normalize(&input.username)))
            .one(self.db.conn())
            .await?;
        let hash = found.as_ref().map(|user| user.password_hash.clone());
        let (true, Some(user)) = (self.passwords.verify(input.password, hash).await?, found) else {
            return Err(AuthError::InvalidCredentials);
        };

        session::Entity::delete_many()
            .filter(session::Column::UserId.eq(user.id))
            .filter(session::Column::ExpiresAt.lte(Utc::now()))
            .exec(self.db.conn())
            .await?;
        let token = self.start_session(self.db.conn(), user.id).await?;
        Ok((user.into(), token))
    }

    pub async fn logout(&self, token: &str) -> Result<(), DbErr> {
        session::Entity::delete_many()
            .filter(session::Column::TokenHash.eq(crate::secret::digest(token)))
            .exec(self.db.conn())
            .await?;
        Ok(())
    }

    /// The user of an unexpired session.
    pub async fn authenticate(&self, token: &str) -> Result<Option<User>, DbErr> {
        let found = session::Entity::find()
            .filter(session::Column::TokenHash.eq(crate::secret::digest(token)))
            .filter(session::Column::ExpiresAt.gt(Utc::now()))
            .find_also_related(user::Entity)
            .one(self.db.conn())
            .await?;
        Ok(found.and_then(|(_, user)| user).map(User::from))
    }

    /// The `Set-Cookie` value for a new session.
    pub fn cookie(&self, token: &str) -> String {
        super::cookie::set(token, self.max_age(), self.config.cookie_secure)
    }

    /// The `Set-Cookie` value that ends a session.
    pub fn clear_cookie(&self) -> String {
        super::cookie::clear(self.config.cookie_secure)
    }

    fn max_age(&self) -> u64 {
        u64::from(self.config.session_days) * 24 * 60 * 60
    }

    async fn start_session(
        &self,
        conn: &impl ConnectionTrait,
        user_id: i32,
    ) -> Result<String, DbErr> {
        let token = crate::secret::token(32);
        let now = Utc::now();
        session::ActiveModel {
            id: ActiveValue::NotSet,
            user_id: ActiveValue::Set(user_id),
            token_hash: ActiveValue::Set(crate::secret::digest(&token)),
            created_at: ActiveValue::Set(now),
            expires_at: ActiveValue::Set(now + Duration::days(i64::from(self.config.session_days))),
        }
        .insert(conn)
        .await?;
        Ok(token)
    }
}
