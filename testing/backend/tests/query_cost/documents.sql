-- An archive, live leases, and 64 ready papers for one student.
INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
CREATE TEMP TABLE archive AS
WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<4064)
SELECT printf('d%04d', i) AS id,
       CASE WHEN i>4000 THEN 's001' ELSE 's002' END AS student,
       CASE WHEN i<=2000 THEN 'rendering' ELSE 'ready' END AS state
FROM seq;
INSERT INTO documents(id,doc)
SELECT id,json_object('projection',json_object(
    'id',id,'templateKey','schooling-certificate.v1','templateVersion','1','title','Certificate',
    'locale','fr','academicYearId','y','sourceType','enrollment','sourceId','e'||student,
    'sourceVersion','1','studentId',student,'classGroupId','a','status',state,
    'createdAt','2026-01-01T00:00:00Z','familyDownload',json(iif(state='ready','true','false'))),
    'lease',CASE WHEN state='rendering' THEN '2026-01-08T00:00:00Z' END,
    'facts',json_object('timeZone','UTC','schoolName','Eden','schoolYear','2026','names',json_array(),'sessions',json_array()),
    'input',json_object('id',id,'requestId',id,'templateKey','schooling-certificate.v1','sourceId','e'||student),
    'assets',json_object(),'issuer','staff','attempt',1)
FROM archive ORDER BY id;
INSERT INTO family_papers SELECT id,student,'y' FROM archive WHERE state='ready';
INSERT INTO attachments(id,doc)
SELECT id,json_object('id',id,'schoolId','eden','ownerKind','student','ownerId',student,
    'purpose','student.portrait','fileName','image.jpg','mimeType','image/jpeg','storageKey','photos/'||id,
    'sizeBytes',256,'status','ready','uploadedById','staff','createdAt','2026-01-01T00:00:00Z')
FROM archive;
INSERT INTO detached_files VALUES('d4002','2026-02-01');
INSERT INTO photo_submissions(id,doc)
SELECT id,json_object('id',id,'schoolId','eden','studentId',student,'attachmentId',id,
    'submitterGuardianId','guardian','status','rejected','version',1,
    'createdAt','2026-01-01T00:00:00Z','updatedAt','2026-01-01T00:00:00Z')
FROM archive WHERE id<='d4001';
