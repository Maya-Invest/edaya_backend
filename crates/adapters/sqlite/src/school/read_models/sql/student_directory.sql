, candidates AS (
  SELECT * FROM matching {early}
), ranked AS (
  SELECT candidate.*,e.class,e.id AS enrollment,
    coalesce(CASE WHEN c.id IN (SELECT value FROM json_each(?1,'$.labels'))
      THEN c.label_key ELSE c.id_key END,'') AS label,
    (SELECT round(100.0*avg(m.doc->>'$.status' IN ('present','late')),1)
        FROM attendance_marks m JOIN attendance_sheets sh ON sh.id=m.sheet JOIN classes cl ON cl.id=sh.class
        WHERE m.student=candidate.id AND EXISTS(
          SELECT 1 FROM json_each(?1,'$.attendance') a WHERE a.value->>'$.id'=cl.year
            AND (a.value->>'$.all' OR candidate.id IN (SELECT value FROM json_each(a.value,'$.ids'))
              OR sh.class IN (SELECT value FROM json_each(a.value,'$.classes'))))
    ) AS attendance,
    CASE WHEN EXISTS(SELECT 1 FROM json_each(?1,'$.grades') a WHERE
        a.value->>'$.all' OR candidate.id IN (SELECT value FROM json_each(a.value,'$.ids'))
        OR candidate.home IN (SELECT value FROM json_each(a.value,'$.classes')))
      THEN (SELECT coalesce(round(sum(r.score*20.0/(CASE WHEN r.max_score>0 THEN r.max_score ELSE 20 END)*r.coefficient)
           /nullif(sum(r.coefficient),0),2),0)
        FROM grade_scores r JOIN dashboard_grading g USING(assessment,student)
        WHERE r.student=candidate.id AND (NOT ?1->>'$.view' OR ?1->>'$.period' IS NOT NULL)
          AND (?1->>'$.period' IS NULL OR (g.period=?1->>'$.period' AND (?1->>'$.class' IS NULL OR g.class=?1->>'$.class')))
          AND EXISTS(SELECT 1 FROM json_each(?1,'$.grades') a JOIN classes cl ON cl.year=a.value->>'$.id'
             WHERE g.class=cl.id AND (a.value->>'$.all' OR candidate.id IN (SELECT value FROM json_each(a.value,'$.ids'))
               OR g.class IN (SELECT value FROM json_each(a.value,'$.classes')))))
    END AS average
  FROM candidates candidate
  -- Select at most one authorized placement per candidate. Historical views
  -- prefer the active placement, then the most recent closed enrollment.
  LEFT JOIN enrollments e ON e.id=(
    SELECT p.id FROM allowed_placements p
    WHERE p.student=candidate.id AND (p.status='active' OR ?1->>'$.history')
      AND (?1->>'$.class' IS NULL OR p.class=?1->>'$.class')
    ORDER BY p.status,p.ordinal DESC,p.id LIMIT 1
  )
  LEFT JOIN classes c ON c.id=e.class AND e.status='active'
), page AS (
  SELECT * FROM ranked ORDER BY {ordering} {late}
)
SELECT json_object('total',(SELECT count(*) FROM matching),'offset',?1->>'$.offset','limit',?1->>'$.limit',
  'rows',json((SELECT json_group_array(json_object(
    'id',id,'firstName',doc->>'$.firstName','lastName',doc->>'$.lastName','status',doc->>'$.status',
    'identifier',doc->>'$.identifier','sourceFullName',doc->>'$.sourceFullName',
    'globalIdentifier',doc->>'$.globalIdentifier','placeOfBirth',doc->>'$.placeOfBirth',
    'nationality',doc->>'$.nationality','gender',doc->>'$.gender','subjectId',doc->>'$.subjectId',
    'birthdate',date(doc->>'$.birthDate'),'enrollmentDate',date(doc->>'$.enrollmentDate'),
    'enrollmentId',enrollment,'classId',class,'average',average,'attendance',attendance,
    'guardianName', CASE WHEN ?1->>'$.parents' OR id IN (SELECT value FROM json_each(?1,'$.parentIds'))
        OR home IN (SELECT value FROM json_each(?1,'$.parentClasses'))
      THEN (SELECT (g.doc->>'$.firstName')||' '||(g.doc->>'$.lastName') FROM guardians g
        JOIN guardian_links l ON l.guardian=g.id WHERE l.student=page.id ORDER BY l.rowid LIMIT 1) END,
    'photoAttachmentId',doc->>'$.photoAttachmentId',
    'photoUrl',CASE WHEN doc->>'$.photoUrl' NOT GLOB '*[?#]*' THEN doc->>'$.photoUrl' END,
    'pendingPhoto',json(CASE WHEN EXISTS(SELECT 1 FROM dashboard_photo_queue p WHERE p.student=page.id) THEN 'true' ELSE 'false' END)
  )) FROM page))
) AS doc
