use super::*;

pub struct SchoolPage {
    pub rows: Vec<(Tenant, Effective, Option<Organization>)>,
    pub total: u64,
}

impl<R: Administration> Platform<'_, R> {
    pub fn lookup(&self, q: &DirectoryQuery) -> Result<(Vec<Tenant>, u64)> {
        self.access.require(&[
            "PLATFORM_SCHOOL_READ",
            "PLATFORM_OPERATIONS_READ",
            "PLATFORM_AUDIT_READ",
            "PLATFORM_NOTIFICATION_LOG_READ",
            "PLATFORM_SUPPORT_MANAGE",
            "S2S_CLIENT_READ",
            "S2S_CLIENT_MANAGE",
        ])?;
        self.repo.directory(q)
    }

    pub fn organizations(&self, q: &OrganizationQuery) -> Result<Vec<Organization>> {
        self.access.require(&["PLATFORM_ORGANIZATION_READ"])?;
        self.repo.organizations(q)
    }

    pub fn schools(&self, q: &DirectoryQuery, labels: bool) -> Result<SchoolPage> {
        self.access.require(&["PLATFORM_SCHOOL_READ"])?;
        if labels {
            self.access.require(&["PLATFORM_ORGANIZATION_READ"])?;
        }
        let (items, total) = self.repo.directory(q)?;
        let settings = self.repo.settings()?;
        let ids: Vec<_> = items
            .iter()
            .filter_map(|t| t.policy.organization_id.clone())
            .collect();
        let orgs = if labels && !ids.is_empty() {
            self.organizations(&OrganizationQuery {
                limit: ids.len() as u32,
                offset: 0,
                search: None,
                ids: Some(ids),
            })?
        } else {
            vec![]
        };
        let rows = items
            .into_iter()
            .map(|tenant| {
                let org = orgs
                    .iter()
                    .find(|o| Some(&o.id) == tenant.policy.organization_id.as_ref())
                    .cloned();
                let effective = tenant.effective(&settings);
                (tenant, effective, org)
            })
            .collect();
        Ok(SchoolPage { rows, total })
    }
}
