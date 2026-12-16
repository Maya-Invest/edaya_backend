CREATE TRIGGER IF NOT EXISTS policy_updates AFTER UPDATE OF doc ON tenants
WHEN (OLD.doc->'$.policy') IS NOT (NEW.doc->'$.policy') OR OLD.doc->>'$.revision' IS NOT NEW.doc->>'$.revision'
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy' AND resource=NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS policy_created AFTER INSERT ON tenants
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy' AND resource=NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS policy_removed AFTER DELETE ON tenants
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy' AND resource=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS policy_settings AFTER UPDATE OF doc ON system_settings
WHEN NEW.doc<>OLD.doc
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy';
END;
CREATE TRIGGER IF NOT EXISTS policy_reserved AFTER INSERT ON school_reservations
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy' AND resource=NEW.school;
END;
CREATE TRIGGER IF NOT EXISTS policy_published AFTER DELETE ON school_reservations
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='policy' AND resource=OLD.school;
END;
CREATE TRIGGER IF NOT EXISTS membership_added AFTER INSERT ON membership_index
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='memberships' AND resource=NEW.subject;
END;
CREATE TRIGGER IF NOT EXISTS membership_removed AFTER DELETE ON membership_index
BEGIN
 UPDATE object_subscriptions SET dirty=1 WHERE scope='memberships' AND resource=OLD.subject;
END;
