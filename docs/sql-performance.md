# SQL performance checks

Run from the Rust workspace root. The tests create in-memory databases. The optional report contains statement templates and query plans with no bound account or school data.

```sh
cargo test --locked -p edaya-tests --test sql_plans --test query_cost --test migrations --test sqlite
EDAYA_SQL_PLAN_REPORT="$PWD/target/sql-plans.tsv" cargo test --locked -p edaya-tests --test sql_plans -- --nocapture
cargo test --locked -p edaya-tests --test query_cost -- --nocapture --test-threads=1
cargo xtask verify
```

## What the checks cover

- The [inventory](../testing/backend/tests/sql_plans/inventory.rs) reads Rust literals, included SQL and concatenated statements from the SQLite adapter and Worker. The [template expansions](../testing/backend/tests/sql_plans/templates.rs) enumerate closed sets of table names, including demo resets. All SQL files under these source trees must be included.
- The [driver tests](../testing/backend/tests/sql_plans/generated.rs) call the actual ports for filter combinations, roles, directory sorts, imports and cursor variants. For the records endpoint they exercise equality and both sort directions for each field allowed by HTTP, plus representative nested expressions. Arbitrarily nested filters, input values and page sizes have no finite exhaustive enumeration.
- The [plan test](../testing/backend/tests/sql_plans.rs) prepares each distinct statement per database against its real schema with foreign keys enabled. The [review rules](../testing/backend/tests/sql_plans/review.rs) reject unexpected filtered scans, automatic indexes outside known intermediate results and full-list sorts. Each line of the report contains database, origin, SQL and plan steps. At the time of this audit there were 1,479 school, 681 platform and 7 identity statements and variants.
- [Reference checks](../testing/backend/tests/query_cost/references.rs) also explain a delete for each parent table. This caught 53 school and 3 platform child scans inside foreign-key enforcement. All now use indexed lookups.
- [Cost tests](../testing/backend/tests/query_cost.rs) use SQLite's VM instruction counter with populated histories. They catch expensive index walks even when the plan says `SEARCH`. A new index can change join order in seemingly unrelated reads. Run the whole suite when changing the schema.

## School request budgets

Run `cargo test --locked -p edaya-tests --test query_cost requests:: -- --nocapture --test-threads=1`. Each [fixture](../testing/backend/tests/query_cost/requests) checks the complete dispatch response before checking the cost. Output columns are request, fixture size, document calls, targeted calls, returned rows, VM instructions and targeted rows. The targeted columns are subsets of the corresponding totals. They identify enrollment history for billing, fee tables for payment, incidents, feedback tallies and assessment marks by SQL fragment. Keep each fragment and its expected call count in sync with the query it identifies.

A fresh meter wraps the School SQLite driver for each request, including store opening, authorization and dispatch. It counts calls to `Sql::documents`, rows returned to Rust (one JSON aggregate still counts as one row), and SQLite `VmStep` instructions for those statements. It rejects writes. It excludes fixture setup, Platform policy lookup, transaction boundaries, statement preparation, Rust CPU and memory, serialization outside SQLite, Worker routing, replication, network and provider costs. Neither rows visited inside SQLite nor elapsed time are measured.

The initial limits capture the existing costs at four sizes per request. Calls and returned rows have no extra allowance. VM limits allow roughly 10% for planner variation. A fixed lookup can cross its row limit without making any extra calls. Tighten the relevant fixture when improving its query.

### Incident entities

The [incident fixture](../testing/backend/tests/query_cost/requests/incident.rs) grows from 1 to 1,000 visible incidents at a fixed number of classes. A one-row page or count for incidents, involvements or applied actions uses six calls and returns nine rows including access checks. Counts and tied sorts still visit matching rows in SQLite. The point lookup has a separate fixed instruction budget.

A nonempty `title.$contains` filter needs Unicode lowercasing. SQLite's `lower()` handles only ASCII, so the adapter also reads distinct non-ASCII titles within the same authorized scope and checks them in Rust. Nested terms share that read. The title fixture has one such title and uses seven calls and ten rows. Each additional distinct visible non-ASCII title adds one returned string for these searches. SQLite still selects the requested documents and applies the offset, limit or count.

## Interpreting a plan

A whole catalog, unfiltered total, substring search, report aggregate or arbitrary sort may need every eligible row. Some settings contain arrays that require inspecting their members. Ordered queue reads can start at the head and stop at the requested limit. SQLite also reports scans of bound JSON lists, intermediate pages and materialized aggregates. Check the input to each step before changing the query.

Preserve access checks, null and empty filters, date boundaries, stable ordering and cursor ties. Compare instants using `julianday` when offsets can differ. Retain the API's stored timestamp ordering where it is part of the cursor. For ordered pages, test both the first page and a deep cursor against populated history.

## Local measurements

The following native results compare the original and revised queries on the same synthetic cases. Units are VM instructions per operation. The scheduling and administration fixtures include 4,096 unrelated history rows per source.

| Operation | Before | After |
| --- | ---: | ---: |
| Update one student with unrelated child rows | 74,029 | 369 |
| Delete an unused year | 12,384 | 134 |
| Count current sessions for one account | 61,495 | 45 |
| Read the usage window | 65,680 | 135 |
| Read one school's activity | 61,538 | 69 |
| Read one school's retryable job page | 53,543 | 260 |
| Count retryable jobs | 32,899 | 147 |
| Read a lesson or assessment window after the archive | 49,166 | 15 |
| Check an idle billing queue | 24,586 | 45 |
| Read a late logbook page | 69,710 | 89 |
| Read a late incident page | 45,078 | 35 |

Two additional local comparisons used the pre-change checkout and populated fixtures. The old and new job and activity queries produced identical results for 768 cases across the 192 predicate combinations. For the three platform language triggers, inserting a preference, joining a school and changing a preference used 72, 66 and 117 instructions in the small fixture. With 4,096 unrelated memberships and preferences those writes used 73, 66 and 118 instructions.

### Index costs

The schemas install indexes with `CREATE INDEX IF NOT EXISTS`. A populated object pays the initial build cost when it next applies the schema. Existing rows, foreign keys and integrity checks were verified after applying the schema twice. These are local SQLite 3.55 measurements of used pages before and after upgrading populated fixtures. The last column estimates the change in VM instructions to **populate a fresh database** with the same fixture, sampled every 100 instructions.

| Fixture | Before (KiB) | Upgraded (KiB) | Fixture insert cost |
| --- | ---: | ---: | ---: |
| School with references, documents and photos | 8,732 | 9,812 | +14% |
| School with 4,000 deliveries and queue entries | 4,512 | 5,384 | +21% |
| Platform with audit, usage and job histories | 1,660 | 2,512 | +47% |
| Identity with session history | 428 | 432 | +5% |

The platform fixture is especially index-heavy. Removing timestamp and ID from the four audit filter indexes increased the combined cost of four populated 25-row page reads from about 1,140 to 113,470 instructions. Recheck this tradeoff with representative production distributions before rollout. Local instruction and storage measurements do not predict production latency or billing.
