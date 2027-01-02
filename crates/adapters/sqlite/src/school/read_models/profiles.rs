use super::records::{scope_json, visible};
use crate::{Sql, Store, common::encode, school::search::plain};
use edaya_school::domain::{people::family::Guardian, *};

use edaya_school::domain::read_models::directory::{
    ClassScope, Direction, GuardianSort, Guardians, words,
};
use edaya_school::ports::read_models::{Collection, MetricsScope, ProfileReads, Selection};
use serde_json::json;

pub(in crate::school) fn save_guardian(db: &impl Sql, g: &Guardian, update: bool) -> Result<()> {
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
        let words = words(&q.q);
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
            encode(&words)?,
            children,
            q.limit.unwrap_or(50).to_string(),
            q.offset.unwrap_or_default().to_string(),
        ];
        let args = values.each_ref().map(String::as_str);
        let sql = format!(
            include_str!("sql/guardian_directory.sql"),
            links = visible(Collection::Links),
            children = visible(Collection::Students).replace("?1", "?3"),
            guardians = source,
            key = plain("r.search_key", &words),
            order = order,
        );
        self.query(&sql, &args)?.pop().ok_or(Error::Storage)
    }

    fn metrics(
        &self,
        id: &StudentId,
        scope: Option<&ClassScope>,
        access: MetricsScope,
    ) -> Result<(f64, Option<f64>)> {
        let input = json!({
            "grades": access.grades,
            "attendance": access.attendance,
            "class": scope.map(|s| &s.class_group_id),
            "period": scope.map(|s| &s.period_id)
        })
        .to_string();
        self.query(
            include_str!("sql/profile_metrics.sql"),
            &[id.as_str(), &input],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
}
