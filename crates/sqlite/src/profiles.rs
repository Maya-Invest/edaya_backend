use super::records::{scope_json, visible};
use super::*;
use edaya_application::{
    profiles::{MetricsScope, ProfileReads},
    records::{Collection, Selection},
};
use edaya_domain::directory::{ClassScope, Direction, GuardianSort, Guardians};
use serde_json::json;

pub(super) fn save_guardian(db: &impl Sql, g: &Guardian, update: bool) -> Result<()> {
    let key = format!(
        "{} {} {} {} {}",
        g.first_name,
        g.last_name,
        g.email.as_deref().unwrap_or(""),
        g.phone.as_deref().unwrap_or(""),
        g.alternative_phone.as_deref().unwrap_or("")
    )
    .to_lowercase();
    let sql = if update {
        "UPDATE guardians SET doc=?1, search_key=?2 WHERE id=(?1->>'$.id')"
    } else {
        "INSERT INTO guardians(doc,search_key) VALUES(?,?)"
    };
    db.execute(sql, &[&encode(g)?, &key])
}

impl<D: Sql> ProfileReads for Store<D> {
    fn guardian_page(
        &self,
        q: &Guardians,
        access: &Selection,
        students: Option<&Selection>,
    ) -> Result<(u64, Vec<Guardian>)> {
        let dir = if q.sort_dir == Direction::Desc {
            "DESC"
        } else {
            "ASC"
        };
        let source = visible(Collection::Guardians);
        let scope = scope_json(access).to_string();
        let search = q.q.trim().to_lowercase();
        let matches = format!("{source} AND instr(r.search_key,?2)>0");
        let total: u64 = self
            .query(
                &format!("SELECT CAST(count(*) AS TEXT) AS doc FROM {matches}"),
                &[&scope, &search],
            )?
            .pop()
            .ok_or(Error::Storage)?;
        let offset = q.offset.unwrap_or(0);
        if u64::from(offset) >= total {
            return Ok((total, vec![]));
        }
        let name = "lower(r.doc->>'$.firstName'||' '||(r.doc->>'$.lastName'))";
        let order = match q.sort {
            GuardianSort::Roster => "r.doc->>'$.lastName',r.doc->>'$.firstName',r.id".into(),
            GuardianSort::Name => format!("{name} {dir},r.id"),
            GuardianSort::Phone => format!("coalesce(r.doc->>'$.phone','') {dir},{name},r.id"),
            GuardianSort::Relation => format!(
                "coalesce((SELECT lower(l.doc->>'$.relationship') FROM links l WHERE l.guardian=r.id ORDER BY l.doc->>'$.isPrimary' DESC,l.id LIMIT 1),'legal guardian') {dir},{name},r.id"
            ),
            GuardianSort::Students => format!(
                "coalesce((SELECT s.name_key FROM links l JOIN children s ON s.id=l.student WHERE l.guardian=r.id ORDER BY l.id LIMIT 1),'') {dir},{name},r.id"
            ),
        };
        let children = students.map(scope_json).unwrap_or_default().to_string();
        let values = [
            scope,
            search,
            children,
            q.limit.unwrap_or(50).to_string(),
            offset.to_string(),
        ];
        let args = values.each_ref().map(String::as_str);
        let sql = format!(
            "WITH links AS (SELECT r.* FROM {}),children AS (SELECT r.id,r.name_key FROM {})
            SELECT r.doc AS doc FROM {matches} ORDER BY {order} LIMIT ?4 OFFSET ?5",
            visible(Collection::Links),
            visible(Collection::Students).replace("?1", "?3")
        );
        Ok((total, self.query(&sql, &args)?))
    }
    fn metrics(
        &self,
        id: &StudentId,
        scope: Option<&ClassScope>,
        access: MetricsScope,
    ) -> Result<(f64, Option<f64>)> {
        let input=json!({"grades":access.grades,"attendance":access.attendance,"class":scope.map(|s|&s.class_group_id),"period":scope.map(|s|&s.period_id)}).to_string();
        self.query("SELECT json_array(
            (SELECT coalesce(round(sum(r.score*20.0/(CASE WHEN r.max_score>0 THEN r.max_score ELSE 20 END)*r.coefficient)
                 /nullif(sum(r.coefficient),0),2),0) FROM grade_scores r JOIN dashboard_grading g USING(assessment,student)
             WHERE r.student=?1 AND g.class IN (SELECT value FROM json_each(?2,'$.grades'))
                AND (?2->>'$.class' IS NULL OR (g.class=?2->>'$.class' AND g.period=?2->>'$.period'))),
            (SELECT round(100.0*avg(m.doc->>'$.status' IN ('present','late')),1) FROM attendance_marks m
             JOIN attendance_sheets a ON a.id=m.sheet WHERE m.student=?1 AND a.class IN (SELECT value FROM json_each(?2,'$.attendance')))
        ) AS doc",&[id.as_str(),&input])?.pop().ok_or(Error::Storage)
    }
}
