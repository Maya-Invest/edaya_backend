WITH rows AS (
 SELECT r.id,s.id AS assessment,s.class,s.doc->>'$.title' AS title,s.doc->>'$.kind' AS kind,
 coalesce(sub.doc->>'$.name',s.doc->>'$.title') AS subject,r.doc->>'$.score' AS score,
 s.doc->>'$.maxScore' AS maximum,s.doc->>'$.coefficient' AS coefficient,
 substr(coalesce(s.doc->>'$.startsAt',s.doc->>'$.dueAt',s.doc->>'$.completedAt',s.doc->>'$.endsAt',''),1,10) AS day
 FROM assessment_results r JOIN assessment_events s ON s.id=r.assessment
 LEFT JOIN class_subjects cs ON cs.id=s.doc->>'$.classSubjectId' AND cs.id IN(SELECT value FROM json_each(?3))
 LEFT JOIN subjects sub ON sub.id=cs.subject
 WHERE r.student=?1 AND r.assessment IN(SELECT value FROM json_each(?2))
), grouped AS (
 SELECT subject,count(*) AS total,count(score) AS graded,
 sum(score*20.0*coefficient/maximum)/nullif(sum(coefficient) FILTER(WHERE score IS NOT NULL),0) AS average
 FROM rows GROUP BY subject ORDER BY max(day) DESC,subject
), page AS (
 SELECT * FROM rows WHERE (?4='' OR subject=?4) AND (?6='' OR (day,id)<(?5,?6)) ORDER BY day DESC,id DESC LIMIT ?7
)
SELECT json_object('total',count(*),'graded',count(score),
 'average',sum(score*20.0*coefficient/maximum)/nullif(sum(coefficient) FILTER(WHERE score IS NOT NULL),0),
 'subjects',json((SELECT json_group_array(json_object('subject',subject,'total',total,'graded',graded,'average',average)) FROM grouped)),
 'items',json((SELECT json_group_array(json_object('id',id,'assessmentId',assessment,'classGroupId',class,'title',title,'kind',kind,
 'subject',subject,'date',day,'score',score,'outOf',maximum,'coefficient',coefficient)) FROM page))
) AS doc FROM rows
