# Standalone client integration

The tests ran locally on 12 December 2026 against the standalone Rust Worker. The client versions were frontend `19b01af5` with the three production changes below and mobile `ec389fa`. See [baseline.json](baseline.json) for the contract and client revisions.

**All 24 web suites and all three mobile suites have passing results.** The six baseline groups passed 555 of 555 checks in one invocation. Completing the web registry required a separate student profile rerun.

| Group | Result | Evidence |
| --- | --- | --- |
| Web admin | 15/15 | Admin browser journeys |
| Staff onboarding | 29/29 | Login and onboarding scenes |
| Staff QA matrix | 390/390 | Zero failures or inapplicable rows |
| Mobile API | 46/46 | Mobile integration runner |
| Guardian | 40/40 | Mobile integration runner |
| Teacher | 35/35 | Mobile integration runner |
| Phone availability | 6/6 | English and French |
| Demo | 83/83 | Zero skipped checks |
| Focused web suites | 19/19 | Includes the student profile rerun |

## Execution and retries

The final `bun run check:v1` built the Worker and staged fresh client copies. All 121 mobile checks and the mobile evidence validator passed. The frontend passed 23 of 24 suites, including the full staff matrix with one built-in sign-in retry. The student profile fixture server timed out during startup before Playwright opened the browser. The coverage check reported the failed suite and `check:v1` exited nonzero.

The unchanged `bun run test:integration:student-profile` suite passed on its first rerun. The web app's `bun run test:integration:coverage` command then passed all three catalog checks and validated the complete results locally. All 24 completed suite records have source fingerprint `420291f0e7e75101a05265783a6cb612a826b52d2c7f91570c66f8dad262091f`. The registry and the rerun have distinct execution IDs. The combined result does not establish a single green invocation of `check:v1`.

Earlier runs showed intermittent timing failures in the school year switcher, shared design and guardian profile fixtures, and in Guardian document and menu loading and Teacher login. These cases all passed during the final full run. The client timeouts and assertions stayed unchanged.

## Frontend fixes

With the unmodified frontend at `19b01af5`, 22 of 24 browser suites had a passing result across runs. Three production files in the frontend changed to resolve two failures and an intermittent setup issue. The integration tests, fixtures, assertions and coverage requirements in both clients stayed unchanged.

- `apps/webapp/src/routes/login/login-capabilities.ts` checks API health when sign-in method discovery fails. The availability test interrupts discovery in the browser before it reaches the Worker. Email stays usable when the API is reachable, while phone and public registration still require explicit capability data. All six availability scenarios passed.
- `apps/webapp/src/routes/(app)/school/staff/staff-page.svelte.ts` keeps the selected staff member separate from the search results. A refresh after reordering profiles can therefore keep the accountant's permissions open even when the search excludes that person. The page checks the selection against the current academic scope, refreshes it on invalidation and handles canceled background requests. The permission profiles suite passed with the default directory query and with `VITE_DIRECTORY_QUERIES=false`.
- `apps/webapp/src/lib/components/layout/AcademicYearSelector.svelte` displays the current school's selected year when the academic catalog resolves. Previously the dashboard could show a valid year while the sidebar still showed a loading state. This interrupted the setup for later scenarios. Changing the active year still requires the shell to be ready.

The web app's unit tests passed 1,342 checks. Svelte and TypeScript checks passed, and ESLint passed for the three modified files.

## Changes verified in Rust

- Identity and school selection support invitations and teacher sign-in before the staff browser has selected a school. Requests without selection headers require a unique eligible profile. Explicit actor and school headers still undergo normal validation.
- Staff with school-wide access management can link an unbound profile. Attaching a different subject or linking the same subject to two profiles of one kind fails. The school publishes membership changes through the existing durable queue.
- Teacher assignment reads now include the offering’s class. Attendance and timetables honor the actor’s assignments and guardian links. Staff can read report modules and authorized document history through entity endpoints.
- Family feedback follows five-minute opening ticks. An earlier unrelated alarm no longer starts the campaign immediately after scheduling.

## How the run was isolated

Onboarding used 18 invitation verifications. With shared state the educator's invitation in the staff matrix exceeded the limit of 20 verifications per 10 minutes from a single IP. The Rust browser runner now starts independent Workers for these suites and stores their mailbox, clock and policy files separately. The production rate limit is unchanged.

The local fixture Worker used WebAssembly SHA-256 `37be942cc371ea815a1cb65516ddb1c2390b6883a9bf6a77655c3764673bcd1d`. The runners use generated client bindings and exclude the frontend checkout's optional `.ci/edaya_backend` directory.

The [web](../scripts/browser_suites.py) and [mobile](../scripts/mobile_suites.sh) runners stage client copies inside the Rust project. Comparing source, configuration and lock files against the client checkouts found zero differences in 1,818 files per web workspace and 595 mobile files. All backend requests used the standalone Rust Worker on loopback with SQLite Durable Objects and local R2. Browser tests that intercept their own traffic retained their original mocks. Synthetic school history, provider captures and test controls are local fixtures. No live email, WhatsApp or SMS delivery was tested.

The release build and these client runners use no TypeScript backend service, checkout or database. The optional historical reference comparisons remain separate. The production packaging dry run passed the fresh-start smoke test with fixtures disabled. Native tests passed 124 cases with default features and 126 with all features. Both Clippy checks and the contract and dependency checks passed.

See the [run instructions](../README.md#full-client-integration) for `bun run check:v1` and individual suite commands. A failing client or coverage check returns a nonzero exit status.
