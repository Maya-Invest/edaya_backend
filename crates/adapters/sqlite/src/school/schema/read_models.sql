-- School overview. Match the normalized date and instant expressions used in the snapshot.
CREATE INDEX IF NOT EXISTS sheets_by_day ON attendance_sheets(date(day));
CREATE INDEX IF NOT EXISTS incidents_by_day ON dashboard_incidents(day);
CREATE INDEX IF NOT EXISTS dashboard_discipline_by_incident ON dashboard_discipline(incident);
CREATE INDEX IF NOT EXISTS receipts_by_year_time ON dashboard_receipts(year, julianday(received));
CREATE INDEX IF NOT EXISTS events_by_year_day ON dashboard_events(year, day);

-- The overview reads an entire year or period. Family cards narrow it to a child.
CREATE INDEX IF NOT EXISTS positive_dues_by_year_student ON dashboard_dues(year, student) WHERE amount > 0;
CREATE INDEX IF NOT EXISTS published_by_period_student ON dashboard_reports(period, student) WHERE published = 1;
CREATE INDEX IF NOT EXISTS marks_by_child_year ON family_marks(student, year);
CREATE INDEX IF NOT EXISTS feedback_by_child_class ON family_feedback_open(student, class);
CREATE INDEX IF NOT EXISTS latest_portrait_by_child ON family_portraits(student, created DESC, id);

-- The school day may cross a UTC date boundary. Order by instant within the class.
CREATE INDEX IF NOT EXISTS lessons_by_class_time ON lessons(class, julianday(doc->>'$.startsAt'));
CREATE INDEX IF NOT EXISTS assessments_by_class_time ON assessment_events(class, julianday(doc->>'$.startsAt'))
    WHERE doc->>'$.startsAt' IS NOT NULL;

-- Exact matches in the records API. Sparse contact fields should not
-- allocate index entries for profiles without a value.
CREATE INDEX IF NOT EXISTS students_by_global_id ON students(doc->>'$.globalIdentifier')
    WHERE doc->>'$.globalIdentifier' IS NOT NULL;
CREATE INDEX IF NOT EXISTS guardians_by_phone ON guardians(doc->>'$.phone')
    WHERE doc->>'$.phone' IS NOT NULL;
CREATE INDEX IF NOT EXISTS guardians_by_email ON guardians(doc->>'$.email')
    WHERE doc->>'$.email' IS NOT NULL;
CREATE INDEX IF NOT EXISTS invitations_by_target_id ON profile_invitations(doc->>'$.targetId');
CREATE INDEX IF NOT EXISTS attendance_by_date ON attendance_sheets(day);
