WITH allowed_placements AS (
    SELECT e.* FROM enrollments e WHERE EXISTS(
      SELECT 1 FROM json_each(?1,'$.placements') a WHERE a.value->>'$.id'=e.doc->>'$.academicYearId'
        AND (a.value->>'$.all' OR e.student IN (SELECT value FROM json_each(a.value,'$.ids'))
          OR e.class IN (SELECT value FROM json_each(a.value,'$.classes'))))
), assigned AS (
    SELECT e.student,e.class FROM enrollments e JOIN classes c ON c.id=e.class
    WHERE e.status='active' AND c.year=?1->>'$.year'
), visible AS (
    SELECT s.*,a.class AS home FROM students s LEFT JOIN assigned a ON a.student=s.id
    WHERE ?1->>'$.all' OR s.id IN (SELECT value FROM json_each(?1,'$.ids'))
       OR a.class IN (SELECT value FROM json_each(?1,'$.classes'))
), matching AS (
    SELECT s.* FROM visible s WHERE
      (?1->>'$.status' IS NULL OR s.doc->>'$.status'=?1->>'$.status')
      AND (?1->>'$.search'='' OR instr(name_key,?1->>'$.search')
        OR (NOT ?1->>'$.view' AND (
             instr(reverse_key,?1->>'$.search') OR instr(identifier_key,?1->>'$.search')
             OR instr(global_key,?1->>'$.search') OR (?1->>'$.compact'!='' AND instr(compact_key,?1->>'$.compact')))))
      AND (?1->>'$.class' IS NULL OR EXISTS(
        SELECT 1 FROM allowed_placements e WHERE e.student=s.id AND e.class=?1->>'$.class'
          AND (e.status='active' OR (?1->>'$.history' AND NOT ?1->>'$.view'))))
      AND (NOT ?1->>'$.pending' OR EXISTS(SELECT 1 FROM dashboard_photo_queue p WHERE p.student=s.id))
)
