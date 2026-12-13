use super::*;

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
