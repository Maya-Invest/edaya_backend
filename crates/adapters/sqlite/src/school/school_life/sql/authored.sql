SELECT json_array(json(i.doc),json(CASE WHEN i.doc->>'$.status'!='open' OR s.doc->>'$.locked'
    OR EXISTS(SELECT 1 FROM applied_discipline a WHERE a.incident=i.id)
    THEN 'true' ELSE 'false' END)) AS doc
FROM incidents i
LEFT JOIN teacher_workflow_states s ON s.workflow='discipline' AND s.target=i.id
WHERE i.reporter=?1 AND i.class=?2
