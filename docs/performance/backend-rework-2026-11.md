# Backend rework performance pass (2026-11-29)

## Benchmarks

`bun run test:benchmarks` in `tooling/integration-tests`: local native PostgreSQL, one disposable database per dataset, `ANALYZE` after loading, one cold call per size. These numbers show query shape and local behaviour, not production latency. All 10 benchmark tests pass.

### Dashboard overview

| Students | Classes | Reference queries | Projection queries | Reference ms | Projection ms |
|---:|---:|---:|---:|---:|---:|
| 30 | 1 | 14 | 1 | 35.5 | 41.8 |
| 300 | 10 | 14 | 1 | 49.9 | 50.7 |
| 3,000 | 100 | 14 | 1 | 175.2 | 88.4 |

The projection is the production path; the reference calculator is kept in `package/domain-service/tests/support` only as the comparison. Same shape as the earlier [remediation benchmark](./backend-remediation-benchmarks.md).

### Student directory and subject enrolment

The student-directory benchmark (first read, fresh and conditional reads, search) and the compulsory subject-enrolment persistence benchmark ran green; conditional re-reads of the directory stay at about 5 ms for 30 pupils. Their JSON evidence is written next to `EDAYA_BENCHMARK_OUTPUT` when the suite runs.

## Per-item reads batched on request paths

Counted from the code, per call:

| Path | Before | After |
| --- | --- | --- |
| Corrections inbox page (`teacher-corrections-workflow.ts`, list) | 4 reads per row (author teacher, author staff, class, pupils): up to 400 for a page of 100 | 4 reads per page |
| Logbook correction apply and detail (curriculum items) | 1 read per item (2 in the detail view) | 1 batched read (2 in the detail view) |
| Attendance-recorded notification | 1 pupil read per notified record, 1 guardian read per link | 1 batched pupil read, 1 batched guardian read per pupil |
| Incident-recorded notification | 1 guardian read per link | 1 batched read per pupil |
| Notification recipients by pupil | 1 read per pupil | 1 batched read |
| Report module assignment | 1 subject read per assignment | 1 batched read |
| Due-assessment scan (cron) | 1 class read per due assessment | 1 batched read |
| Privileged-TOTP sign-in check | Up to 3 sequential reads, then up to 3 sequential reads per school membership | 3 reads together, then memberships checked in parallel |

Batched reads use `findByIds` or `$in` filters through `loadInBatches`, so very large id lists are still split into bounded chunks.

## Left sequential on purpose

Loops that write, or whose reads depend on the previous iteration's write, keep their order: finance settlements (`applySettlements`), subject-enrolment persistence and reconciliation, permission grant planning, cron and durable-work runners, and the managed-entity batch save hooks.

## Not measured

There is no native benchmark yet for the attendance call, report-card aggregation or sign-in. The changes above are justified by query counts, not timings. Adding those benchmarks follows the dashboard pattern: seed with SQL, wrap the repositories in a counting proxy, time one cold call per size.
