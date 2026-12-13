CREATE TABLE IF NOT EXISTS push_devices(
 subject TEXT NOT NULL,provider TEXT NOT NULL,app TEXT NOT NULL,installation TEXT NOT NULL,
 profile TEXT NOT NULL,token TEXT NOT NULL,updated TEXT NOT NULL,
 PRIMARY KEY(subject,provider,app,installation)
);

-- Only school inboxes need unread counts. Keep read history and chat out of this index.
CREATE INDEX IF NOT EXISTS unread_by_recipient
 ON message_deliveries(school,subject,kind,recipient)
 WHERE coalesce(doc->>'$.eventKey','') <> 'conversation.message' AND doc->>'$.status' <> 'read';

-- Null deadlines sort first, then absolute time. The implicit rowid breaks ties.
CREATE INDEX IF NOT EXISTS due_notifications
 ON notification_outbox(julianday(next_attempt))
 WHERE status IN ('pending','sending');
