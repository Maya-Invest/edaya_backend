-- Child lookups for referential integrity. An update to a JSON record can
-- recompute its generated parent ID, even when that ID stays the same.
-- Keep optional relationships sparse. A null reference has no parent.

-- academic_periods
CREATE INDEX IF NOT EXISTS dashboard_events_by_period ON dashboard_events(period) WHERE period IS NOT NULL;
CREATE INDEX IF NOT EXISTS dashboard_reports_by_period ON dashboard_reports(period);
CREATE INDEX IF NOT EXISTS report_cards_by_period ON report_cards(period,student);

-- assessment_events
CREATE INDEX IF NOT EXISTS resource_allocations_by_assessment ON resource_allocations(assessment) WHERE assessment IS NOT NULL;
CREATE INDEX IF NOT EXISTS staff_assignments_by_assessment ON staff_assignments(assessment) WHERE assessment IS NOT NULL;

-- class_subjects
CREATE INDEX IF NOT EXISTS schedules_by_offering ON schedules(offering);
CREATE INDEX IF NOT EXISTS staff_assignments_by_offering ON staff_assignments(offering) WHERE offering IS NOT NULL;
CREATE INDEX IF NOT EXISTS subject_enrollments_by_offering ON subject_enrollments(offering);
CREATE INDEX IF NOT EXISTS teacher_assignments_by_offering ON teacher_assignments(offering) WHERE offering IS NOT NULL;

-- classes
CREATE INDEX IF NOT EXISTS dashboard_grading_by_class ON dashboard_grading(class);
CREATE INDEX IF NOT EXISTS dashboard_incidents_by_class ON dashboard_incidents(class) WHERE class IS NOT NULL;
CREATE INDEX IF NOT EXISTS family_feedback_open_by_class ON family_feedback_open(class);
CREATE INDEX IF NOT EXISTS feedback_targets_by_class ON feedback_targets(class);
CREATE INDEX IF NOT EXISTS resource_allocations_by_class ON resource_allocations(class) WHERE class IS NOT NULL;
CREATE INDEX IF NOT EXISTS staff_assignments_by_class ON staff_assignments(class) WHERE class IS NOT NULL;
CREATE INDEX IF NOT EXISTS teacher_assignments_by_class ON teacher_assignments(class) WHERE class IS NOT NULL;
CREATE INDEX IF NOT EXISTS teacher_corrections_by_class ON teacher_corrections(class,workflow);

-- fee_catalog
CREATE INDEX IF NOT EXISTS fee_enrollments_by_fee ON fee_enrollments(fee,student,id);

-- fee_charges
CREATE INDEX IF NOT EXISTS fee_allocations_by_charge ON fee_allocations(charge);

-- feedback_forms
CREATE INDEX IF NOT EXISTS feedback_rounds_by_template ON feedback_rounds(template);

-- feedback_targets
CREATE INDEX IF NOT EXISTS feedback_comment_audit_by_target ON feedback_comment_audit(target);

-- lessons
CREATE INDEX IF NOT EXISTS incidents_by_lesson ON incidents(lesson) WHERE lesson IS NOT NULL;
CREATE INDEX IF NOT EXISTS resource_allocations_by_lesson ON resource_allocations(lesson) WHERE lesson IS NOT NULL;
CREATE INDEX IF NOT EXISTS staff_assignments_by_lesson ON staff_assignments(lesson) WHERE lesson IS NOT NULL;

-- permission_profiles
CREATE INDEX IF NOT EXISTS permission_bindings_by_profile ON permission_bindings(profile);

-- report_cards
CREATE INDEX IF NOT EXISTS report_replacements_by_report ON report_replacements(report);

-- students
CREATE INDEX IF NOT EXISTS applied_discipline_by_student ON applied_discipline(student);
CREATE INDEX IF NOT EXISTS dashboard_dues_by_student ON dashboard_dues(student,year);
CREATE INDEX IF NOT EXISTS dashboard_grading_by_student ON dashboard_grading(student);
CREATE INDEX IF NOT EXISTS dashboard_reports_by_student ON dashboard_reports(student,period);
CREATE INDEX IF NOT EXISTS fee_accounts_by_student ON fee_accounts(student,year);
CREATE INDEX IF NOT EXISTS fee_charges_by_student ON fee_charges(student,year);
CREATE INDEX IF NOT EXISTS fee_enrollments_by_student ON fee_enrollments(student,year);
CREATE INDEX IF NOT EXISTS feedback_slots_by_student ON feedback_slots(student);

-- subjects
CREATE INDEX IF NOT EXISTS class_subjects_by_subject ON class_subjects(subject);

-- years
CREATE INDEX IF NOT EXISTS academic_periods_by_year ON academic_periods(year);
CREATE INDEX IF NOT EXISTS classes_by_year ON classes(year);
CREATE INDEX IF NOT EXISTS dashboard_dues_by_year ON dashboard_dues(year);
CREATE INDEX IF NOT EXISTS family_marks_by_year ON family_marks(year);
CREATE INDEX IF NOT EXISTS family_papers_by_year ON family_papers(year);
CREATE INDEX IF NOT EXISTS fee_catalog_by_year ON fee_catalog(year,id);
CREATE INDEX IF NOT EXISTS fee_enrollments_by_year ON fee_enrollments(year,id);
CREATE INDEX IF NOT EXISTS period_definitions_by_year ON period_definitions(year);
CREATE INDEX IF NOT EXISTS permission_assignments_by_year ON permission_assignments(year);
CREATE INDEX IF NOT EXISTS permission_bindings_by_year ON permission_bindings(year);
CREATE INDEX IF NOT EXISTS permission_defaults_by_year ON permission_defaults(year);
CREATE INDEX IF NOT EXISTS permission_manuals_by_year ON permission_manuals(year);
CREATE INDEX IF NOT EXISTS staff_assignments_by_year ON staff_assignments(year,id);
CREATE INDEX IF NOT EXISTS student_annual_profiles_by_year ON student_annual_profiles(year);
CREATE INDEX IF NOT EXISTS subjects_by_year ON subjects(year);
CREATE INDEX IF NOT EXISTS teacher_absences_by_year ON teacher_absences(year);
CREATE INDEX IF NOT EXISTS teacher_annual_profiles_by_year ON teacher_annual_profiles(year);
CREATE INDEX IF NOT EXISTS teacher_assignments_by_year ON teacher_assignments(year);
