use hornero::prelude::*;
use hornero_validation::Valid;

use super::dto::{
    CategoryReportQuery, CategoryTotal, MonthTotal, MonthlyQuery, ReportRange, Summary,
};
use super::service::ReportService;
use crate::access::{GroupGuard, GroupMember};

/// `/groups/{group_id}/reports`: read-only resources computed from the group's transactions.
#[controller("/groups/{group_id}/reports")]
#[guards(GroupGuard)]
#[api_tags("Reports")]
pub struct ReportController {
    reports: Arc<ReportService>,
}

#[routes]
impl ReportController {
    /// Income, expense and balance of a period.
    #[get("/summary")]
    async fn summary(
        &self,
        me: GroupMember,
        Valid(Query(range)): Valid<Query<ReportRange>>,
    ) -> Result<Json<Summary>, HttpError> {
        Ok(Json(
            self.reports
                .summary(me.group_id, range.from, range.to)
                .await?,
        ))
    }

    /// What each category adds up to in a period.
    ///
    /// Largest first. Categories without transactions in the period are left out; `share` is
    /// relative to the other categories of the same kind.
    #[get("/by-category")]
    async fn by_category(
        &self,
        me: GroupMember,
        Valid(Query(query)): Valid<Query<CategoryReportQuery>>,
    ) -> Result<Json<Vec<CategoryTotal>>, HttpError> {
        let totals = self
            .reports
            .by_category(me.group_id, query.from, query.to, query.kind)
            .await?;
        Ok(Json(totals))
    }

    /// Income and expense of every month in a range.
    ///
    /// One entry per month, oldest first, including the months without transactions.
    #[get("/monthly")]
    async fn monthly(
        &self,
        me: GroupMember,
        Valid(Query(query)): Valid<Query<MonthlyQuery>>,
    ) -> Result<Json<Vec<MonthTotal>>, HttpError> {
        Ok(Json(
            self.reports
                .monthly(me.group_id, query.from, query.to)
                .await?,
        ))
    }
}
