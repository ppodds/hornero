use chrono::Utc;
use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, TransactionTrait,
};
use tower_sessions::Session;

use super::dto::{Login, Register, User, normalize};
use super::error::AuthError;
use super::password::Passwords;
use super::session::Sessions;
use crate::entity::user;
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
    sessions: Arc<Sessions>,
}

impl AuthService {
    /// Creates the account and its personal group in one database transaction, so a failure
    /// leaves no account without its group, and logs in.
    pub async fn register(&self, input: Register, session: &Session) -> Result<User, AuthError> {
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
        txn.commit().await?;
        self.sessions.start(session, user.id).await?;
        Ok(user.into())
    }

    /// A new session on every login, so a session id planted before it is worth nothing after.
    /// Clears expired sessions on the way.
    pub async fn login(&self, input: Login, session: &Session) -> Result<User, AuthError> {
        let found = user::Entity::find()
            .filter(user::Column::Username.eq(normalize(&input.username)))
            .one(self.db.conn())
            .await?;
        let hash = found.as_ref().map(|user| user.password_hash.clone());
        let (true, Some(user)) = (self.passwords.verify(input.password, hash).await?, found) else {
            return Err(AuthError::InvalidCredentials);
        };

        self.sessions.delete_expired().await?;
        self.sessions.start(session, user.id).await?;
        Ok(user.into())
    }

    /// Ends the session, if there is one.
    pub async fn logout(&self, session: &Session) -> Result<(), AuthError> {
        Ok(Sessions::end(session).await?)
    }

    /// The user of the request's session, if it has an unexpired one.
    pub async fn authenticate(&self, session: &Session) -> Result<Option<User>, AuthError> {
        let Some(id) = Sessions::user_id(session).await? else {
            return Ok(None);
        };
        let user = user::Entity::find_by_id(id).one(self.db.conn()).await?;
        Ok(user.map(User::from))
    }
}
