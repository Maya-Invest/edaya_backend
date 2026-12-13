WITH records AS (
    SELECT m.doc->>'$.status' AS status,m.id,sh.doc->>'$.lessonSessionId' AS lesson,
           julianday(coalesce(l.doc->>'$.startsAt',sh.day)) AS moment
    FROM attendance_marks m JOIN attendance_sheets sh ON m.sheet=sh.id
    JOIN classes c ON sh.class=c.id LEFT JOIN lessons l ON l.id=sh.doc->>'$.lessonSessionId'
    WHERE m.student=?1 AND c.year=?2 AND sh.doc->>'$.status'='submitted'
), charges AS (
    SELECT charge,amount,due FROM dashboard_dues WHERE student=?1 AND year=?2 AND amount>0
), reports AS (
    SELECT count(*) AS n FROM academic_periods p CROSS JOIN dashboard_reports r ON r.period=p.id
    WHERE r.student=?1 AND p.year=?2 AND r.published=1
)
SELECT json_object(
    'cards',json_object(
        'absent',(SELECT count(*) FROM records WHERE status='absent'),
        'late',(SELECT count(*) FROM records WHERE status='late'),
        'balance',(SELECT coalesce(sum(amount),0) FROM charges),
        'overdue',(SELECT count(DISTINCT charge) FROM charges WHERE julianday(due)<julianday(?5)),
        'dueDate',(SELECT strftime('%Y-%m-%dT%H:%M:%fZ',min(julianday(due))) FROM charges),
        'reports',(SELECT n FROM reports),
        'marks',CASE WHEN (SELECT n FROM reports)=0 THEN (SELECT count(*) FROM family_marks WHERE student=?1 AND year=?2) END,
        'unread',(SELECT count(*) FROM message_deliveries WHERE school=?9 AND subject=?6 AND recipient=?8 AND kind='guardian' AND doc->>'$.status'<>'read'),
        'photo',(SELECT status FROM family_portraits WHERE student=?1 ORDER BY created DESC,id LIMIT 1),
        'documents',(SELECT count(*) FROM family_papers WHERE student=?1 AND year=?2),
        'surveys',(SELECT count(*) FROM family_feedback_open f JOIN enrollments e ON e.class=f.class AND e.student=f.student
            WHERE f.student=?1 AND e.status='active'),
        'progress',(SELECT CAST(round(avg(coalesce(o.doc->>'$.completedPercentage',0))) AS INTEGER) FROM class_subjects o
            JOIN classes c ON o.class=c.id WHERE o.class=?7 AND c.year=?2 AND EXISTS (
              SELECT 1 FROM participation_windows w JOIN enrollments e ON w.placement=e.id
              WHERE w.offering=o.id AND e.student=?1 AND e.class=c.id AND w.starts<=julianday(?5) AND w.ends>julianday(?5)))
    ),
    'attendance',json((SELECT json_group_object(lesson,status) FROM (
        SELECT * FROM records WHERE lesson IS NOT NULL AND moment>=julianday(?3) AND moment<julianday(?4) ORDER BY moment,id
    ))),
    'unavailable',json_array()
) AS doc
