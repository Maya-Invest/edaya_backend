CREATE TABLE IF NOT EXISTS fee_catalog(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id)
);
CREATE TABLE IF NOT EXISTS fee_enrollments(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    fee TEXT GENERATED ALWAYS AS (doc->>'$.catalogServiceId') STORED NOT NULL REFERENCES fee_catalog(id)
);
CREATE TABLE IF NOT EXISTS fee_charges(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    enrollment TEXT GENERATED ALWAYS AS (doc->>'$.enrollmentId') STORED NOT NULL REFERENCES fee_enrollments(id)
);
CREATE TABLE IF NOT EXISTS fee_accounts(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id)
);
CREATE TABLE IF NOT EXISTS fee_payments(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id),
    account TEXT GENERATED ALWAYS AS (doc->>'$.accountId') STORED NOT NULL REFERENCES fee_accounts(id)
);
CREATE TABLE IF NOT EXISTS fee_entries(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    account TEXT GENERATED ALWAYS AS (doc->>'$.accountId') STORED NOT NULL REFERENCES fee_accounts(id)
);
CREATE TABLE IF NOT EXISTS fee_allocations(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    account TEXT GENERATED ALWAYS AS (doc->>'$.accountId') STORED NOT NULL REFERENCES fee_accounts(id),
    charge TEXT GENERATED ALWAYS AS (doc->>'$.chargeId') STORED NOT NULL REFERENCES fee_charges(id)
);
CREATE TABLE IF NOT EXISTS fee_runs(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    fee TEXT GENERATED ALWAYS AS (doc->>'$.catalogServiceId') STORED NOT NULL REFERENCES fee_catalog(id)
);
CREATE TABLE IF NOT EXISTS placement_statuses(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS student_annual_profiles(
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    id TEXT GENERATED ALWAYS AS (doc->>'$.id') STORED NOT NULL UNIQUE,
    student TEXT GENERATED ALWAYS AS (doc->>'$.studentId') STORED NOT NULL REFERENCES students(id),
    year TEXT GENERATED ALWAYS AS (doc->>'$.academicYearId') STORED NOT NULL REFERENCES years(id)
);
CREATE UNIQUE INDEX IF NOT EXISTS student_annual ON student_annual_profiles(student,year);
CREATE UNIQUE INDEX IF NOT EXISTS active_fee ON fee_enrollments(fee,student) WHERE doc->>'$.status'='active';
CREATE UNIQUE INDEX IF NOT EXISTS one_charge ON fee_charges(enrollment);
CREATE INDEX IF NOT EXISTS student_charges ON fee_charges(year,student);
CREATE UNIQUE INDEX IF NOT EXISTS student_account ON fee_accounts(year,student);
CREATE UNIQUE INDEX IF NOT EXISTS payment_reference ON fee_payments(year,(doc->>'$.reference'));
CREATE UNIQUE INDEX IF NOT EXISTS reversed_settlement ON fee_allocations((doc->>'$.reversesAllocationId'));
CREATE UNIQUE INDEX IF NOT EXISTS one_ledger_post ON fee_entries(account,(doc->>'$.sourceKind'),(doc->>'$.sourceId'));
CREATE INDEX IF NOT EXISTS account_allocations ON fee_allocations(account);
CREATE INDEX IF NOT EXISTS account_payments ON fee_payments(account);
CREATE INDEX IF NOT EXISTS fee_history ON fee_runs(fee);

CREATE INDEX IF NOT EXISTS active_fee_runs ON fee_runs(doc->>'$.status')
    WHERE doc->>'$.status'='running' OR doc->>'$.status'='pending';
CREATE INDEX IF NOT EXISTS annual_by_placement_status ON student_annual_profiles(doc->>'$.placementStatusId')
    WHERE doc->>'$.placementStatusId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS allocations_by_payment ON fee_allocations(doc->>'$.causedByPaymentId')
    WHERE doc->>'$.causedByPaymentId' IS NOT NULL;
CREATE INDEX IF NOT EXISTS matching_fee_rules ON fee_catalog(doc->>'$.autoBilling.mode')
    WHERE doc->>'$.autoBilling.mode'='matching';
