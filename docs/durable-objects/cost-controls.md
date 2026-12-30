# Proposal to prevent Durable Object cost spikes

**Decision requested** — Keep the thread-only Conversation design. Before opening production traffic, require a repeatable cost test, a large-inbox staging test and a way to pause new thread creation independently. Approve the thresholds below as initial engineering targets, subject to staging results.

**Status** — Proposed for the backend, release engineering and operations teams. The thread-only design is already in the repository. The additional safeguards below are proposed work.

## Why this matters

The [simulator](cost.md) compares two designs under identical traffic. Both scenarios use 100 schools, 1,500 students per school, five retained school years and 60.39 million public calls a month.

| Monthly scenario | New threads | Previous design | Current design | Estimated cost avoided |
|---|---:|---:|---:|---:|
| Baseline | 19,800 | $5,909.95 | $72.65 | $5,837.30 |
| Announcement | 162,820 | $52,011.98 | $167.80 | $51,844.18 |

**SQLite writes explain most of the difference.** In Announcement, modeled write charges fall from $51,106 to $89. The preset assumes four deliveries per active account-day and 10% extra attempts. It increases inbox and conversation traffic independently. A delivery does not automatically create a conversation.

The previous design copied school records into every new thread. At the largest measured roster, opening a thread cost 285,184 writes across all objects. The new path costs **310 writes** across Conversation (33), School (85) and SchoolNotifications (192). A warm read adds two authorization calls and five writes in SchoolNotifications. Both are included in the new estimate.

These are local simulations of DO charges. They exclude the shared $5 plan, Worker execution, Queues, R2, provider fees and taxes. The previous design is a hypothetical comparison. Neither figure is a production invoice or spending cap.

## 1. Prevent the original regression

**Backend and release engineering · Before launch**

Keep participants, notes, read positions and command records in [Conversation](../../apps/cloudflare/src/runtime/conversation.rs). Keep current school permissions and relationships in SchoolNotifications. Preserve the [pending authorization and revocation protocol](implementation.md#w8--conversations), including on retries. Recover only the requested thread. Never fall back to a school snapshot when authorization fails.

Add a check to the [release tests](../../tooling/xtask/src/cutover.rs) that profiles the candidate Worker against all six roster fixtures. Compare fresh results to the reviewed reference before updating any fixture. A checked-in snapshot alone cannot detect a regression in the Worker.

| Standard one-message fixture | Measured today | Proposed release check |
|---|---:|---:|
| New Conversation database | 249,856 bytes | At most 320 KiB |
| Writes inside Conversation | 33 | At most 50 |
| Writes across all objects for a second opening | 310–311 | At most 400 |
| Warm detail read across all objects | 4 calls, 5 writes | At most 5 calls and 8 writes |
| School roster or permission rows copied to Conversation | 0 | Zero in every run |

Use the same short messages, recipients and warm shared databases as the [profiler](../../tooling/cloudflare/do-cost/storage-snapshot.mjs). The ceilings allow modest overhead. Also fail if varying only the roster increases thread bytes or local writes by more than 5%. Report cold initialization separately. These limits apply to the fixture, not to the lifetime size of a conversation.

## 2. Bound the work in shared databases

**Backend · Test before launch, fix any unbounded path before rollout**

The [snapshot implementation](../../crates/adapters/sqlite/src/partition/reference/selection.rs) tracks changes by table. A single reply can cause a later SchoolNotifications or SchoolAnalytics refresh to fetch a whole changed table. Unchanged rows can avoid rewrites while still costing reads, transfer and processing time. The six roster tests hold message history fixed.

1. Seed the same school with 100, 1,000 and 10,000 threads, ten notes each. Repeat an opening, reply, read marker and inbox refresh. Measure nested calls, rows read and written, bytes transferred and p95 latency. Include the next inbox and analytics refresh in the measurement.
2. If routine refresh work grows with unrelated history, send changed thread IDs, notes and read positions in ordered batches. Persist a cursor per consumer, deduplicate retries and represent removals explicitly. Repair gaps from a bounded replay or a paged rebuild. Keep full rebuilds out of routine requests.
3. Require a one-thread edit to refresh only affected records in steady state. Compare unread counts, search, ordering and recipients with a clean rebuild. Test duplicate delivery, interruption, concurrent replies, teacher removal and suspension. Block release on stale access, duplicate notices or lost messages.

The financial risk extends beyond Conversation. Adding 1,000 writes to SchoolNotifications per opening raises Announcement from **$167.80 to $346.80** in the model, even if Conversation stays at 33 writes.

## 3. Detect and contain a spike

**Operations and backend · Before launch**

- Record aggregate counts by operation and object class for attempts, successful openings, SQLite reads and writes, stored bytes, retries, queue age and pending authorization age. Keep message bodies, credentials and personal identifiers out of telemetry. Reconcile modeled totals with hosted staging usage over the same interval.
- Start with a warning when the rolling 15-minute average exceeds 400 writes per successful opening across all receivers. Page the on-call engineer above 800 for two consecutive windows. Require at least 100 openings per window and alert separately on failed attempts or repeated retries. Validate these proposed thresholds against real recipient counts in staging.
- Add a per-school switch for both start commands. When a spike is confirmed, pause new openings for the affected school, preserve existing reads, replies, revocations and pending delivery, and return a retryable response with backoff. Preserve request IDs and allow known retries to retrieve committed receipts after a fresh access check.
- Rehearse the switch in staging. Resume one school after the cause is fixed, outstanding work drains and two consecutive windows return below the warning threshold. At low volume, use a controlled synthetic replay. Roll back only to a compatible thread-only build. Never restore roster replication as a recovery measure.

## 4. Validate the budget beyond the first month

**Product and engineering · Before expanding rollout**

| Risk | Proposed action | Evidence needed |
|---|---|---|
| Retained threads accumulate | Carry each month's ending count into the next month. Include replies, indexes and retained delivery events. Agree on retention and recovery requirements before deleting data. | Twelve-month storage forecast with long and short threads. |
| Rollover and report publication | Measure actual changed rows and refresh frequency. Coalesce redundant refreshes and use incremental updates where needed. | Replace the assumed refresh costs behind the $2,273.60 rollover and $1,312.58 publication scenarios. |
| Attendance bursts and delivery retries | Profile full classes and actual queue consumers. Skip unchanged attendance rows, deduplicate attempts and bound retry batches. | Compare cost per submitted class and per delivered notice, plus backlog recovery after a burst. |

For scale, repeating Announcement every month with no removals gives **$257.40 in month 12** when only the count of existing threads changes. This sensitivity check holds message history and other usage fixed. It illustrates why $167.80 should not become a permanent monthly budget.

## Release decision

Run the [candidate profiling commands](cost.md#refresh-the-local-snapshot), preserve the [historical comparison](../../tooling/cloudflare/do-cost/replicated.json) and attach the fresh counters and scenario exports to the release review. Run the existing [Worker tests](../../tooling/cloudflare/annual-test.mjs) alongside the large-inbox and pause/resume tests. Use fresh production namespaces as planned. Older development databases can retain obsolete tables and need a separate inventory before any cleanup.

Proceed with a limited rollout once the checks pass and the team has reviewed the hosted measurements. Hold expansion if cost grows with unrelated school history, access checks fail or the team cannot isolate a spike.
