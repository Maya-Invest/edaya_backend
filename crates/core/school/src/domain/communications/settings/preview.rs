use super::*;
use chrono::Utc;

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
