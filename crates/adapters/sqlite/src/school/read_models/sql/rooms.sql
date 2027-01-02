-- A room booked for the lesson or assessment comes before the room of its class.
SELECT json_array(e.value->>'$.id',coalesce(
    CASE WHEN e.value->>'$.kind'='lesson' THEN
        (SELECT min(r.doc->>'$.name') FROM resource_allocations a JOIN school_resources r ON r.id=a.resource
         WHERE a.lesson=e.value->>'$.id' AND r.doc->>'$.kind'='location')
    ELSE
        (SELECT min(r.doc->>'$.name') FROM resource_allocations a JOIN school_resources r ON r.id=a.resource
         WHERE a.assessment=e.value->>'$.id' AND r.doc->>'$.kind'='location')
    END,
    (SELECT min(r.doc->>'$.name') FROM resource_allocations a JOIN school_resources r ON r.id=a.resource
     WHERE a.class=e.value->>'$.classGroupId' AND r.doc->>'$.kind'='location'))) AS doc
FROM json_each(?1) e
