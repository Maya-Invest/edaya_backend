WITH allowed_placements AS (
    SELECT e.* FROM enrollments e WHERE EXISTS(
      SELECT 1 FROM json_each(?1,'$.placements') a WHERE a.value->>'$.id'=e.doc->>'$.academicYearId'
        AND (a.value->>'$.all' OR e.student IN (SELECT value FROM json_each(a.value,'$.ids'))
          OR e.class IN (SELECT value FROM json_each(a.value,'$.classes'))))
), student_homes AS (
    -- one_active guarantees at most one home class. Resolve it only for rows
    -- whose visibility or returned fields actually require the class.
    SELECT s.*,(SELECT e.class FROM enrollments e JOIN classes c ON c.id=e.class
        WHERE e.student=s.id AND e.status='active' AND c.year=?1->>'$.year') AS home
    FROM students s
), visible AS (
    SELECT s.* FROM student_homes s
    WHERE ?1->>'$.all' OR s.id IN (SELECT value FROM json_each(?1,'$.ids'))
       OR s.home IN (SELECT value FROM json_each(?1,'$.classes'))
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
