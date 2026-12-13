use crate::school::read_models::records;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Error, Result, SheetId, StudentId};

use edaya_school::domain::school_life::{attendance::Record, register::*};
use edaya_school::ports::{read_models::YearScopes, school_life::Register};

impl<D: Sql> Register for Store<D> {
    fn history_page(&self, q: &Page, marks: &YearScopes, labels: &YearScopes) -> Result<History> {
        let (at, id) = q
            .after
            .as_ref()
            .map(|(order, id)| (order.as_str(), id.as_str()))
            .unwrap_or_default();
        self.query("WITH events AS (
            SELECT m.id,m.doc->>'$.status' AS status,s.kind,
            substr(coalesce(l.doc->>'$.startsAt',s.day),1,10) AS date,substr(l.doc->>'$.startsAt',12,5) AS time,
            l.doc->>'$.displayLabel' AS label FROM attendance_marks m JOIN attendance_sheets s ON s.id=m.sheet
            JOIN classes c ON c.id=s.class LEFT JOIN lessons l ON l.id=s.doc->>'$.lessonSessionId' AND l.class=c.id AND
            EXISTS(SELECT 1 FROM json_each(?3) g WHERE g.value->>'$.id'=c.year AND (g.value->>'$.all' OR c.id IN(SELECT value FROM json_each(g.value,'$.classes'))))
            WHERE m.student=?1 AND EXISTS(SELECT 1 FROM json_each(?2) g WHERE g.value->>'$.id'=c.year AND (g.value->>'$.all'
            OR m.student IN(SELECT value FROM json_each(g.value,'$.ids')) OR c.id IN(SELECT value FROM json_each(g.value,'$.classes'))))
        ), page AS (
            SELECT * FROM events WHERE ?4='' OR (date||coalesce(time,''),id)<(?4,?5)
            ORDER BY date||coalesce(time,'') DESC,id DESC LIMIT ?6
        )
        SELECT json_object('present',count(*) FILTER(WHERE status='present'),'late',count(*) FILTER(WHERE status='late'),
            'absent',count(*) FILTER(WHERE status='absent'),'items',json((SELECT json_group_array(json_object('id',id,'status',status,'date',date,'eventKind',kind,'label',label,'time',time)) FROM page))) AS doc FROM events",
            &[q.student.as_str(),&encode(&records::year_grants(marks))?,&encode(&records::year_grants(labels))?,at,id,&(q.limit+1).to_string()])?.pop().ok_or(Error::Storage)
    }
    fn sheet_mark(&self, id: &SheetId, student: &StudentId) -> Result<Record> {
        self.query(
            "SELECT doc FROM attendance_marks WHERE sheet=? AND student=?",
            &[id.as_str(), student.as_str()],
        )?
        .pop()
        .ok_or(Error::Forbidden)
    }
    fn justify(&self, row: &Record) -> Result<()> {
        self.0.execute(
            "UPDATE attendance_marks SET doc=? WHERE id=?",
            &[&encode(row)?, &row.id],
        )
    }
}
