//! The settlement feature module: balances, the fewest-transfers plan, and settling up.

pub mod controller;
pub mod dto;
pub mod error;
pub mod plan;
pub mod service;

use hornero::prelude::*;

use self::controller::SettlementController;
use self::error::SettlementError;
use self::service::SettlementService;
use crate::access::AccessModule;
use crate::balance::BalanceModule;

#[module(
    imports = [AccessModule, BalanceModule],
    controllers = [SettlementController],
    providers = [SettlementService, AppFilter<StatusFilter<SettlementError>>],
)]
pub struct SettlementModule;
