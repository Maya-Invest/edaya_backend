//! Published curriculum and the canonical registration submitted for reservation.
use super::{Command, Dataset, Error, Result, SchoolId, Submission};
use edaya_school::domain::onboarding::{Draft, Registration, Roles, ci, curriculum::Selection};
use serde_json::Value;

fn published() -> Result<Value> {
    serde_json::from_str(include_str!("../../../../data/catalogs/onboarding.json"))
        .map_err(|_| Error::Storage)
}
pub fn choices(country: Option<&str>) -> Result<Value> {
    Ok(if country.is_none_or(ci) {
        published()?["choices"].take()
    } else {
        Value::Array(vec![])
    })
}
pub fn templates(country: Option<&str>) -> Result<(&'static str, Value)> {
    let country = country.unwrap_or_default().trim().to_lowercase();
    if ci(&country) || country.contains("ivoire") {
        Ok(("CI", published()?["templates"].take()))
    } else {
        Ok(("FR", Value::Array(vec![])))
    }
}
pub fn roles() -> Result<Roles> {
    serde_json::from_value(published()?["roles"].take()).map_err(|_| Error::Storage)
}
pub fn dataset(reference: Option<(&str, &str)>) -> Result<Value> {
    let row = published()?["dataset"].take();
    if let Some((id, version)) = reference
        && (row["id"] != id || row["version"] != version)
    {
        return Err(Error::Conflict(
            "UNKNOWN_ONBOARDING_DATASET",
            "Unknown onboarding dataset".into(),
        ));
    }
    Ok(row)
}
pub fn resolve(
    snapshot: Option<Dataset>,
    reference: Option<(&str, &str)>,
    levels: &Selection,
) -> Result<Dataset> {
    let ds = match (snapshot, reference) {
        (Some(_), Some(_)) => return Err(Error::Invalid("Supply one canonical dataset")),
        (Some(ds), None) => ds,
        (None, reference) => {
            let reference = reference.map(|(id, version)| (id.trim(), version));
            if let Some((id, version)) = reference
                && (id.is_empty()
                    || version.split('.').count() != 3
                    || version.split('.').any(|s| s.parse::<u32>().is_err()))
            {
                return Err(Error::Invalid("Invalid dataset reference"));
            }
            serde_json::from_value(dataset(reference)?).map_err(|_| Error::Storage)?
        }
    };
    ds.validate()?;
    ds.resolve(levels)?;
    Ok(ds)
}

pub fn wizard_step(step: Option<u64>) -> Result<()> {
    if step.is_some_and(|n| !(1..=4).contains(&n)) {
        return Err(Error::Invalid("Invalid wizard step"));
    }
    Ok(())
}

pub struct Provision {
    pub school: SchoolId,
    pub registration: Registration,
    pub invitation: Option<String>,
    pub owner_identifier: Option<String>,
    pub draft: Draft,
    pub snapshot: Option<Dataset>,
    pub reference: Option<(String, String)>,
}
impl Provision {
    pub fn submission(self) -> Result<Submission> {
        let mut registration = self.registration;
        registration.id = Some(self.school);
        registration.creation_invitation_id = self.invitation;
        registration.owner_identifier = self.owner_identifier;
        registration.owner_staff_id = None;
        registration.owner_email = None;
        registration.owner_first_name = None;
        registration.owner_last_name = None;
        let snapshot = self.snapshot.is_some();
        let dataset = resolve(
            self.snapshot,
            self.reference
                .as_ref()
                .map(|(id, v)| (id.as_str(), v.as_str())),
            &self.draft.levels,
        )?;
        Submission::normalized(
            Command {
                registration,
                draft: Some(self.draft),
            },
            Some(dataset),
            snapshot,
        )
    }
}
