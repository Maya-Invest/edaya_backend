-- Personal reads start with a profile or roster, publication starts with an announcement.
CREATE INDEX IF NOT EXISTS targets_by_audience ON announcement_targets(kind,destination);
CREATE INDEX IF NOT EXISTS deliveries_by_announcement ON message_deliveries(doc->>'$.announcementId')
 WHERE doc->>'$.announcementId' IS NOT NULL;
