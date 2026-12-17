CREATE TRIGGER reject_second_document BEFORE INSERT ON documents
WHEN EXISTS (SELECT 1 FROM documents)
BEGIN
    SELECT RAISE(ABORT, 'simulated second document write failure');
END;
