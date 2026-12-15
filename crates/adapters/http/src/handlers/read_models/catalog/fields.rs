//! Fields available to catalog filtering and ordering.

pub(super) const MESSAGE_DELIVERIES: &[&str] = &[
    "id",
    "title",
    "body",
    "subjectId",
    "recipientId",
    "recipientKind",
    "eventKey",
    "sourceKey",
    "announcementId",
    "schoolId",
    "status",
    "createdAt",
    "sentAt",
    "readAt",
    "updatedAt",
];

pub(super) const LESSON_SESSIONS: &[&str] = &[
    "id",
    "schoolId",
    "classGroupId",
    "classSubjectId",
    "scheduleId",
    "startsAt",
    "endsAt",
    "displayLabel",
    "status",
    "timetableGenerated",
    "isException",
    "createdAt",
];

pub(super) const TEACHERS: &[&str] = &[
    "id",
    "schoolId",
    "firstName",
    "lastName",
    "email",
    "phone",
    "identifier",
    "subjectId",
    "isActive",
    "createdAt",
];

pub(super) const TEACHER_ASSIGNMENTS: &[&str] = &[
    "id",
    "teacherId",
    "academicYearId",
    "kind",
    "status",
    "classGroupId",
    "classSubjectId",
    "startsAt",
    "endsAt",
    "createdAt",
];

pub(super) const CLASS_SUBJECTS: &[&str] =
    &["id", "subjectId", "classGroupId", "isOffered", "createdAt"];

pub(super) const SUBJECTS: &[&str] = &[
    "id",
    "schoolId",
    "gradeLevelId",
    "academicYearId",
    "isOptional",
    "name",
    "shortName",
    "categoryId",
    "disciplineId",
    "reportModuleId",
    "createdAt",
];

pub(super) const STAFF_MEMBERS: &[&str] = &[
    "id",
    "schoolId",
    "firstName",
    "lastName",
    "email",
    "phone",
    "identifier",
    "subjectId",
    "accountKind",
    "isActive",
    "profileRole",
    "createdAt",
];

pub(super) const STAFF_ASSIGNMENTS: &[&str] = &[
    "id",
    "staffId",
    "academicYearId",
    "responsibility",
    "classGroupId",
    "classSubjectId",
    "lessonSessionId",
    "assessmentId",
    "createdAt",
];

pub(super) const ACADEMIC_PERIODS: &[&str] = &[
    "id",
    "schoolId",
    "name",
    "academicYearId",
    "type",
    "isPublished",
    "startDate",
    "endDate",
    "createdAt",
    "shortName",
];

pub(super) const PERIOD_DEFINITIONS: &[&str] = &[
    "id",
    "schoolId",
    "name",
    "academicYearId",
    "dayOfWeek",
    "isBreak",
    "isTeachingSlot",
    "startTime",
    "endTime",
    "createdAt",
    "shortName",
];

pub(super) const GRADE_LEVELS: &[&str] = &["id", "schoolId", "name"];

pub(super) const CLASS_GROUPS: &[&str] = &[
    "homeroomStaffId",
    "id",
    "schoolId",
    "name",
    "academicYearId",
    "gradeLevelId",
    "attendanceMode",
];

pub(super) const SCHOOLS: &[&str] = &["id", "name"];

pub(super) const ACADEMIC_YEARS: &[&str] = &[
    "id",
    "schoolId",
    "name",
    "status",
    "shortName",
    "startDate",
    "endDate",
    "createdAt",
];
