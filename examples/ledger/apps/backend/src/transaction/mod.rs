//! The transaction feature module: `/groups/{group_id}/transactions`, with who paid and how
//! each one is split.

pub mod controller;
pub mod dto;
pub mod error;
pub mod service;
pub mod split;

use hornero::prelude::*;

use self::controller::TransactionController;
use self::error::TransactionError;
use self::service::TransactionService;
use crate::access::AccessModule;
use crate::balance::BalanceModule;
use crate::category::CategoryModule;

#[module(
    imports = [AccessModule, CategoryModule, BalanceModule],
    controllers = [TransactionController],
    providers = [TransactionService, AppFilter<StatusFilter<TransactionError>>],
)]
pub struct TransactionModule;
