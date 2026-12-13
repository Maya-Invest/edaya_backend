use crate::{
    Sql, Store,
    common::{digest, encode},
};
use edaya_school::{
    domain::{
        academics::catalog::StaffMember,
        onboarding::claims::{Decision, Transfer},
        *,
    },
    ports::onboarding::Ownership,
};

impl<D: Sql> Ownership for Store<D> {
    fn ownership_receipt(&self, t: &Transfer) -> Result<Option<Decision>> {
        let existing:Option<(String,Decision)>=self.query("SELECT json_array(digest,json(decision)) AS doc FROM ownership_receipts WHERE subject=? AND request_id=?",&[t.command.subject_id.as_str(),&t.command.request_id])?.pop();
        let Some((hash, result)) = existing else {
            return Ok(None);
        };
        if hash != digest(&t.command)? {
            return Ok(Some(Decision::Unavailable));
        }
        Ok(Some(result))
    }
    fn store_receipt(&self, t: &Transfer, result: Decision) -> Result<()> {
        self.0.execute(
            "INSERT INTO ownership_receipts VALUES(?,?,?,?)",
            &[
                &t.command.request_id,
                t.command.subject_id.as_str(),
                &digest(&t.command)?,
                &encode(&result)?,
            ],
        )
    }
    fn save_owner(&self, school: &School, member: &StaffMember) -> Result<()> {
        let profile = Profile {
            kind: Kind::Staff,
            actor_id: member.id.clone(),
            school_id: school.id.clone(),
            subject_id: member.subject_id.clone().ok_or(Error::Storage)?,
            grants: vec![],
        };
        self.0.execute(
            "INSERT OR IGNORE INTO profiles(doc) VALUES(?)",
            &[&encode(&profile)?],
        )?;
        self.0
            .execute("UPDATE school SET doc=? WHERE slot=1", &[&encode(school)?])
    }
    fn actor_id(&self) -> Result<ActorId> {
        ActorId::new(&uuid::Uuid::new_v4().to_string())
    }
}
