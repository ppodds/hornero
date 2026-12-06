//! The report feature module: `/groups/{group_id}/reports`, read-only aggregates of a group's
//! transactions.

pub mod controller;
pub mod dto;
pub mod month;
pub mod service;

use hornero::prelude::*;

use self::controller::ReportController;
use self::service::ReportService;
use crate::access::AccessModule;
use crate::category::CategoryModule;

#[module(
    imports = [AccessModule, CategoryModule],
    controllers = [ReportController],
    providers = [ReportService],
)]
pub struct ReportModule;
