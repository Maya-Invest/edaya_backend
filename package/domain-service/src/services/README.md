# School service layer

Use cases that orchestrate domain entities, capabilities, and ports. No I/O implementations here — only orchestration and the managed-entity service.

This package is `@edaya/service` (`package/domain-service`). The monorepo map lives in the repo README.

## Layout

```text
src/
  services/
    runtime/              # Entity/command catalogs, core-entity-map re-exports
    entities/
      managed-entity-service.ts
      config/             # Per-entity *Config factories
      entity-config/      # Tenant, auth, and config DSL
    commands/             # School command handlers (catalog dispatch)
    account-linking/      # Link platform subjects to actors
    school-service.ts     # Per-school facade
    school-application.ts # Multi-school application shell
    base-school-service.ts
  capabilities/           # One folder per business area: <area>-workflow.ts, queries/, entity-configs/, helpers
    shared/               # BaseServiceWorkflow, repositoriesOf, school-bound repositories, bounded reads, cursors
  ports/                  # SchoolRepositories + cron platform ports
  adapters/               # Inline cron dispatcher (in-process)
```

## Where to put new code

| Kind | Location |
|------|----------|
| New entity or command catalog entry | `services/runtime/` |
| Managed-entity CRUD orchestration | `services/entities/managed-entity-service.ts` |
| Entity tenant and business validation config | `services/entities/config/<context>/` |
| Multi-step business process | `capabilities/<context>/<context>-workflow.ts`, reading only the repositories its scope declares in `services/runtime/workflow-repository-catalog.ts` |
| Capability read model | `capabilities/<context>/queries/` |
| Capability entity configs | `capabilities/<context>/entity-configs/` |
| Command handler wired to catalog | `services/commands/school-command-handlers.ts` |
| Actor ↔ subject linking | `services/account-linking/` |

Workflows receive a `BaseSchoolService` for authorization, entities and gateways, and pick their repositories with `pickWorkflowRepositories(<scope>, base.repositories)`; the boundary check rejects `this.base.repositories` inside `capabilities/`.

Standalone capability functions declare what they read in one of three ways:

- `repositoriesOf(base, ['students', 'guardians'])` when they receive the base service or a handler context. It returns the same bundle at runtime; only the type narrows.
- `accessRepositoriesOf(base, [...extras])` when they build their own `AccessPolicies`, which reads every authorization repository.
- A `Pick<SchoolRepositories, …>` parameter (or a named alias such as `SubjectParticipationRepositories`) when a caller hands repositories in.

`tests/services/capability-repository-dependencies.test.ts` uses the type checker to fail on any read from the full bundle in `capabilities/` (except `imports/`) and `services/entities/config/`. It allows only the engine seams: entity-config factories naming their own repository, the notification trigger and handler registries, and `prepareBatch`. Workflows that need the creation helpers extend `capabilities/shared/base-service-workflow.ts`. The boundary check also rejects new `services/workflows` or `services/queries` modules.

## Teacher correction lifecycle

TeacherCorrectionsWorkflow uses typed adapters for submitted attendance, published report comments, explicitly validated logbooks and incidents after staff takeover/formal decisions. Initial attendance is a command-owned private draft; complete-roster submission makes records and family alerts official. Arrival events append within the active occurrence and preserve the original call/evidence. Logbook saves are atomic with chapter progress; reviewed reductions recompute cumulative summaries. Incident edits preserve sanctions/resolution and flag their consequences for staff review; follow-ups remain immediate. Report comment approval preserves immutable original results and report facts, requests a durable replacement, and exposes the revised comments/document to families only after rendering succeeds. Failed rendering retains the prior document and supports retry.

Requests have immutable revisions and versioned decisions; author subject identity prevents self-review across profiles. Review scopes are applied before queue counts and pagination. Generic single/batch/offline writes enforce the same lifecycle boundaries. Migration 0035 preserves existing rows: legacy attendance rows count as submitted, and existing incident status/sanctions count as staff decisions. Legacy logbooks remain editable until explicit validation. Existing mark corrections retain their history; pending requests may target independent students in one assessment.
