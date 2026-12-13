use super::*;
use crate::domain::imports::{Batch, ImportKind, violation};

pub fn session(a: &Actor) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    if !a.school_grant("WORKSPACE_ACCESS") {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn owns(a: &Actor, b: &Batch) -> bool {
    let p = a.profile();
    b.school_id == p.school_id
        && b.created_by_staff_id == p.actor_id
        && b.created_by_subject_id == p.subject_id
}
pub fn owner(a: &Actor, b: &Batch) -> Result<()> {
    session(a)?;
    if !owns(a, b) {
        return Err(violation("IMPORT_BATCH_OWNER_REQUIRED"));
    }
    Ok(())
}
pub fn read(a: &Actor, key: &str) -> Result<()> {
    session(a)?;
    let allowed: &[&str] = match key {
        "academicDisciplines" => &[
            "ACADEMIC_CATALOG_READ",
            "ACADEMIC_CATALOG_MANAGE",
            "ACADEMIC_PROGRAM_READ",
            "ACADEMIC_PROGRAM_MANAGE",
            "STAFF_READ",
            "ACCESS_CONTROL_READ",
            "ACCESS_CONTROL_MANAGE",
        ],
        "placementStatuses" => &[
            "ACADEMIC_CATALOG_READ",
            "ACADEMIC_CATALOG_MANAGE",
            "STUDENT_READ",
            "STUDENT_MANAGE",
        ],
        "classGroups" | "gradeLevels" => {
            &["SCHOOL_STRUCTURE_READ", "SCHOOL_CONFIGURE", "CLASS_READ"]
        }
        "subjects" | "classSubjects" | "subjectCategories" | "subjectMatters" => {
            &["ACADEMIC_PROGRAM_READ", "ACADEMIC_PROGRAM_MANAGE"]
        }
        "students" | "studentAcademicYearProfiles" => &["STUDENT_READ", "STUDENT_MANAGE"],
        "guardians" | "guardianLinks" => &["PARENT_READ", "PARENT_MANAGE"],
        "staffMembers" => &["STAFF_READ", "STAFF_MANAGE"],
        "teachers" | "teacherAcademicYearProfiles" | "teacherAssignments" => {
            &["STAFF_READ", "ACCESS_CONTROL_READ", "ACCESS_CONTROL_MANAGE"]
        }
        "catalogServices" => &[
            "FINANCIAL_CONFIG_READ",
            "FINANCIAL_CATALOG_MANAGE",
            "PAYMENT_RECORD",
        ],
        "studentServiceEnrollments" | "payments" | "studentYearAccounts" | "studentCharges" => {
            &["PAYMENT_READ", "PAYMENT_RECORD"]
        }
        "enrollments" => &["ENROLLMENT_READ", "ENROLLMENT_MANAGE"],
        _ => return Err(Error::Forbidden),
    };
    if !allowed.iter().any(|key| a.school_grant(key)) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn write(a: &Actor, k: ImportKind) -> Result<()> {
    use ImportKind::*;
    read(a, k.name())?;
    let allowed: &[&str] = match k {
        AcademicDisciplines | PlacementStatuses => &["ACADEMIC_CATALOG_MANAGE"],
        Classes => &["SCHOOL_CONFIGURE"],
        Subjects | ClassOfferings | Chapters => &["ACADEMIC_PROGRAM_MANAGE"],
        Students => &["STUDENT_CREATE", "STUDENT_MANAGE"],
        Guardians | GuardianRelationships => &["PARENT_MANAGE"],
        Teachers | TeacherAssignments => &["ACCESS_CONTROL_MANAGE"],
        Staff => &["STAFF_MANAGE"],
        Billing | Payments => &["PAYMENT_RECORD"],
    };
    if !allowed.iter().any(|key| a.school_grant(key)) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
