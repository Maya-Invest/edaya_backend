-- A small current year with substantial history from other years and profiles.
INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
INSERT INTO years(doc) VALUES('{"id":"old","startDate":"2025-01-01","endDate":"2025-12-31"}');
INSERT INTO academic_periods(doc) VALUES
 ('{"id":"term","academicYearId":"y","name":"Spring","endDate":"2026-03-31"}'),
 ('{"id":"last","academicYearId":"old"}');
CREATE TEMP TABLE history AS
 WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4000)
 SELECT 'old-'||n AS id FROM seq;
INSERT INTO attendance_sheets(doc)
 SELECT json_object('id',id,'classGroupId','a','date','2025-02-10','kind','daily') FROM history;
INSERT INTO dashboard_incidents SELECT id,'a','2025-01-10',1,1 FROM history;
INSERT INTO dashboard_discipline SELECT id,id,NULL,NULL FROM history;
INSERT INTO dashboard_dues SELECT id,'part','old','s002','2025-01-01',25,'Fee' FROM history;
INSERT INTO dashboard_receipts SELECT id,'old','2025-01-01',25 FROM history;
INSERT INTO dashboard_reports SELECT id,'last','s002',1 FROM history;
INSERT INTO dashboard_events SELECT id,'old',NULL,'2025-02-10','Previous','calendar' FROM history;
INSERT INTO family_marks SELECT id,'s002','old' FROM history;
INSERT INTO family_papers SELECT id,'s002','old' FROM history;
INSERT INTO family_feedback_open SELECT id,'s002','a' FROM history;
INSERT INTO family_portraits SELECT id,'s002','accepted','2025-02-10' FROM history;
INSERT INTO message_deliveries(doc)
 SELECT json_object('id',id,'subjectId','other','schoolId','eden','recipientKind','guardian',
                    'recipientId','other','status','sent','createdAt','2026-01-02T00:00:00.000Z') FROM history;
INSERT INTO lessons(doc)
 SELECT json_object('id',id,'classGroupId','a','startsAt','2026-02-01T10:00:00Z','endsAt','2026-02-01T11:00:00Z') FROM history;
INSERT INTO assessment_events(doc)
 SELECT json_object('id',id,'classGroupId','a','lessonSessionId',id,'title','Old') FROM history;

INSERT INTO dashboard_dues VALUES ('fee','part','y','s001','2026-01-02',40,'Current');
INSERT INTO dashboard_receipts VALUES ('paid','y','2026-01-05',12);
INSERT INTO dashboard_incidents VALUES ('case','a','2026-01-06',1,1);
INSERT INTO dashboard_discipline VALUES ('entry','case',NULL,NULL);
INSERT INTO dashboard_events VALUES ('event','y',NULL,'2026-01-07','Open day','calendar');
INSERT INTO family_papers VALUES('paper','s001','y');
INSERT INTO family_marks VALUES('exam','s001','y');
INSERT INTO family_feedback_open VALUES('survey','s001','a');
INSERT INTO family_portraits VALUES('photo','s001','pending','2026-01-01');
INSERT INTO message_deliveries(doc) VALUES
 ('{"id":"notice","schoolId":"eden","subjectId":"owner","recipientKind":"guardian","recipientId":"parent","status":"sent","createdAt":"2026-01-01T12:00:00Z"}');
UPDATE enrollments SET doc=json_set(doc,'$.classGroupId','a','$.enrolledAt','2026-01-01T00:00:00Z') WHERE student='s001';
INSERT INTO lessons(doc) VALUES
 ('{"id":"lesson","classGroupId":"a","displayLabel":"Math","startsAt":"2026-01-06T10:00:00+01:00","endsAt":"2026-01-06T11:00:00+01:00"}');
INSERT INTO assessment_events(doc) VALUES
 ('{"id":"linked","classGroupId":"a","title":"Test","lessonSessionId":"lesson"}'),
 ('{"id":"timed","classGroupId":"a","title":"Quiz","startsAt":"2026-01-06T12:00:00Z","endsAt":"2026-01-06T13:00:00Z"}');
