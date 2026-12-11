use hornero::prelude::*;
use sea_orm::{DbErr, SqlErr};

/// What can go wrong with categories. The service raises it without knowing about HTTP.
#[derive(Debug, thiserror::Error, ErrorStatus)]
pub enum CategoryError {
    #[error("category {0} not found")]
    #[status(404, description = "No such category in the group")]
    NotFound(i32),
    /// Another category of the same kind has this name.
    #[error("a category of this kind is already named \"{0}\"")]
    #[status(409, description = "A category of this kind already has this name")]
    Duplicate(String),
    /// Transactions are still filed under it.
    #[error("category {0} still has transactions; move or delete them first")]
    #[status(409, description = "Transactions are still filed under the category")]
    InUse(i32),
    /// Storage failures stay opaque 500s, logged with their cause.
    #[error("category storage failed")]
    #[status(500)]
    Storage(#[from] DbErr),
}

impl CategoryError {
    /// A failed insert or update: the database enforces the unique name, so the service needs no
    /// racy "check, then write".
    pub(crate) fn from_write(err: DbErr, name: &str) -> Self {
        match err.sql_err() {
            Some(SqlErr::UniqueConstraintViolation(_)) => CategoryError::Duplicate(name.to_owned()),
            _ => CategoryError::Storage(err),
        }
    }

    /// A failed delete: the foreign key refuses to orphan transactions.
    pub(crate) fn from_delete(err: DbErr, id: i32) -> Self {
        match err.sql_err() {
            Some(SqlErr::ForeignKeyConstraintViolation(_)) => CategoryError::InUse(id),
            _ => CategoryError::Storage(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};

    use super::*;

    /// A database with the same kind of constraints as the real schema: a unique name and a foreign key
    /// that refuses to orphan rows.
    async fn database() -> DatabaseConnection {
        let db = Database::connect(
            ConnectOptions::new("sqlite::memory:")
                .max_connections(1)
                .to_owned(),
        )
        .await
        .unwrap();
        db.execute_unprepared(
            "CREATE TABLE categories (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE transactions (
                 id INTEGER PRIMARY KEY,
                 category_id INTEGER NOT NULL REFERENCES categories (id) ON DELETE NO ACTION
             );
             INSERT INTO categories VALUES (1, 'Food'), (2, 'Fun');
             INSERT INTO transactions VALUES (1, 1);",
        )
        .await
        .unwrap();
        db
    }

    async fn failure(db: &DatabaseConnection, sql: &str) -> DbErr {
        db.execute_unprepared(sql).await.unwrap_err()
    }

    #[tokio::test]
    async fn a_taken_name_is_a_duplicate() {
        let db = database().await;
        let err = failure(&db, "UPDATE categories SET name = 'Food' WHERE id = 2").await;
        assert!(matches!(
            CategoryError::from_write(err, "Food"),
            CategoryError::Duplicate(name) if name == "Food"
        ));
    }

    #[tokio::test]
    async fn a_category_with_transactions_is_in_use() {
        let db = database().await;
        let err = failure(&db, "DELETE FROM categories WHERE id = 1").await;
        assert!(matches!(
            CategoryError::from_delete(err, 1),
            CategoryError::InUse(1)
        ));
    }

    #[tokio::test]
    async fn other_failures_stay_storage_errors() {
        let db = database().await;
        // A foreign key failure on write is not a duplicate name, nor a unique one on delete.
        let orphan = failure(&db, "INSERT INTO transactions VALUES (2, 99)").await;
        assert!(matches!(
            CategoryError::from_write(orphan, "Food"),
            CategoryError::Storage(_)
        ));
        let duplicate = failure(&db, "INSERT INTO categories VALUES (3, 'Fun')").await;
        assert!(matches!(
            CategoryError::from_delete(duplicate, 3),
            CategoryError::Storage(_)
        ));
        let missing_table = failure(&db, "DELETE FROM nowhere").await;
        assert!(matches!(
            CategoryError::from_delete(missing_table, 3),
            CategoryError::Storage(_)
        ));
    }
}
