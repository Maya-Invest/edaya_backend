-- One read snapshot. Bindings are year, optional period, UTC day, instant, scope.
WITH
dates AS (
  SELECT date(doc->>'$.startDate') AS start, date(doc->>'$.endDate') AS end FROM years WHERE id=?1
),
selected AS (
  SELECT student,class FROM enrollments JOIN classes ON classes.id=enrollments.class
  WHERE status='active' AND classes.year=?1
),
visible AS MATERIALIZED (
  SELECT id FROM students
  WHERE ?5->>'$.students' OR id IN (SELECT value FROM json_each(?5,'$.studentIds'))
    OR id IN (SELECT student FROM selected WHERE class IN (SELECT value FROM json_each(?5,'$.studentClasses')))
),
active AS MATERIALIZED (
  SELECT student,class FROM selected WHERE student IN (SELECT id FROM visible)
    AND (?5->>'$.enrollment' OR class IN (SELECT value FROM json_each(?5,'$.enrollmentClasses'))
         OR student IN (SELECT value FROM json_each(?5,'$.enrollmentIds')))
),
staff AS (SELECT * FROM staff_members WHERE ?5->>'$.staff' AND doc->>'$.accountKind'='human'),
-- Start with today's sheets, plus just the pending marks from other days.
-- Keep both branches disjoint so a pending mark today is counted once.
candidates AS (
  SELECT m.student,m.doc,s.class,date(s.day) AS day
  FROM attendance_sheets s CROSS JOIN attendance_marks m ON m.sheet=s.id
  WHERE date(s.day)=?3
  UNION ALL
  SELECT m.student,m.doc,s.class,date(s.day) AS day
  FROM attendance_marks m JOIN attendance_sheets s ON m.sheet=s.id
  WHERE m.doc->>'$.justificationStatus'='pending' AND date(s.day)<>?3
),
marks AS MATERIALIZED (
  SELECT m.student, m.doc->>'$.status' AS status, m.doc->>'$.justificationStatus' AS justification, m.day
  FROM candidates m CROSS JOIN dates d
  WHERE m.day BETWEEN d.start AND d.end
    AND (?5->>'$.attendance' OR m.class IN (SELECT value FROM json_each(?5,'$.attendanceClasses'))
         OR m.student IN (SELECT value FROM json_each(?5,'$.attendanceIds')))
),
today AS (SELECT * FROM marks WHERE day=?3),
incidents AS MATERIALIZED (
  SELECT i.* FROM dates d CROSS JOIN dashboard_incidents i
  WHERE ?5->>'$.discipline' AND i.day BETWEEN d.start AND d.end
),
open_cases AS (SELECT * FROM incidents WHERE open),
dues AS (SELECT * FROM dashboard_dues WHERE ?5->>'$.finance' AND year=?1 AND amount>0),
overdue AS (
  SELECT student,charge,sum(amount) AS amount FROM dues WHERE julianday(due)<julianday(?4) GROUP BY student,charge
),
payments AS (
  SELECT amount FROM dashboard_receipts WHERE ?5->>'$.finance' AND year=?1
    AND julianday(received) >= julianday(?3)-6
    AND julianday(received) < julianday(?3)+1
),
reports AS (SELECT student FROM dashboard_reports WHERE ?5->>'$.reports' AND period=?2 AND published=1),
grading AS (
  SELECT class,count(*) AS expected,sum(completed AND ?5->>'$.grades') AS completed
  FROM dashboard_grading WHERE ?5->>'$.assessments' AND period=?2 AND student IN (SELECT id FROM visible)
  GROUP BY class
),
events AS (
  SELECT id,title,day,kind FROM dashboard_events WHERE year=?1
    AND ((kind='exam' AND period=?2 AND ?5->>'$.assessments') OR (kind!='exam' AND ?5->>'$.calendar'))
  UNION ALL SELECT id,doc->>'$.title',date(doc->>'$.startDate'),CASE WHEN doc->>'$.isNonSchoolDay' THEN 'holiday' ELSE 'calendar' END
    FROM calendar_events WHERE year=?1 AND ?5->>'$.calendar'
  UNION ALL SELECT 'period-end-'||id,doc->>'$.name',date(doc->>'$.endDate'),'report_card_deadline'
    FROM academic_periods WHERE id=?2 AND year=?1
  UNION ALL SELECT DISTINCT charge,title,date(due),'fee_due' FROM dues
),
upcoming AS (
  SELECT * FROM events WHERE day>=?3 AND day<date(?3,'+7 day') ORDER BY day,title,id LIMIT 14
),
daily_by_class AS (
  SELECT class,count(*) AS n,sum(status='present') AS present FROM today JOIN active USING(student) GROUP BY class
),
cases_by_class AS (SELECT class,count(*) AS n,sum(severe) AS severe FROM open_cases GROUP BY class),
fees_by_class AS (SELECT class,count(*) AS n FROM overdue JOIN active USING(student) GROUP BY class),
class_rows AS (
  SELECT json_object(
    'id',c.id,'name',c.doc->>'$.name','coordinator',trim((s.doc->>'$.firstName')||' '||(s.doc->>'$.lastName')),
    'attendance',coalesce(a.n,0),'present',coalesce(a.present,0),'incidents',coalesce(i.n,0),
    'severe',coalesce(i.severe,0),'expected',coalesce(g.expected,0),
    'completed',coalesce(g.completed,0),'overdue',coalesce(f.n,0)
  ) AS item
  FROM classes c LEFT JOIN staff s ON s.id=c.doc->>'$.homeroomStaffId'
  LEFT JOIN daily_by_class a ON a.class=c.id LEFT JOIN cases_by_class i ON i.class=c.id
  LEFT JOIN grading g ON g.class=c.id LEFT JOIN fees_by_class f ON f.class=c.id
  WHERE c.year=?1 AND c.id IN (SELECT value FROM json_each(?5,'$.classes'))
)
SELECT json_object(
  'totals',json_object(
    'students',coalesce(nullif((SELECT count(DISTINCT student) FROM active),0),(SELECT count(*) FROM visible)),
    'staff',(SELECT count(*) FROM staff),
    'attendance',(SELECT count(*) FROM today),'present',(SELECT count(*) FROM today WHERE status='present'),
    'absent',(SELECT count(*) FROM today WHERE status='absent'),
    'pending',(SELECT count(*) FROM marks WHERE justification='pending'),
    'incidents',(SELECT count(*) FROM open_cases),'severe',(SELECT count(*) FROM open_cases WHERE severe),
    'discipline',(SELECT count(*) FROM incidents i CROSS JOIN dashboard_discipline d ON d.incident=i.id
      WHERE (starts IS NULL OR julianday(starts)<=julianday(?4)) AND (ends IS NULL OR julianday(ends)>=julianday(?4))),
    'overdue',(SELECT count(*) FROM overdue),'overdue_amount',(SELECT coalesce(sum(amount),0) FROM overdue),
    'balance',(SELECT count(DISTINCT student) FROM dues),'payments',(SELECT count(*) FROM payments),
    'paid',(SELECT coalesce(sum(amount),0) FROM payments),
    'expected',(SELECT coalesce(sum(expected),0) FROM grading),'completed',(SELECT coalesce(sum(completed),0) FROM grading),
    'incomplete',(SELECT count(*) FROM grading WHERE completed<expected),
    'published',(SELECT count(*) FROM reports),'published_students',(SELECT count(DISTINCT student) FROM reports),
    'photos',(SELECT count(*) FROM dashboard_photo_queue WHERE ?5->>'$.photos' AND student IN (SELECT id FROM visible))
  ),
  'classes',json((SELECT json_group_array(json(item)) FROM class_rows)),
  'events',json((SELECT json_group_array(json_object(
    'id',id,'date',day,'title',title,'kind',kind,'highlight',json(CASE WHEN kind IN ('holiday','report_card_deadline') THEN 'true' ELSE 'false' END)
  )) FROM upcoming))
) AS doc
