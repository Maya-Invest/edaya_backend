use crate::domain::{
    AcademicYear, ActorId, Error, Instant, Result, SchoolId, SubjectId, academics::catalog::Period,
};
use chrono::{Days, Duration, NaiveDate};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, PartialOrd, Ord, PartialEq, Eq, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Expiry {
    Week,
    Month,
    Period,
    Year,
    None,
}
pub type Expiries = BTreeMap<Expiry, Option<i64>>;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Issue {
    pub request_id: String,
    pub identifier_id: String,
    pub expiry: Expiry,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub teacher_id: ActorId,
    pub account_id: SubjectId,
    pub school_id: SchoolId,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub target: Target,
    pub expiries: Expiries,
    pub issue: Option<Issue>,
}

fn exclusive_end(last: NaiveDate, tz: Tz) -> Result<i64> {
    // The final school day is inclusive. Local midnight can be skipped or repeated.
    let utc_midnight = last.and_hms_opt(0, 0, 0).ok_or(Error::Storage)?.and_utc();
    let mut low = utc_midnight
        .checked_sub_days(Days::new(1))
        .ok_or(Error::Storage)?
        .timestamp_millis();
    let mut high = utc_midnight
        .checked_add_days(Days::new(3))
        .ok_or(Error::Storage)?
        .timestamp_millis();
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        let at = Instant::from_timestamp_millis(middle).ok_or(Error::Storage)?;
        if at.with_timezone(&tz).date_naive() <= last {
            low = middle
        } else {
            high = middle
        }
    }
    Ok(high)
}
pub fn expiries(
    now: Instant,
    zone: &str,
    years: &[AcademicYear],
    periods: &[Period],
) -> Result<Expiries> {
    let zone = zone.parse::<Tz>().map_err(|_| Error::Storage)?;
    let day = now.with_timezone(&zone).date_naive();
    let current =
        |start: Instant, end: Instant| start.date_naive() <= day && day <= end.date_naive();
    let mut output = BTreeMap::from([
        (
            Expiry::Week,
            Some((now + Duration::days(7)).timestamp_millis()),
        ),
        (
            Expiry::Month,
            Some((now + Duration::days(30)).timestamp_millis()),
        ),
        (Expiry::None, None),
    ]);
    let mut current_years = years
        .iter()
        .filter(|y| y.status == "published" && current(y.start_date, y.end_date));
    if let Some(year) = current_years.next()
        && current_years.next().is_none()
    {
        output.insert(
            Expiry::Year,
            Some(exclusive_end(year.end_date.date_naive(), zone)?),
        );
        let mut matching = periods.iter().filter(|p| {
            p.is_published && p.academic_year_id == year.id && current(p.start_date, p.end_date)
        });
        if let Some(period) = matching.next()
            && matching.next().is_none()
        {
            output.insert(
                Expiry::Period,
                Some(exclusive_end(period.end_date.date_naive(), zone)?),
            );
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_expiration_uses_the_whole_school_day() {
        let zone = chrono_tz::America::Toronto;
        for (day, end) in [
            ("2026-03-08", "2026-03-09T04:00:00Z"),
            ("2026-11-01", "2026-11-02T05:00:00Z"),
        ] {
            assert_eq!(
                exclusive_end(day.parse().unwrap(), zone).unwrap(),
                end.parse::<Instant>().unwrap().timestamp_millis()
            );
        }
    }
}
