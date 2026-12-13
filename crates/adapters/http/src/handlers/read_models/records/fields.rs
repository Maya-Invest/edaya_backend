use super::INVALID;
use edaya_school::{domain::Result, ports::read_models::Collection};

const COMMON: &[&str] = &["id", "status", "createdAt"];
const STUDENTS: &[&str] = &[
    "schoolId",
    "firstName",
    "lastName",
    "identifier",
    "globalIdentifier",
    "gender",
    "birthDate",
    "enrollmentDate",
    "subjectId",
    "photoAttachmentId",
    "sourceFullName",
    "nationality",
    "placeOfBirth",
];
const PLACEMENTS: &[&str] = &[
    "classGroupId",
    "studentId",
    "academicYearId",
    "enrolledAt",
    "endedAt",
    "endReason",
    "progressionDecision",
    "previousEnrollmentId",
    "closedBy",
];

pub(super) fn field(name: &str, collection: Collection) -> Result<&'static str> {
    let additional: &[&str] = match collection {
        Collection::Invitations => &[
            "schoolId",
            "targetId",
            "kind",
            "deliveryStatus",
            "contactChannel",
            "createdByStaffId",
            "expiresAt",
            "lastSentAt",
            "acceptedAt",
            "acceptedSubjectId",
        ],
        Collection::Marks => &[
            "schoolId",
            "studentId",
            "sheetId",
            "justificationStatus",
            "createdBy",
            "correctedByStaffId",
            "correctedAt",
            "justifiedAt",
            "justifiedByStaffId",
            "updatedAt",
        ],
        Collection::Sheets => &[
            "schoolId",
            "classGroupId",
            "lessonSessionId",
            "date",
            "kind",
            "submittedBy",
            "submittedAt",
            "updatedAt",
        ],
        Collection::Students => STUDENTS,
        Collection::Enrollments => PLACEMENTS,
        Collection::Guardians => &[
            "schoolId",
            "firstName",
            "lastName",
            "identifier",
            "subjectId",
            "phone",
            "email",
            "hasAccess",
        ],
        Collection::Links => &[
            "schoolId",
            "guardianId",
            "studentId",
            "relationship",
            "isPrimary",
            "isBillingContact",
            "legalGuardian",
            "canPickup",
            "receivesAcademicReports",
            "receivesAttendanceAlerts",
        ],
    };
    COMMON
        .iter()
        .chain(additional)
        .copied()
        .find(|k| *k == name)
        .ok_or(INVALID)
}
