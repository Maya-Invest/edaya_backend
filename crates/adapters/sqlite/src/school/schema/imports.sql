CREATE TABLE IF NOT EXISTS import_batches(
 id TEXT PRIMARY KEY,doc TEXT NOT NULL CHECK(json_valid(doc)), version INTEGER NOT NULL DEFAULT 0,progress_at TEXT
);
CREATE INDEX IF NOT EXISTS import_chronology ON import_batches((doc->>'$.createdAt'),id);
-- For a fixed state the rowid tie-breaker keeps running batches in FIFO order.
CREATE INDEX IF NOT EXISTS running_imports ON import_batches((doc->>'$.state'))
 WHERE doc->>'$.state'='running';
CREATE TABLE IF NOT EXISTS import_files(
 id TEXT PRIMARY KEY,batch TEXT NOT NULL REFERENCES import_batches(id),doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS import_batch_files ON import_files(batch);
CREATE TABLE IF NOT EXISTS import_rows(
 id TEXT PRIMARY KEY,batch TEXT NOT NULL REFERENCES import_batches(id),doc TEXT NOT NULL CHECK(json_valid(doc))
);
CREATE INDEX IF NOT EXISTS import_batch_rows ON import_rows(batch,id);
CREATE INDEX IF NOT EXISTS import_pending_kind ON import_rows(batch,doc->>'$.type',id)
 WHERE doc->>'$.outcome'='pending';
CREATE INDEX IF NOT EXISTS import_pending_class ON import_rows(batch,doc->>'$.proposed.classGroupId',doc->>'$.targetId')
 WHERE doc->>'$.outcome'='pending' AND doc->>'$.type'='students'
 AND (doc->>'$.current' IS NULL OR (doc->>'$.effectiveMode'<>'S'
 AND doc->>'$.current.classGroupId' IS NOT doc->>'$.proposed.classGroupId'));
CREATE TABLE IF NOT EXISTS import_sources(
 kind TEXT NOT NULL,source TEXT NOT NULL,target TEXT NOT NULL,bound INTEGER NOT NULL,PRIMARY KEY(kind,source)
);
CREATE TABLE IF NOT EXISTS import_outcomes(
 row_id TEXT NOT NULL REFERENCES import_rows(id),digest TEXT NOT NULL,doc TEXT NOT NULL,PRIMARY KEY(row_id,digest)
);
CREATE TABLE IF NOT EXISTS import_approvals(
 batch TEXT NOT NULL REFERENCES import_batches(id),revision INTEGER NOT NULL,digest TEXT NOT NULL,PRIMARY KEY(batch,revision)
);
