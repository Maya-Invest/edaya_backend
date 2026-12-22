# School imports

## Prepare a file

Create a batch for the academic year and download the template for each record type. Use the [template catalog](../data/catalogs/import-templates.json) to check version 2 column names and aliases. Keep one table per file, with headers on the first row. Each upload is limited to 5 MiB. The latest revisions of all files in a batch can contain up to 10,000 data rows combined.

XLSX templates show examples in cell prompts. Enter data starting on row 2. Keep identifiers and phone numbers as text to preserve leading zeros. CSV files must use UTF-8. The reader accepts semicolons, commas or tabs. Quote a field containing the delimiter, including a semicolon-separated list of references.

This short student file assumes the class exists in the selected year or is included in the batch.

```csv
source_id;identifier;first_name;last_name;class_name;enrollment_effective_date
school-481;00123;Aya;Kouamé;6ème 1;2026-09-15
```

For registration alone, omit the class and enrollment date. For an enrollment or transfer, supply the effective date on the row or set a default on the batch. Use ISO dates such as `2026-09-15`.

- Leave `row_id` blank for new rows. Keep it when correcting an uploaded row.
- Keep the exported `target_id` to identify an existing record. Use a stable, distinct `source_id` per record type if the source system has its own keys.
- Leave `on_existing` empty to inherit the batch setting. Use `S` to skip, `M` to merge or `O` to overwrite where the type allows it. Omit columns you want to leave untouched. Overwrite can clear nullable fields.

## Review and correct

1. Upload each file and save its `fileId`. Validate the batch and inspect row counts and issues. A `validated` batch can contain blocked rows. Confirmation requires at least one pending row and can apply just the ready subset.
2. For an ambiguous reference, use the returned resolution key unchanged with the candidate and resolution operations. Alternatively, correct the reference in the file. Check that supplied IDs and names point to the same record.
3. Download the correction report for that file. Use `_source_file`, `_source_row`, `_outcome` and `_issues` to locate errors. Edit the data columns and preserve the row IDs. Upload the complete corrected file with its original `fileId`. Omitted unfinished rows are cancelled. Repeating the current upload reuses its revision. Restoring earlier contents creates a new revision.
4. Validate again and confirm with the exact revision and preview digest reviewed. If the preview is stale, validate and review again. Replaying the same approved revision and digest returns the current batch without starting a second job.
5. Poll status while the batch is `running`. The worker rechecks permissions, dependencies, capacity and reviewed data. Each row commits independently except for complete guardian relationship replacements, which commit as a group. Cancellation leaves committed changes in place.
6. Inspect counts even after `completed`. Correct blocked rows or use retry to revalidate after resolving an external problem. Retry is unavailable while the batch is running. Review and confirm the new preview to run pending work. Previously committed rows with matching input digests retain their results.

### Background execution

Confirmation arms a recovery alarm before the transaction. A successful commit schedules an immediate school alarm again, before notification work. This covers a slow confirmation that outlives the first alarm. Clients can poll status without repeating confirmation.

Each school alarm processes up to 100 import steps. The worker checks a 100 ms elapsed-time budget between transactions, so a slow step or an indivisible group can finish before yielding. The step cap still applies if the clock does not advance. Productive turns that reach either limit request another alarm after 20 ms. A rollback without a recorded outcome retains the one-second retry delay. An idle import requests no alarm.

While any batch is running, dashboard and directory queries that need a fresh analytics snapshot read directly at the school. The school checks the caller's policy and permissions against committed data. Existing leases still require invalidation before a conflicting change can commit. After the last batch stops, normal analytics subscriptions resume from the last installed version.

An analytics query can also fall back once to the school if dispatch to the analytics object fails. The original identity, actor and selectors travel with that request. An explicit denial is final. Commands never use this fallback.

## Local verification

Run the workflow, file format and SQL cost checks from the repository root.

```sh
cargo test --locked -p edaya-tests --test sqlite imports::
cargo test --locked -p edaya-formats --test imports
cargo test --locked -p edaya-tests --test query_cost imports::
```

The [query cost test](../testing/backend/tests/query_cost/imports.rs) compares two reads of the same 256-row file with 255 rows completed. In a local run, loading every row took 1,290 SQLite VM instructions. Selecting the same next row through the pending index took 50. These counts measure SQL work for row selection alone. The worker still checks permissions and reviewed data before saving a result.

Two partial indexes cover pending rows by type and pending placements by class. Applying the school schema builds them once on existing databases. A capacity conflict still triggers a full cohort review to block competing placements together.

### Local Worker benchmark

Run `cargo xtask benchmark --imports` to build the release fixture Worker and import 1,000, 5,000 and 10,000 synthetic students over HTTP. Each size uses a fresh demo school on port 14982. Two CSV files split the rows 60/40. Each batch includes 48 placements across four existing classes. Other students are registered without a class. The benchmark checks final outcomes, unique target IDs, enrollment counts and the change in the school's student count.

Results go to `.local/bench/imports.json`. Compare `serverConfirmToCompleteMs` (the batch timestamps at confirmation and completion) with `observedAfterConfirmMs` (from the confirmation response to the first completed status read, polling every three seconds). These intervals overlap. `totalMs` covers batch creation through the final detail read, including upload, validation, confirmation and polling. Worker startup, authentication, user review and spreadsheet corrections are excluded.

Two consecutive runs on macOS arm64 without concurrent builds gave these ranges. Use them as a local reference only. With compilation running concurrently, the 5,000-student batch took 31.62 seconds on the server.

| Students | Server confirmation to completion | Completion observed after confirmation response | Creation through final detail |
| ---: | ---: | ---: | ---: |
| 1,000 | 1.41–1.48 s | 3.02–3.04 s | 3.79–3.99 s |
| 5,000 | 7.31–7.37 s | 9.92–9.99 s | 12.74–12.86 s |
| 10,000 | 18.79–19.73 s | 20.89–20.95 s | 26.59–26.80 s |

### Native SQLite benchmark

The opt-in release benchmark registers 100, 1,000, 5,000 and 10,000 students in separate in-memory SQLite databases. It measures submission of parsed rows, validation and confirmation, and worker execution through completion. It verifies both the final counters and stored records. Timings exclude file parsing, class placement, network calls and Worker scheduling.

```sh
cargo test --locked --release -p edaya-tests --features local-fixtures --test sqlite benchmark_student_import_execution -- --ignored --nocapture
```

Three runs of the same release binary on macOS arm64 with Rust 1.92.0 gave the following total times. Use these as a local reference only. Host load can substantially affect elapsed time.

| Students | Median | Range |
| ---: | ---: | ---: |
| 100 | 39 ms | 38–64 ms |
| 1,000 | 385 ms | 281–551 ms |
| 5,000 | 1.47 s | 1.42–1.59 s |
| 10,000 | 3.18 s | 3.01–3.42 s |
