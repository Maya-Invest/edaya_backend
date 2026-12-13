CREATE TABLE IF NOT EXISTS conversations(
 doc TEXT NOT NULL CHECK(json_valid(doc)),search TEXT NOT NULL,
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 school TEXT GENERATED ALWAYS AS (doc->>'$.schoolId') STORED NOT NULL,
 destination TEXT GENERATED ALWAYS AS (doc->>'$.destination') STORED NOT NULL,
 guardian TEXT GENERATED ALWAYS AS (doc->>'$.guardianId') STORED NOT NULL,
 teacher TEXT GENERATED ALWAYS AS (doc->>'$.teacherId') STORED,
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED,
 status TEXT GENERATED ALWAYS AS (doc->>'$.status') STORED NOT NULL,
 updated TEXT GENERATED ALWAYS AS (doc->>'$.updatedAt') STORED NOT NULL,
 awaiting TEXT GENERATED ALWAYS AS (doc->>'$.awaitingSince') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS guardian_inbox ON conversations(guardian,updated DESC,id);
CREATE INDEX IF NOT EXISTS teacher_inbox ON conversations(teacher,updated DESC,id);
CREATE INDEX IF NOT EXISTS school_inbox ON conversations(destination,updated DESC,id);
CREATE TABLE IF NOT EXISTS conversation_notes(
 doc TEXT NOT NULL CHECK(json_valid(doc)),search TEXT NOT NULL,
 id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
 thread TEXT GENERATED ALWAYS AS (doc->>'$.conversationId') STORED NOT NULL REFERENCES conversations(id),
 sequence INTEGER GENERATED ALWAYS AS (doc->>'$.sequence') STORED NOT NULL,
 author TEXT GENERATED ALWAYS AS (doc->>'$.authorKind') STORED NOT NULL,
 UNIQUE(thread,sequence)
);
CREATE TABLE IF NOT EXISTS conversation_reads(
 thread TEXT NOT NULL REFERENCES conversations(id),kind TEXT NOT NULL,actor TEXT NOT NULL,
 through INTEGER NOT NULL CHECK(through>=0),PRIMARY KEY(thread,kind,actor)
);
CREATE VIEW IF NOT EXISTS enrolled_families AS
 SELECT l.guardian,l.student,trim((g.doc->>'$.firstName')||' '||(g.doc->>'$.lastName')) AS guardian_name
 FROM guardian_links l JOIN guardians g ON g.id=l.guardian JOIN students s ON s.id=l.student
 JOIN enrollments e ON e.student=s.id AND e.status='active'
 WHERE g.doc->>'$.hasAccess'=1 AND nullif(g.doc->>'$.subjectId','') IS NOT NULL AND s.doc->>'$.status'='active';
CREATE VIEW IF NOT EXISTS teaching_relationships AS
 SELECT a.id,a.teacher,a.year,e.student,e.class,s.doc->>'$.name' AS subject,a.rowid AS ordinal,
 trim((t.doc->>'$.firstName')||' '||(t.doc->>'$.lastName')) AS teacher_name,
 coalesce(julianday(a.doc->>'$.startsAt'),0) AS starts,coalesce(julianday(a.doc->>'$.endsAt'),1e10) AS ends
 FROM teacher_assignments a JOIN teachers t ON a.teacher=t.id
 LEFT JOIN class_subjects cs ON a.offering=cs.id LEFT JOIN subjects s ON s.id=cs.subject
 JOIN classes c ON c.id=coalesce(a.class,cs.class) AND c.year=a.year
 JOIN enrollments e ON e.class=c.id AND e.status='active' AND e.doc->>'$.academicYearId'=a.year
 WHERE a.doc->>'$.status'='active' AND t.doc->>'$.isActive'=1 AND nullif(t.doc->>'$.subjectId','') IS NOT NULL;
