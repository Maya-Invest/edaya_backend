use edaya_school::ports::school_life::IncidentEntity;

pub(super) fn allowed(entity: IncidentEntity) -> &'static [&'static str] {
    match entity {
        IncidentEntity::Incidents => &[
            "id",
            "schoolId",
            "title",
            "description",
            "date",
            "kind",
            "reporterId",
            "classGroupId",
            "lessonSessionId",
            "status",
            "resolutionNotes",
            "resolvedAt",
            "resolvedByStaffId",
            "createdAt",
            "updatedAt",
        ],
        IncidentEntity::Involvements => &[
            "id",
            "incidentId",
            "studentId",
            "role",
            "notes",
            "createdAt",
        ],
        IncidentEntity::Applied => &[
            "id",
            "schoolId",
            "incidentId",
            "studentId",
            "disciplinaryActionId",
            "assignedByStaffId",
            "startsAt",
            "endsAt",
            "status",
            "notes",
            "createdAt",
            "updatedAt",
        ],
    }
}
