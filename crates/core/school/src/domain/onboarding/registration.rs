use super::*;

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
