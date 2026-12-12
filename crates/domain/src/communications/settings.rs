use super::*;
use chrono::{Datelike, TimeZone};
use chrono_tz::Tz;
use wording::CATALOG;
type Events = BTreeMap<String, Channels>;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    Fr,
    En,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Sms,
    Whatsapp,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Switches {
    pub enable_email: bool,
    pub enable_push: bool,
    pub enable_sms: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub school_id: SchoolId,
    pub default_locale: Locale,
    pub invitation_sms_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_policy: Option<PhonePolicy>,
    pub account_invitation: BTreeMap<String, String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
    #[serde(flatten)]
    pub switches: BTreeMap<String, Switches>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Channels {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Methods {
    pub allowed: Vec<Method>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub default: Option<Method>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhonePolicy {
    pub business: Methods,
    pub invitation: Methods,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configure {
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_locale: Option<Locale>,
    #[serde(default)]
    pub events: Events,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_policy: Option<PhonePolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation_sms_enabled: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub expected_updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewInput {
    pub event: String,
    pub channel: String,
    pub locale: Locale,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    pub title: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub event: String,
    pub channel: String,
    pub locale: Locale,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Content>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeliveryMethods {
    #[serde(skip)]
    pub email: bool,
    pub business: Vec<Method>,
    pub invitation: Vec<Method>,
}
impl DeliveryMethods {
    pub fn business_policy(&self, settings: &Settings) -> Methods {
        let mut policy = settings
            .phone_policy
            .as_ref()
            .map(|p| p.business.clone())
            .unwrap_or(Methods {
                allowed: vec![Method::Sms],
                default: Some(Method::Sms),
            });
        policy.allowed.retain(|m| self.business.contains(m));
        policy
    }
    pub fn invitations(&self, settings: &Settings) -> Vec<Method> {
        let policy = settings.phone_policy.as_ref().map(|p| &p.invitation);
        let mut methods: Vec<_> = self
            .invitation
            .iter()
            .copied()
            .filter(|m| {
                policy.map_or(settings.invitation_sms_enabled && *m == Method::Sms, |p| {
                    p.allowed.contains(m)
                })
            })
            .collect();
        methods.sort_by_key(|m| Some(*m) != policy.and_then(|p| p.default));
        methods.dedup();
        methods
    }
}
impl Settings {
    pub fn defaults(school: &School) -> Self {
        Self {
            school_id: school.id.clone(),
            default_locale: Locale::Fr,
            invitation_sms_enabled: false,
            phone_policy: None,
            account_invitation: BTreeMap::new(),
            created_at: school.created_at,
            updated_at: school.created_at,
            switches: CATALOG
                .iter()
                .map(|v| {
                    (
                        v.field.into(),
                        Switches {
                            enable_email: true,
                            enable_push: true,
                            enable_sms: false,
                        },
                    )
                })
                .collect(),
        }
    }
    pub fn update(
        mut self,
        q: Configure,
        at: Instant,
        available: &DeliveryMethods,
    ) -> Result<Self> {
        if self.school_id != q.school_id {
            return Err(Error::Forbidden);
        }
        if q.expected_updated_at
            .is_some_and(|t| t.timestamp_millis() != self.updated_at.timestamp_millis())
        {
            return Err(conflict(
                "NOTIFICATION_TEMPLATE_DOCUMENT_CONFLICT",
                "Notification settings were updated by another change",
            ));
        }
        if let Some(policy) = q.phone_policy {
            for (p, old, fallback, enabled) in [
                (
                    &policy.business,
                    self.phone_policy.as_ref().map(|v| &v.business),
                    true,
                    &available.business,
                ),
                (
                    &policy.invitation,
                    self.phone_policy.as_ref().map(|v| &v.invitation),
                    self.invitation_sms_enabled,
                    &available.invitation,
                ),
            ] {
                if p.allowed.len() > 2
                    || p.allowed.len() == 2 && p.allowed[0] == p.allowed[1]
                    || p.default.is_some_and(|d| !p.allowed.contains(&d))
                {
                    return Err(Error::Invalid("Invalid phone policy"));
                }
                if p.allowed.iter().any(|m| {
                    !enabled.contains(m)
                        && !old.map_or(fallback && *m == Method::Sms, |o| o.allowed.contains(m))
                }) {
                    return Err(conflict(
                        "method_unavailable",
                        "Delivery method unavailable for this purpose",
                    ));
                }
            }
            self.phone_policy = Some(policy)
        }
        if let Some(v) = q.invitation_sms_enabled {
            self.invitation_sms_enabled = v
        }
        if let Some(v) = q.default_locale {
            self.default_locale = v
        }
        for (k, changes) in q.events {
            let entry = CATALOG
                .iter()
                .find(|e| k == e.key)
                .ok_or(Error::Invalid("Unknown event"))?;
            let v = self.switches.get_mut(entry.field).ok_or(Error::Storage)?;
            if let Some(x) = changes.email {
                v.enable_email = x
            }
            if let Some(x) = changes.phone {
                v.enable_sms = x
            }
            if let Some(x) = changes.push {
                v.enable_push = x
            }
        }
        self.updated_at = at;
        Ok(self)
    }
}
impl Locale {
    pub fn choose(self, fr: &str, en: &str) -> String {
        if self == Self::Fr {
            fr.into()
        } else {
            en.into()
        }
    }
    pub fn local_date(self, at: Instant, school: &School) -> Result<String> {
        Ok(self.date(at, school.time_zone.parse().map_err(|_| Error::Storage)?))
    }
    pub fn local_time(self, at: Instant, school: &School) -> Result<String> {
        let tz = school.time_zone.parse::<Tz>().map_err(|_| Error::Storage)?;
        Ok(at.with_timezone(&tz).format("%H:%M").to_string())
    }
    pub fn attendance(self, mark: attendance::Mark) -> (&'static str, String) {
        use attendance::Mark::*;
        match mark {
            Absent => ("absent", "Absent".into()),
            Present => ("present", self.choose("Présent", "Present")),
            Late => ("late", self.choose("En retard", "Late")),
        }
    }
    pub fn incident(self, category: incidents::Category) -> String {
        use incidents::Category::*;
        match category {
            Positive => self.choose("Note positive", "Positive note"),
            MinorInfraction => self.choose("Incident mineur", "Minor incident"),
            MajorInfraction => self.choose("Incident majeur", "Major incident"),
            Emergency => self.choose("Urgence", "Emergency"),
        }
    }
    pub fn correction(self, action: &str, group: &str, reason: &str) -> Result<Content> {
        let title = match action {
            "requested" => self.choose("Correction à examiner", "Correction to review"),
            "revised" => self.choose(
                "Demande de correction révisée",
                "Correction request revised",
            ),
            "approved" => self.choose("Correction approuvée", "Correction approved"),
            "rejected" => self.choose("Correction refusée", "Correction rejected"),
            _ => return Err(Error::Storage),
        };
        Ok(Content {
            title,
            text: format!("{group} · {reason}"),
        })
    }
    pub fn date(self, instant: Instant, tz: Tz) -> String {
        let d = instant.with_timezone(&tz);
        let weekday = d.weekday().num_days_from_monday() as usize;
        let month = d.month0() as usize;
        if self == Self::Fr {
            format!(
                "{} {} {} {}",
                ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."][weekday],
                d.day(),
                [
                    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.",
                    "oct.", "nov.", "déc."
                ][month],
                d.year()
            )
        } else {
            format!(
                "{}, {} {} {}",
                ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][weekday],
                d.day(),
                [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov",
                    "Dec"
                ][month],
                d.year()
            )
        }
    }
}
pub fn render_inbox(event: &str, locale: Locale, vars: &BTreeMap<&str, String>) -> Result<Content> {
    let entry = CATALOG
        .iter()
        .find(|r| event == r.key)
        .ok_or(Error::Invalid("Unknown notification event"))?;
    let [title, body, ..] = entry.text[usize::from(locale == Locale::En)];
    Ok(Content {
        title: substitute(title, vars, false),
        text: substitute(body, vars, false),
    })
}
fn substitute(value: &str, vars: &BTreeMap<&str, String>, html: bool) -> String {
    let mut result = String::new();
    let mut rest = value;
    while let Some((first, tail)) = rest.split_once("{{")
        && let Some((key, suffix)) = tail.split_once("}}")
    {
        result.push_str(first);
        if let Some(v) = vars.get(key) {
            if html {
                result.push_str(
                    &v.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&quot;"),
                )
            } else {
                result.push_str(v)
            }
        } else {
            result.push_str("{{");
            result.push_str(key);
            result.push_str("}}")
        }
        rest = suffix;
    }
    result.push_str(rest);
    result
}
impl Settings {
    pub fn channels(&self, event: &str) -> Option<&Switches> {
        CATALOG
            .iter()
            .find(|entry| entry.key == event)
            .and_then(|entry| self.switches.get(entry.field))
    }
}
pub fn snapshot(
    event: &str,
    locale: Locale,
    message: &Message,
    vars: &BTreeMap<&str, String>,
) -> delivery::Snapshot {
    let mut snapshot = delivery::Snapshot {
        language: Some(locale.choose("fr", "en")),
        title: message.summary.title.clone(),
        body: message.body.clone(),
        email_subject: None,
        email_body: None,
        sms_body: None,
        parameters: vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    };
    if let Some(entry) = CATALOG.iter().find(|e| e.key == event) {
        let [subject, _, html, sms] = entry.text[usize::from(locale == Locale::En)];
        snapshot.email_subject = Some(substitute(subject, vars, false));
        snapshot.email_body = Some(substitute(html, vars, true));
        snapshot.sms_body = Some(substitute(sms, vars, false));
    }
    snapshot
}
impl PreviewInput {
    pub fn validate(&self) -> Result<()> {
        let event = self.event.as_str();
        let channel = &self.channel;
        let invitation = event == "account_invitation";
        if !matches!(
            channel.as_str(),
            "inbox" | "email" | "push" | "sms" | "whatsapp"
        ) || !invitation && !CATALOG.iter().any(|e| e.key == event)
        {
            return Err(Error::Invalid("Invalid preview request"));
        }
        Ok(())
    }
    pub fn preview(self, school: School) -> Result<Preview> {
        self.validate()?;
        let event = self.event;
        let locale = self.locale;
        let channel = self.channel;
        if event == "account_invitation" && matches!(channel.as_str(), "inbox" | "push") {
            return Ok(Preview {
                event,
                locale,
                channel,
                available: false,
                reason: Some("CHANNEL_NOT_USED_FOR_INVITATIONS".into()),
                content: None,
            });
        }
        if channel != "inbox" {
            return Err(conflict(
                "NOTIFICATION_ADAPTERS_UNAVAILABLE",
                "Notification adapters are not configured in this environment",
            ));
        }
        Self::sample(event, locale, channel, school.name, school.time_zone)
    }
    pub fn sample(
        event: String,
        locale: Locale,
        channel: String,
        name: String,
        zone: String,
    ) -> Result<Preview> {
        let tz = zone.parse::<Tz>().map_err(|_| Error::Storage)?;
        let at = Utc
            .with_ymd_and_hms(2026, 11, 5, 8, 30, 0)
            .single()
            .ok_or(Error::Storage)?;
        let close = Utc
            .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
            .single()
            .ok_or(Error::Storage)?;
        let purge = Utc
            .with_ymd_and_hms(2026, 12, 1, 12, 0, 0)
            .single()
            .ok_or(Error::Storage)?;
        let date = locale.date(at, tz);
        let time = at.with_timezone(&tz).format("%H:%M").to_string();
        let pick = |fr: &str, en: &str| {
            if locale == Locale::Fr {
                fr.to_owned()
            } else {
                en.to_owned()
            }
        };
        let vars = BTreeMap::from([
            ("schoolName", name),
            ("studentName", "Awa Traoré".into()),
            ("classGroupName", pick("6e A", "Year 7 A")),
            ("subjectName", pick("Mathématiques", "Mathematics")),
            (
                "campaignTitle",
                pick("Avis du trimestre 1", "Term 1 feedback"),
            ),
            (
                "announcementTitle",
                pick("Réunion parents-professeurs", "Parent-teacher meeting"),
            ),
            (
                "announcementBodyShort",
                pick(
                    "La réunion parents-professeurs aura lieu jeudi à 18 h.",
                    "The parent-teacher meeting is on Thursday at 6 pm.",
                ),
            ),
            ("periodName", pick("Trimestre 1", "Term 1")),
            ("statusLabel", "Absent".into()),
            ("sessionTitle", pick("Mathématiques", "Mathematics")),
            ("sessionDate", date.clone()),
            ("sessionTime", time.clone()),
            (
                "assessmentTitle",
                if event == "assessment.due_soon" {
                    pick("Exercices chapitre 5", "Chapter 5 exercises")
                } else {
                    pick("Contrôle chapitre 3", "Chapter 3 test")
                },
            ),
            ("scoreDisplay", "14/20".into()),
            ("incidentTitle", pick("Retard", "Late arrival")),
            (
                "incidentDescription",
                pick("Arrivée après la sonnerie.", "Arrived after the bell."),
            ),
            ("incidentDate", date.clone()),
            (
                "incidentKindLabel",
                pick("Incident mineur", "Minor incident"),
            ),
            ("dueDateLabel", format!("{date} {} {time}", pick("à", "at"))),
            ("eventTitle", pick("Sortie au musée", "Museum trip")),
            ("dateRange", date),
            ("scopeLabel", pick("Toute l’école", "Whole school")),
            (
                "rejectionReason",
                pick("Le visage n’est pas visible.", "The face is not visible."),
            ),
            ("closesAtLabel", locale.date(close, tz)),
            ("pendingCount", "3".into()),
            ("targetCount", "8".into()),
            ("purgeAtLabel", locale.date(purge, tz)),
        ]);
        let content = render_inbox(&event, locale, &vars)?;
        Ok(Preview {
            event,
            locale,
            channel,
            available: true,
            reason: None,
            content: Some(content),
        })
    }
}
