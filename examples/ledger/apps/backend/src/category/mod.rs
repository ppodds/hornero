//! The category feature module: `/groups/{group_id}/categories`. Every group has its own.

pub mod controller;
pub mod dto;
pub mod error;
pub mod service;

use hornero::prelude::*;

use self::controller::CategoryController;
use self::error::CategoryError;
use self::service::CategoryService;
use crate::access::AccessModule;

#[module(
    imports = [AccessModule],
    controllers = [CategoryController],
    providers = [CategoryService, AppFilter<StatusFilter<CategoryError>>],
    exports = [CategoryService],
)]
pub struct CategoryModule;
