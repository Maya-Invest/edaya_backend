# EDaya adapters

The [application](../application) owns the sequence of steps between transactions. The [crypto adapter](crypto) implements entropy and signing for Identity and secure invitation handling for both School and Platform. The [native driver](sqlite-native/src/lib.rs) scopes a store to one synchronous transaction. The [native application tests](../../testing/application) use separate connections for separate owners.

The HTTP handlers and school SQLite repositories follow the [17 school groups](../core/README.md#school-groups) and include a separate platform boundary. Start with the group that owns the use case. Choose the database by where the data lives. File conversions have their own structure because many groups use the same formats.

## Platform

The [Platform core](../core/README.md#platform-groups) owns cross-school policy, operator administration, support and integrations. It has its own [domain](../core/platform/src/domain), [ports](../core/platform/src/ports) and [services](../core/platform/src/services).

- Put platform endpoints in [HTTP platform handlers](http/src/handlers/platform). The [school-facing handlers](http/src/handlers/platform/school.rs) cover capabilities, manager verification, preferences and support. The [school router](http/src/router.rs) checks the selected school first. [School](../core/school/src/services/access/support.rs) verifies manager authority. [Platform](../core/platform/src/services/support.rs) checks what the manager may do with a support case.
- Put cross-school records and incoming changes in the [platform database](sqlite/src/platform). Use [school/platform](sqlite/src/school/platform) for changes a school records locally before synchronization. The database that owns the transaction determines which directory to use.

## Following an enrollment

1. The [school router](http/src/router.rs) selects the session and checks the school policy. It directs `POST /core/commands/enroll-student` to the [placement handler](http/src/handlers/enrollment/placement.rs).
2. The handler normalizes dates and calls the [complete enrollment command](../core/school/src/services/enrollment/mod.rs). It applies placement, billing and notification writes together. The [core](../core/README.md#following-an-enrollment) owns the rules.
3. The [enrollment ports](../core/school/src/ports/enrollment.rs) are implemented in [placement](sqlite/src/school/enrollment/placement.rs) and [participation](sqlite/src/school/enrollment/participation.rs). Both use the transaction supplied by the host.

## Imports

The [HTTP router](http/src/handlers/imports/mod.rs) matches import requests after session and school policy checks. The [application](../application/src/imports.rs) authorizes uploads before parsing, stores the original file and submits the normalized table through [Worker ports](../../apps/cloudflare/src/runtime/imports.rs). The two internal messages have no public route. The [school service](../core/school/src/services/imports) owns authorization, identity resolution, validation, approval and execution.

| Operation | HTTP or formats | SQLite |
| --- | --- | --- |
| Upload a file or replace a revision | [Upload envelope](http/src/handlers/imports/upload.rs), [CSV](formats/src/tabular/csv.rs), [XLSX](formats/src/tabular/xlsx/reader.rs) and [table normalization](formats/src/tabular/table.rs) | [Batch and file records](sqlite/src/school/imports/batches.rs) and [row writes](sqlite/src/school/imports/rows.rs) |
| Browse history and poll progress | [Batch requests](http/src/handlers/imports/batches.rs) | [History cursor](sqlite/src/school/imports/sql/history.sql) and [row summaries](sqlite/src/school/imports/sql/summaries.sql) |
| Review, resolve and confirm | [Review requests](http/src/handlers/imports/review.rs) | [Source identities and completed outcomes](sqlite/src/school/imports/identities.rs) |
| Download templates, corrections or exports | [Download envelope](http/src/handlers/imports/downloads.rs) and [workbook writer](formats/src/tabular/xlsx/writer.rs) | [Year scopes, export pages and related records](sqlite/src/school/imports/records.rs) |

The [import port](../core/school/src/ports/imports.rs) separates full rows from the fields needed for status and history. All three views share [target and reference checks](../core/school/src/services/imports/queries.rs). History orders by creation time and ID, applies the cursor and limit, then hides inaccessible batches. Export pages fetch one extra record to decide whether to emit a cursor.

The SQLite adapter groups up to 128 entries per statement. Row writes split earlier at 256 KiB and keep an oversized individual row intact. All chunks use the host transaction. Progress advances once per nonempty save. Review reuses a completed outcome only when both the row ID and input digest match. Execution still commits one operation or dependent collection at a time.

Run these checks from the workspace root.

```sh
cargo test --locked -p edaya-tests --test query_cost --test sqlite imports:: -- --nocapture --test-threads=1
cargo test --locked -p edaya-formats --test imports
cargo bench --locked -p edaya-formats --bench imports
```

The [database tests](../../testing/backend/tests/query_cost/imports.rs) count driver calls and SQLite VM instructions. The [format benchmark](formats/benches/imports.rs) times parsing and serializing 10,000 CSV rows and 2,000 XLSX rows separately. Input construction, storage and network calls are excluded.

## Documents

The [HTTP router](http/src/handlers/documents/mod.rs) dispatches issuance and file requests after session and school policy checks. The [document service](../core/school/src/services/documents) owns permissions, state transitions and the facts captured for rendering. Its [ports](../core/school/src/ports/documents.rs) distinguish public document summaries from full render packets.

| Operation | HTTP | SQLite or formats |
| --- | --- | --- |
| Request a batch, retry, correct or void | [Issuance](http/src/handlers/documents/issuance.rs) | [Numbering, receipts and packet writes](sqlite/src/school/documents/issuance.rs) |
| Filter issuance history | [History](http/src/handlers/documents/history.rs) | [Bound query filters](sqlite/src/school/documents/history.rs) |
| Page through a child's papers | [Family cursors](http/src/handlers/documents/papers.rs) | [Ready papers by student, year and ID](sqlite/src/school/documents/sql/family_papers.sql) |
| Grant a single download or bundle | [Transfers](http/src/handlers/documents/files/transfers.rs) | [Attachment lookup](sqlite/src/school/documents/files.rs) |
| Upload an asset or review a portrait | [Uploads](http/src/handlers/documents/files/uploads.rs) and [photos](http/src/handlers/documents/files/photos.rs) | [File and submission records](sqlite/src/school/documents/files.rs) |
| Render an issuance | [Worker rendering](../../apps/cloudflare/src/runtime/documents.rs) | [Job selection](sqlite/src/school/documents/sql/next_job.sql), [layout](formats/src/print/layout.rs) and [templates](formats/src/print/templates) |

History keeps issuance order. Family pages use ascending document IDs and request one extra row to decide whether to return a cursor. The write transaction maintains `family_papers` when a document becomes ready, is superseded or is voided. The [query service](../core/school/src/services/documents/queries.rs) checks each document and file in a bundle, preserving request order and duplicate IDs. The render queue selects the oldest eligible job across new requests and expired leases.

Run `cargo test --locked -p edaya-tests --test query_cost --test sqlite documents:: -- --nocapture --test-threads=1` for [query costs](../../testing/backend/tests/query_cost/documents.rs), [family pages and bundles](../../testing/backend/tests/sqlite/documents.rs) and [issuance recovery](../../testing/backend/tests/sqlite/documents/issuance.rs). Run `cargo bench --locked -p edaya-formats --bench documents` for [HTML rendering measurements](formats/benches/documents.rs). The benchmark reports median render time, HTML length and output buffer capacity. It excludes input construction and PDF conversion.

## Read models

The [school router](http/src/router.rs) checks the session and school policy first. The [read handlers](http/src/handlers/read_models/mod.rs) resolve directory, profile, overview and home routes. They handle entity reads after specialized routes have had their turn. Staff can query attendance records and sheets through the generic record API. Teachers and families keep their own list handlers.

| Operation | HTTP | SQLite |
| --- | --- | --- |
| Load the dashboard or app shell | [Overview](http/src/handlers/read_models/dashboard.rs) and [shell](http/src/handlers/read_models/shell.rs) | [School snapshot](sqlite/src/school/read_models/sql/dashboard.sql) and [counts](sqlite/src/school/read_models/shell.rs) |
| List students and class members | [Directory](http/src/handlers/read_models/directory.rs) | [Visibility and filters](sqlite/src/school/read_models/sql/matching_students.sql) and [student page](sqlite/src/school/read_models/sql/student_directory.sql) |
| Read profiles and list guardians | [Profiles](http/src/handlers/read_models/profiles.rs) | [Guardian page](sqlite/src/school/read_models/sql/guardian_directory.sql) and [student metrics](sqlite/src/school/read_models/sql/profile_metrics.sql) |
| Load guardian home | [Home](http/src/handlers/read_models/home.rs) | [Highlights](sqlite/src/school/read_models/sql/highlights.sql) and [timetable](sqlite/src/school/read_models/sql/timetable.sql) |
| Filter records or browse a catalog | [Record filters](http/src/handlers/read_models/records/filters.rs) and [catalog](http/src/handlers/read_models/catalog.rs) | [Scoped record queries](sqlite/src/school/read_models/records.rs) and the repository for each catalog resource |

The [school services](../core/school/src/services/read_models) determine visibility. Apply that scope before counting, ordering and paging. The [student directory](sqlite/src/school/read_models/directory.rs) can page by roster, name or status before loading metrics. Class, average and attendance sorts need the derived values for every match. Only fixed expressions from typed sort options enter SQL. Bind request values as parameters.

The timetable looks up lessons and explicitly timed assessments within the school day. An assessment without its own time inherits the time of its linked lesson in the same class. Enrollment, participation and historical evidence still determine which events a child sees.

The [read indexes](sqlite/src/school/schema/read_models.sql) are created when a school database opens. Run `cargo test --locked -p edaya-tests --test query_cost read_models:: -- --nocapture --test-threads=1` to measure [SQLite reads and VM instructions](../../testing/backend/tests/query_cost/read_models.rs) with 300 students and [4,000 unrelated rows per historical source](../../testing/backend/tests/query_cost/history.sql).

## Communications

The [communications router](http/src/handlers/communications/mod.rs) matches the HTTP method and path after the school session check. Each handler parses its own inputs and calls a [school service](../core/school/src/services/communications).

| Operation | HTTP | SQLite |
| --- | --- | --- |
| Draft, target, publish or archive a notice | [Announcements](http/src/handlers/communications/announcements.rs) | [Announcement records and deliveries](sqlite/src/school/communications/announcements.rs) |
| Change contacts or preview templates | [Settings](http/src/handlers/communications/settings.rs) | [Templates and language preferences](sqlite/src/school/communications/announcements.rs) |
| Find contacts, read threads and post messages | [Conversations](http/src/handlers/communications/conversation.rs) | [Thread reads and writes](sqlite/src/school/communications/conversation.rs) |

The [audience rules](sqlite/src/school/communications/sql/audience.sql) match active [accounts](sqlite/src/school/communications/sql/accounts.sql) and the current [class roster](sqlite/src/school/communications/sql/roster.sql) to announcement targets. Publication reads recipients with their language preferences and queues one copy per profile. Personal reads and the final check before sending select one profile first. Overlapping targets remain visible, and each announcement appears once in the catalog.

Conversation counts, lists and individual reads share [thread visibility and unread status](sqlite/src/school/communications/sql/threads.sql). The repository selects the guardian, teacher or staff scope before [School](../core/school/src/domain/access/authorization/conversation.rs) checks the actions available on each thread.

Run `cargo test --locked -p edaya-tests --test sqlite --test query_cost communications:: -- --nocapture` for [workflow tests](../../testing/backend/tests/sqlite/communications) and [query measurements](../../testing/backend/tests/query_cost/communications.rs).

## Notifications

| Operation | HTTP | SQLite |
| --- | --- | --- |
| List personal messages or mark one read | [Inbox and cursors](http/src/handlers/notifications/inbox.rs) | [School inbox](sqlite/src/school/notifications/inbox.rs) |
| Inspect deliveries as staff or a platform operator | [Inspection responses](http/src/handlers/notifications/inspection.rs) | [Shared delivery lookup](sqlite/src/common/delivery.rs) |
| Register or remove an installation | [Push devices](http/src/handlers/notifications/devices.rs) | [School devices](sqlite/src/school/notifications/devices.rs) |
| Change preferences or verify a contact | [Messaging](http/src/handlers/notifications/messaging.rs) | [Platform messaging](sqlite/src/platform/messaging.rs) |

School and Platform authorize inspection separately. The shared renderer receives the contact details each caller may see. The personal inbox excludes conversation messages and uses the delivery ID to break ties between identical timestamps.

After a school write, [pending notices](sqlite/src/school/notifications/sql/pending.sql) reads up to 64 events per source in one call. [Dispatch](sqlite/src/school/notifications/dispatch.rs) selects the next delivery by deadline. [Replication](sqlite/src/school/platform/projection.rs) reads up to 16 changes with their current delivery records before advancing the platform watermark.

The [school indexes](sqlite/src/school/schema/notifications.sql) support unread counts and deadline ordering. Run `cargo test --locked -p edaya-tests --test query_cost notification_reads -- --nocapture` to measure SQLite instructions and read counts on the [4,000-delivery fixture](../../testing/backend/tests/query_cost/notifications.rs).

## HTTP

Keep the public entrypoints in [lib.rs](http/src/lib.rs). Put route-specific input types and response mapping with their [handlers](http/src/handlers). Keep route precedence visible in the router, especially for attendance paths shared by staff, teachers and families.

| Concern | Location |
| --- | --- |
| Request envelope, body decoding and store requirements | [Request](http/src/request.rs) and [context](http/src/context.rs) |
| Response serialization and status codes | [Response](http/src/response.rs) and [errors](http/src/error.rs) |
| Bearer tokens, invitation secrets and signed file links | [Security](http/src/security) |
| Entity mutations, filtering, permissions, row formatting and caching | [Shared transport code](http/src/shared) |

## SQLite

The [native](sqlite-native) and [Durable Object](sqlite-do) drivers implement the same [SQL interface](sqlite/src/common/executor.rs). Keep repository queries in the group that implements the port. Store larger SQL files next to that group, as in [directory reads](sqlite/src/school/read_models/sql).

| Source schema | Responsibilities |
| --- | --- |
| [Identity](sqlite/src/identity) | Account state, sessions and the Identifier lookup records |
| [Platform](sqlite/src/platform) | Tenant administration, admissions, Account preferences and DeliveryLimiter reservations |
| [School](sqlite/src/school) | School, SchoolYear, SchoolFinance, SchoolNotifications, Conversation and SchoolAnalytics repositories |

The [schema builder](sqlite/build.rs) assigns the tables to [ten runtime classes](../../docs/durable-objects/implementation.md). The [partition adapter](sqlite/src/partition) adds the local coordination tables, replicated references, table revisions and delivery receipts. The source schemas also support the original native fixture loader.

The [school schema](sqlite/src/school/schema/mod.rs) lists fragments in initialization order. School and platform share the [language and delivery definitions](sqlite/src/common/schema). Keep synthetic [demo data](sqlite/src/fixtures) behind the `demo-history` feature.

When changing a query or adding an index, run the [SQL plan and cost checks](../../docs/sql-performance.md). They cover generated filters, foreign-key lookups, deep cursors and populated histories. The guide also records the storage cost measured during the audit.

## Formats

- [Tabular data](formats/src/tabular) shares limits and table normalization across CSV and XLSX. Workbook cells, reading and writing live in [xlsx](formats/src/tabular/xlsx).
- [Print](formats/src/print) shares the page layout and formatting helpers. Add a renderer to the appropriate [template family](formats/src/print/templates) and register the key in [the template match](formats/src/print/templates/mod.rs). The [catalog test](formats/tests/templates.rs) exercises every published template and locale.

## Local checks

Run these from the workspace root.

```sh
cargo test --locked -p edaya-formats -p edaya-http -p edaya-sqlite --all-features
cargo test --locked -p edaya-tests --test core_layers --test sql_plans --test query_cost --test sqlite
```
