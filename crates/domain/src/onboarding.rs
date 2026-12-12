use super::{catalog::*, *};
use chrono::NaiveDate;
use std::collections::{HashMap, HashSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub mod curriculum;
pub fn ci(country: &str) -> bool {
    let normalized = country
        .trim()
        .to_lowercase()
        .nfd()
        .filter(|v| !is_combining_mark(*v))
        .collect::<String>()
        .replace('’', "'");
    matches!(
        normalized.as_str(),
        "ci" | "civ" | "cote d'ivoire" | "ivory coast" | "republique de cote d'ivoire"
    )
}
pub fn conflict(code: &'static str) -> Error {
    Error::Conflict(code, code.replace('_', " ").to_lowercase())
}
pub fn replay_conflict() -> Error {
    Error::Conflict(
        "COMMAND_REPLAY_CONFLICT",
        "Request identity was already used with different input".into(),
    )
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub id: Option<SchoolId>,
    pub owner_staff_id: Option<ActorId>,
    pub creation_invitation_id: Option<String>,
    pub owner_identifier: Option<String>,
    pub owner_first_name: Option<String>,
    pub owner_last_name: Option<String>,
    pub owner_email: Option<String>,
    pub name: String,
    pub short_name: Option<String>,
    pub time_zone: String,
    pub finance_currency: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PeriodDraft {
    pub label: String,
    pub start: String,
    pub end: String,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDraft {
    pub academic_year_label: String,
    pub academic_year_start: String,
    pub academic_year_end: String,
    pub period_type: String,
    pub periods: Vec<PeriodDraft>,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Invite {
    pub identifier: Option<String>,
    pub email: String,
    pub role: String,
}
#[derive(Deserialize, Serialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub permissions: Vec<String>,
    pub grants: Vec<Grant>,
}
pub type Roles = HashMap<String, Preset>;
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct StaffSummary {
    pub invited_count: usize,
    pub permission_assignments_ensured: usize,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Phase {
    pub phase: String,
    pub ms: i64,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Provisioned {
    pub school_id: SchoolId,
    pub year_id: YearId,
    pub period_id: String,
    pub structure: Option<curriculum::Counts>,
    pub staff: StaffSummary,
    pub status: Onboarding,
    pub phases: Vec<Phase>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replayed: Option<bool>,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Draft {
    pub request: String,
    pub calendar: CalendarDraft,
    pub levels: curriculum::Selection,
    pub invites: Vec<Invite>,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Command {
    pub registration: Registration,
    pub draft: Option<Draft>,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Admission {
    pub id: String,
    pub school: SchoolId,
    pub actor: ActorId,
    pub subject: SubjectId,
    pub email: Option<String>,
    pub invitation: Option<String>,
    pub digest: String,
    pub existing: bool,
}
#[derive(Deserialize, Serialize)]
pub struct Created {
    pub school: School,
    pub result: Option<Provisioned>,
}

fn clean(s: &mut String) -> Result<()> {
    *s = s.trim().to_owned();
    if s.is_empty() {
        return Err(Error::Invalid("Missing school field"));
    }
    Ok(())
}
impl Command {
    pub fn normalize(&mut self) -> Result<()> {
        let r = &mut self.registration;
        clean(&mut r.name)?;
        clean(&mut r.time_zone)?;
        for text in [
            &mut r.creation_invitation_id,
            &mut r.owner_first_name,
            &mut r.owner_last_name,
            &mut r.city,
            &mut r.country,
        ]
        .into_iter()
        .flatten()
        {
            clean(text)?
        }
        if r.id.as_ref().is_some_and(|s| s.as_str().len() > 256)
            || r.creation_invitation_id
                .as_ref()
                .is_some_and(|s| s.len() > 200)
        {
            return Err(Error::Invalid("Invalid registration id"));
        }
        if let Some(c) = &mut r.finance_currency {
            *c = c.trim().to_ascii_uppercase();
            if c.len() != 3 || !c.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(Error::Invalid("Invalid currency"));
            }
        }
        if let Some(d) = &mut self.draft {
            if r.city.is_none() || r.country.is_none() {
                return Err(Error::Invalid("Missing city or country"));
            }
            clean(&mut d.calendar.academic_year_label)?;
            if !matches!(d.calendar.period_type.as_str(), "semester" | "trimester")
                || d.calendar.periods.is_empty()
            {
                return Err(Error::Invalid("Academic periods are required"));
            }
            for p in &mut d.calendar.periods {
                clean(&mut p.label)?;
                clean(&mut p.start)?;
                clean(&mut p.end)?
            }
            for i in &mut d.invites {
                i.email = i.email.trim().to_lowercase()
            }
        }
        Ok(())
    }
}
impl Registration {
    pub fn school(&self, plan: &Admission, now: Instant) -> Result<School> {
        if self.time_zone.parse::<chrono_tz::Tz>().is_err() {
            return Err(Error::Invalid("Invalid time zone"));
        }
        Ok(School {
            id: plan.school.clone(),
            name: self.name.clone(),
            short_name: Some(academic::short_name(
                &self.name,
                self.short_name.as_deref(),
            )?),
            time_zone: self.time_zone.clone(),
            finance_currency: self.finance_currency.clone(),
            owner_subject_id: Some(plan.subject.clone()),
            pending_owner_staff_id: None,
            country: self.country.clone(),
            city: self.city.clone(),
            postal_address: None,
            phone: None,
            email: None,
            school_code: None,
            issuing_name: None,
            logo_attachment_id: None,
            crest_attachment_id: None,
            stamp_attachment_id: None,
            signature_attachment_id: None,
            enforce_schedule_conflicts: false,
            timetable_enforce_workload_fulfillment: true,
            timetable_exclude_break_slots: true,
            timetable_min_day_gap_same_subject: 1,
            timetable_preferred_period_definition_ids: vec![],
            timetable_allow_unassigned_teacher_placements: false,
            timetable_use_homeroom_teacher_fallback: false,
            timetable_generation_mode: "weekly".into(),
            timetable_min_period_span: 1,
            timetable_max_period_span: 1,
            issuance_asset_version: 0,
            public_branding_purposes: vec![],
            created_at: now,
        })
    }
    pub fn owner(&self, plan: &Admission, now: Instant) -> Result<StaffMember> {
        let (first, last, email) = match (&self.owner_first_name, &self.owner_last_name) {
            (Some(first), Some(last)) => (first.clone(), last.clone(), self.owner_email.clone()),
            _ => ("Owner".into(), "Account".into(), plan.email.clone()),
        };
        let mut staff = member(
            plan.actor.clone(),
            plan.school.clone(),
            first,
            last,
            email,
            self.owner_identifier.clone(),
            now,
        )?;
        staff.subject_id = Some(plan.subject.clone());
        Ok(staff)
    }
}
fn member(
    id: ActorId,
    school_id: SchoolId,
    first_name: String,
    last_name: String,
    email: Option<String>,
    identifier: Option<String>,
    created_at: Instant,
) -> Result<StaffMember> {
    StaffMember {
        id,
        school_id,
        first_name,
        last_name,
        identifier: people::identifier(identifier)?,
        email,
        subject_id: None,
        phone: None,
        notification_email: None,
        notification_phone: None,
        name: None,
        short_name: None,
        photo_url: None,
        account_kind: "human".into(),
        service_id: None,
        created_by_subject_id: None,
        service_elevated: false,
        is_active: true,
        onboarding_wizard_completed_at: None,
        onboarding_max_reached_step: None,
        profile_role: None,
        created_at,
    }
    .validated()
}
pub fn check_invites(rows: &mut [Invite], roles: &Roles, owner: Option<&str>) -> Result<()> {
    let mut emails = HashSet::new();
    for row in rows {
        row.email = row.email.trim().to_lowercase();
        if !roles.contains_key(&row.role) {
            return Err(conflict("STAFF_INVITE_INVALID_ROLE"));
        }
        if !row.email.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty()
                && !domain.contains('@')
                && domain
                    .split_once('.')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        }) || row.email.contains(char::is_whitespace)
        {
            return Err(conflict("STAFF_INVITE_INVALID_EMAIL"));
        }
        if !emails.insert(row.email.clone()) {
            return Err(conflict("STAFF_INVITE_DUPLICATE_EMAIL"));
        }
        if owner.is_some_and(|e| e.trim().eq_ignore_ascii_case(&row.email)) {
            return Err(conflict("STAFF_INVITE_OWNER_EMAIL"));
        }
    }
    Ok(())
}
impl Invite {
    pub fn member(&self, id: ActorId, school: SchoolId, now: Instant) -> Result<StaffMember> {
        let mut words = self
            .email
            .split('@')
            .next()
            .unwrap_or_default()
            .split(['.', '_', '+', '-'])
            .filter(|s| !s.is_empty());
        let cap = |s: &str| {
            let mut c = s.chars();
            c.next().map_or("-".into(), |first| {
                format!("{}{}", first.to_uppercase(), c.as_str())
            })
        };
        let first = cap(words.next().unwrap_or("Invité"));
        let last = cap(&words.collect::<Vec<_>>().join(" "));
        let mut row = member(
            id,
            school,
            first,
            last,
            Some(self.email.clone()),
            self.identifier.clone(),
            now,
        )?;
        row.profile_role = Some(self.role.clone());
        Ok(row)
    }
}
fn day(value: &str) -> Result<Instant> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == value.trim())
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc())
        .ok_or_else(|| conflict("INVALID_ACADEMIC_DATE"))
}
impl CalendarDraft {
    pub fn build(
        &self,
        school: &SchoolId,
        now: Instant,
        id: impl Fn() -> String,
    ) -> Result<(AcademicYear, Vec<Period>)> {
        let start_date = day(&self.academic_year_start)?;
        let end_date = day(&self.academic_year_end)?;
        if end_date < start_date {
            return Err(conflict("INVALID_ACADEMIC_DATE"));
        }
        let year = AcademicYear {
            id: YearId::new(&id())?,
            school_id: school.clone(),
            name: self.academic_year_label.clone(),
            short_name: Some(academic::short_name(&self.academic_year_label, None)?),
            start_date,
            end_date,
            status: "published".into(),
            created_at: now,
        };
        let mut periods = Vec::new();
        let mut names = HashSet::new();
        for period in &self.periods {
            let start = day(&period.start)?;
            let end = day(&period.end)?;
            if !names.insert(&period.label) {
                return Err(conflict("ACADEMIC_CALENDAR_INVALID"));
            }
            if start < start_date || end > end_date || end < start {
                return Err(conflict("ACADEMIC_PERIOD_OUTSIDE_YEAR"));
            }
            periods.push(Period {
                id: id(),
                academic_year_id: year.id.clone(),
                school_id: school.clone(),
                name: period.label.clone(),
                short_name: Some(academic::short_name(&period.label, None)?),
                period_type: Some(self.period_type.clone()),
                start_date: start,
                end_date: end,
                is_published: true,
                created_at: now,
            });
        }
        periods.sort_by_key(|p| p.start_date);
        if periods.is_empty() || periods.windows(2).any(|p| p[0].end_date >= p[1].start_date) {
            return Err(conflict("ACADEMIC_CALENDAR_INVALID"));
        }
        Ok((year, periods))
    }
}
