use super::*;
use chrono::{Days, NaiveDate, NaiveTime};
use edaya_kernel::delivery::{self, inspection};

pub struct Attention {
    pub jobs: Option<u64>,
    pub support: Option<u64>,
    pub schools: Option<u64>,
}

pub struct Metrics {
    pub usage: Usage,
    pub from: Instant,
    pub cohort: Conversions,
}

pub struct Trend {
    pub from: Instant,
    pub daily: Vec<(NaiveDate, DeliveryCount)>,
}

fn first_day(now: Instant, days: u64) -> Result<Instant> {
    Ok(now
        .date_naive()
        .checked_sub_days(Days::new(days - 1))
        .ok_or(Error::Invalid("Invalid date"))?
        .and_time(NaiveTime::MIN)
        .and_utc())
}

impl<R: Administration> Platform<'_, R> {
    pub fn attention(&self) -> Result<Attention> {
        self.access.require(&[
            "PLATFORM_OPERATIONS_READ",
            "PLATFORM_SUPPORT_READ",
            "PLATFORM_SCHOOL_READ",
        ])?;
        Ok(Attention {
            jobs: self
                .access
                .has("PLATFORM_OPERATIONS_READ")
                .then(|| self.repo.jobs())
                .transpose()?,
            support: self
                .access
                .has("PLATFORM_SUPPORT_READ")
                .then(|| self.repo.support())
                .transpose()?,
            schools: self
                .access
                .has("PLATFORM_SCHOOL_READ")
                .then(|| self.repo.suspended())
                .transpose()?,
        })
    }

    pub fn metrics(&self, now: Instant) -> Result<Metrics> {
        self.access.require(&["PLATFORM_ANALYTICS_READ"])?;
        let from = first_day(now, 30)?;
        Ok(Metrics {
            usage: self.repo.usage(now.date_naive())?,
            from,
            cohort: self.repo.conversions(from, now)?,
        })
    }

    pub fn trend(&self, now: Instant, days: u64) -> Result<Trend> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        if !matches!(days, 7 | 30) {
            return Err(Error::Invalid("Invalid delivery window"));
        }
        let from = first_day(now, days)?;
        let mut counts = self
            .repo
            .deliveries(from, now)?
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        let mut daily = vec![];
        let mut total = 0;
        for i in 0..days {
            let date = from.date_naive() + Days::new(i);
            let count = counts.remove(&date).unwrap_or_default();
            total += count.total;
            daily.push((date, count))
        }
        self.repo.audit_inspection(self.me(), from, now, total)?;
        Ok(Trend { from, daily })
    }

    pub fn notification_list(&self, q: delivery::Filter, now: Instant) -> Result<delivery::Page> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        let page = inspection::list(self.repo, &q)?;
        self.repo.audit_delivery(
            self.me(),
            now,
            inspection::Audit::Page(&q),
            page.items.len(),
        )?;
        Ok(page)
    }

    pub fn notification_detail(
        &self,
        q: delivery::Lookup,
        now: Instant,
    ) -> Result<delivery::Inspection> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        let item = inspection::detail(self.repo, &q)?.inspect(false);
        self.repo
            .audit_delivery(self.me(), now, inspection::Audit::Detail(&item.delivery), 1)?;
        Ok(item)
    }

    pub fn operations(&self, q: JobsFilter) -> Result<Vec<Job>> {
        self.access.require(&["PLATFORM_OPERATIONS_READ"])?;
        q.validate()?;
        self.repo.diagnostics(&q)
    }

    pub fn activity(&self, q: AuditFilter) -> Result<Vec<Activity>> {
        self.access.require(&["PLATFORM_AUDIT_READ"])?;
        q.validate()?;
        self.repo.activity(&q)
    }
}
