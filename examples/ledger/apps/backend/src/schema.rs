//! The database schema, created at startup. Real applications would run `sea-orm-migration`
//! here instead; the example creates missing tables, and refuses to start on a database an
//! older version of it created, whose tables it cannot change.

use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::{ConnectionTrait, DbErr, EntityTrait, Schema as SeaSchema, Statement};

use crate::entity::{
    category, group, invite, member, session, settlement, share, transaction, transfer, user,
};

/// Stored in SQLite's `user_version`. Version 1, the single-user ledger, never set it, so it
/// reads as 0.
pub const SCHEMA_VERSION: i32 = 2;

/// Checks and creates the schema before anything uses it: `on_module_init` hooks finish before
/// the server takes requests.
#[derive(Injectable)]
#[inject(hooks)]
pub struct Schema {
    db: Arc<Db>,
}

impl Lifecycle for Schema {
    async fn on_module_init(&self) -> Result<(), BoxError> {
        let conn = self.db.conn();
        let version = user_version(conn).await?;
        if version != SCHEMA_VERSION && has_ledger_tables(conn).await? {
            return Err(format!(
                "ledger.db was created by an older version of the example (schema {version}, \
                 this one needs {SCHEMA_VERSION}): delete it and start again"
            )
            .into());
        }

        create(conn, user::Entity).await?;
        create(conn, session::Entity).await?;
        create(conn, group::Entity).await?;
        create(conn, member::Entity).await?;
        create(conn, invite::Entity).await?;
        create(conn, category::Entity).await?;
        create(conn, transaction::Entity).await?;
        create(conn, share::Entity).await?;
        create(conn, settlement::Entity).await?;
        create(conn, transfer::Entity).await?;
        // Set once the tables exist: a start that fails halfway is completed by the next one.
        conn.execute_unprepared(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
            .await?;
        Ok(())
    }
}

#[module(providers = [Schema])]
pub struct SchemaModule;

async fn user_version(conn: &impl ConnectionTrait) -> Result<i32, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_string(
            conn.get_database_backend(),
            "PRAGMA user_version",
        ))
        .await?;
    row.map_or(Ok(0), |row| row.try_get_by_index(0))
}

/// Whether the tables every version of the ledger has are there.
async fn has_ledger_tables(conn: &impl ConnectionTrait) -> Result<bool, DbErr> {
    let row = conn
        .query_one_raw(Statement::from_string(
            conn.get_database_backend(),
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'table' AND name IN ('categories', 'transactions')",
        ))
        .await?;
    let count: i64 = row.map_or(Ok(0), |row| row.try_get_by_index(0))?;
    Ok(count > 0)
}

/// Creates the table of `entity`, with its foreign keys and indexes, unless it exists.
async fn create<E: EntityTrait>(conn: &impl ConnectionTrait, entity: E) -> Result<(), DbErr> {
    let schema = SeaSchema::new(conn.get_database_backend());
    conn.execute(schema.create_table_from_entity(entity).if_not_exists())
        .await?;
    for mut index in schema.create_index_from_entity(entity) {
        conn.execute(index.if_not_exists()).await?;
    }
    Ok(())
}
