WITH accounts(kind,actor,subject) AS (
 SELECT 'staff',id,doc->>'$.subjectId' FROM staff_members WHERE doc->>'$.isActive'
 UNION ALL SELECT 'teacher',id,doc->>'$.subjectId' FROM teachers WHERE doc->>'$.isActive'
 UNION ALL SELECT 'guardian',id,doc->>'$.subjectId' FROM guardians WHERE coalesce(doc->>'$.hasAccess',1)
 UNION ALL SELECT 'student',id,doc->>'$.subjectId' FROM students WHERE doc->>'$.status'='active'
), enrolled AS (
 SELECT e.class,e.student FROM enrollments e JOIN students s ON s.id=e.student
 WHERE e.status='active' AND s.doc->>'$.status'='active' AND e.doc->>'$.academicYearId'=?1
), roster(kind,actor,class) AS (
 SELECT 'student',student,class FROM enrolled
 UNION SELECT 'guardian',g.guardian,e.class FROM enrolled e JOIN guardian_links g ON e.student=g.student
 UNION SELECT 'teacher',t.teacher,coalesce(t.class,o.class) FROM teacher_assignments t LEFT JOIN class_subjects o ON o.id=t.offering
 WHERE t.year=?1 AND t.doc->>'$.status'='active'
 AND (t.doc->>'$.startsAt' IS NULL OR julianday(t.doc->>'$.startsAt')<=julianday(?2))
 AND (t.doc->>'$.endsAt' IS NULL OR julianday(t.doc->>'$.endsAt')>julianday(?2))
), audience AS (
 SELECT a.kind,a.actor,a.subject,t.id,t.announcement,t.doc
 FROM accounts a JOIN announcement_targets t ON (
 t.kind='school' OR (a.kind='staff' AND (t.kind='all_staff' OR (t.kind='staff_member' AND t.destination=a.actor)))
 OR (a.kind='student' AND (t.kind='all_students' OR (t.kind='student' AND t.destination=a.actor)))
 OR (a.kind='guardian' AND (t.kind='all_guardians' OR (t.kind='guardian' AND t.destination=a.actor)))
 OR (t.kind IN ('class_group','grade_level') AND EXISTS(
   SELECT 1 FROM roster r JOIN classes c ON r.class=c.id
   WHERE r.kind=a.kind AND r.actor=a.actor AND
   ((t.kind='class_group' AND t.destination=r.class) OR (t.kind='grade_level' AND t.destination=c.doc->>'$.gradeLevelId'))
 ))
 ) JOIN announcements n ON n.id=t.announcement
 WHERE a.subject IS NOT NULL AND n.doc->>'$.status'='published'
 AND (n.doc->>'$.expiresAt' IS NULL OR julianday(n.doc->>'$.expiresAt')>julianday(?2))
)
