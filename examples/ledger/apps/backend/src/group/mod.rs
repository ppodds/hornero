//! The group feature module: `/groups`, their members and invites, and `/invites/{code}`.

pub mod controller;
pub mod dto;
pub mod error;
pub mod invite;
pub mod service;

use hornero::prelude::*;

use self::controller::{GroupController, InvitationController, InviteController, MemberController};
use self::invite::InviteService;
use self::service::GroupService;
use crate::access::AccessModule;
use crate::balance::BalanceModule;
use crate::category::CategoryModule;

#[module(
    imports = [AccessModule, CategoryModule, BalanceModule],
    controllers = [GroupController, MemberController, InviteController, InvitationController],
    providers = [GroupService, InviteService],
    exports = [GroupService],
)]
pub struct GroupModule;
