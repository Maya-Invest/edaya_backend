SELECT json_object(
    'id', id,
    'title', doc->>'$.title',
    'preview', substr(doc->>'$.body', 1, 320),
    'status', doc->>'$.status',
    'at', substr(sent, 1, length(sent) - 1) || '000Z'
) AS doc
FROM message_deliveries
WHERE school = ?1 AND subject = ?2 AND kind = json_extract(?3, '$') AND recipient = ?4
  AND coalesce(doc->>'$.eventKey','') <> 'conversation.message'
