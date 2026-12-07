//! The tables of the group ledger, with their foreign keys and indexes.
//!
//! They come from the entities, as they were when this migration was written. A later change to
//! an entity needs a migration of its own, written with `sea_query`: this one has already run on
//! existing databases.

use sea_orm::{EntityTrait, Schema};
use sea_orm_migration::prelude::*;

use crate::entity::{
    category, group, invite, member, settlement, share, transaction, transfer, user,
};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Referenced tables before the tables that reference them.
        create(manager, user::Entity).await?;
        create(manager, group::Entity).await?;
        create(manager, member::Entity).await?;
        create(manager, invite::Entity).await?;
        create(manager, category::Entity).await?;
        create(manager, transaction::Entity).await?;
        create(manager, share::Entity).await?;
        create(manager, settlement::Entity).await?;
        create(manager, transfer::Entity).await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        drop(manager, transfer::Entity).await?;
        drop(manager, settlement::Entity).await?;
        drop(manager, share::Entity).await?;
        drop(manager, transaction::Entity).await?;
        drop(manager, category::Entity).await?;
        drop(manager, invite::Entity).await?;
        drop(manager, member::Entity).await?;
        drop(manager, group::Entity).await?;
        drop(manager, user::Entity).await
    }
}

/// Creates the table of `entity`, and its indexes.
async fn create<E: EntityTrait>(manager: &SchemaManager<'_>, entity: E) -> Result<(), DbErr> {
    let schema = Schema::new(manager.get_database_backend());
    manager
        .create_table(schema.create_table_from_entity(entity))
        .await?;
    for index in schema.create_index_from_entity(entity) {
        manager.create_index(index).await?;
    }
    Ok(())
}

async fn drop<E: EntityTrait>(manager: &SchemaManager<'_>, entity: E) -> Result<(), DbErr> {
    manager
        .drop_table(Table::drop().table(entity).to_owned())
        .await
}
