CREATE TABLE IF NOT EXISTS attachment_uploads(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 expires TEXT GENERATED ALWAYS AS (doc->>'$.expiresAt') STORED NOT NULL
);
CREATE TABLE IF NOT EXISTS attachments(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 storage_key TEXT GENERATED ALWAYS AS (doc->>'$.storageKey') STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS photo_submissions(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
 attachment TEXT GENERATED ALWAYS AS (doc->>'$.attachmentId') STORED NOT NULL REFERENCES attachments(id),
 status TEXT GENERATED ALWAYS AS (doc->>'$.status') STORED NOT NULL,
 updated TEXT GENERATED ALWAYS AS (doc->>'$.updatedAt') STORED NOT NULL
);
CREATE INDEX IF NOT EXISTS photo_history ON photo_submissions(student,updated DESC,id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS one_open_photo ON photo_submissions(student) WHERE status='pending';
CREATE TABLE IF NOT EXISTS detached_files(id TEXT PRIMARY KEY NOT NULL,purge_after TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS document_numbers(kind TEXT NOT NULL,year TEXT NOT NULL,n INTEGER NOT NULL,PRIMARY KEY(kind,year));
CREATE INDEX IF NOT EXISTS document_numbers_year ON document_numbers(year);
CREATE TABLE IF NOT EXISTS documents(
 id TEXT PRIMARY KEY NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)),
 state TEXT GENERATED ALWAYS AS (doc->>'$.projection.status') STORED NOT NULL,
 lease TEXT GENERATED ALWAYS AS (doc->>'$.lease') STORED
);
CREATE INDEX IF NOT EXISTS document_jobs ON documents(state,lease);

-- History, replacement lookup and family cursors. The family index also serves home counts.
CREATE INDEX IF NOT EXISTS documents_by_student_year
    ON documents(doc->>'$.projection.studentId', doc->>'$.projection.academicYearId');
CREATE INDEX IF NOT EXISTS documents_by_source
    ON documents(doc->>'$.projection.sourceId', doc->>'$.projection.templateKey', state);
CREATE INDEX IF NOT EXISTS family_paper_page ON family_papers(student, year, id);
-- With a fixed state, the next key is rowid so the oldest request is first.
CREATE INDEX IF NOT EXISTS requested_documents ON documents(state) WHERE state='requested';
CREATE INDEX IF NOT EXISTS rendering_deadlines ON documents(state, julianday(lease)) WHERE state='rendering';
CREATE INDEX IF NOT EXISTS photo_by_attachment ON photo_submissions(attachment, student, updated DESC, id DESC);

CREATE INDEX IF NOT EXISTS photo_review_order ON photo_submissions(updated DESC,id DESC);
CREATE INDEX IF NOT EXISTS documents_by_year ON documents(doc->>'$.projection.academicYearId')
 WHERE doc->>'$.projection.academicYearId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS documents_by_class ON documents(doc->>'$.projection.classGroupId')
 WHERE doc->>'$.projection.classGroupId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS documents_by_template ON documents(doc->>'$.projection.templateKey');
-- A year copies only the images its bulletins print, not every finished PDF.
CREATE INDEX IF NOT EXISTS attachments_by_purpose ON attachments(doc->>'$.purpose');
