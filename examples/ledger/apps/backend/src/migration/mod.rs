//! The database schema, as sea-orm-migration migrations applied at startup. sea-orm-migration
//! records what it applied in `seaql_migrations`, and runs only what a database lacks.
//!
//! A change to the schema is a new migration, added to [`Migrator::migrations`]: never an edit
//! to one a database may already have applied.

mod m20261206_000001_create_tables;

use hornero::prelude::*;
use hornero_sea_orm::Db;
use sea_orm::DatabaseConnection;
use sea_orm_migration::prelude::*;

/// The migrations, oldest first.
pub struct Migrator;

impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(m20261206_000001_create_tables::Migration)]
    }
}

/// Applies the migrations before anything uses the database: `on_module_init` hooks finish
/// before the server takes requests.
#[derive(Injectable)]
#[inject(hooks)]
pub struct Migrations {
    db: Arc<Db>,
}

impl Lifecycle for Migrations {
    async fn on_module_init(&self) -> Result<(), BoxError> {
        let conn = self.db.conn();
        refuse_older_versions(conn).await?;
        Migrator::up(conn, None).await?;
        Ok(())
    }
}

#[module(providers = [Migrations])]
pub struct MigrationModule;

/// The ledger had tables before it had migrations: the single-user version, and the first
/// group version, which created its tables itself. Migrations cannot change what they did not
/// create, so the boot stops with instructions rather than failing at the first request.
async fn refuse_older_versions(conn: &DatabaseConnection) -> Result<(), BoxError> {
    let manager = SchemaManager::new(conn);
    let migrated = manager
        .has_table(Migrator::migration_table_name().to_string())
        .await?;
    // Every version of the ledger had these two.
    let ledger =
        manager.has_table("categories").await? || manager.has_table("transactions").await?;
    if ledger && !migrated {
        return Err(
            "ledger.db was created by an older version of the example, which this one \
                    cannot upgrade: delete it and start again"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectOptions, Database};

    use super::*;

    #[tokio::test]
    async fn the_migrations_go_down_and_up_again() {
        let mut options = ConnectOptions::new("sqlite::memory:");
        // Every connection to an in-memory database is a database of its own.
        options.max_connections(1);
        let db = Database::connect(options).await.unwrap();
        let tables = [
            "users",
            "groups",
            "group_members",
            "transactions",
            "settlement_transfers",
        ];

        Migrator::up(&db, None).await.unwrap();
        let manager = SchemaManager::new(&db);
        for table in tables {
            assert!(manager.has_table(table).await.unwrap(), "{table}");
        }
        Migrator::down(&db, None).await.unwrap();
        for table in tables {
            assert!(!manager.has_table(table).await.unwrap(), "{table}");
        }
        Migrator::up(&db, None).await.unwrap();
        assert_eq!(
            Migrator::get_applied_migrations(&db).await.unwrap().len(),
            1
        );
    }
}
