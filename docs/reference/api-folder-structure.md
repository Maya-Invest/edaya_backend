# API folder structure

The `apps/api` package separates **route registration** (thin HTTP surface) from **shared implementation** under `lib/`. Core entity/command/query routes are generated from the school API registry; hand-written routes cover authorization, onboarding, and system operations. HTTP infrastructure and dual-runtime wiring live at the top level (`http/`, `runtime/`).

## Layout

```
src/
├── main.ts                    # Shim → entries/local (legacy import path)
├── entries/
│   ├── local.ts               # Local dev server entry (PGlite / Postgres)
│   ├── worker.ts              # Cloudflare Worker export
│   └── cron-local.ts          # Local cron tick
├── app.ts                     # Hono app: createApp + OpenAPI + mount app-router
├── app-router.ts              # Composes REST route modules (no /auth mount)
│
├── routes/                    # Hand-written OpenAPI route modules (`*.routes.ts`)
│   ├── authorization.routes.ts
│   ├── effective-grants.routes.ts
│   ├── guardian-*.routes.ts   # Guardian portal reads
│   ├── teacher-*.routes.ts    # Teacher portal reads
│   ├── onboarding.routes.ts
│   ├── invitation.routes.ts
│   ├── file-storage.routes.ts
│   └── service-accounts.routes.ts
│
├── http/                      # App factory, CORS, DI, middleware, responses
│   ├── bindings.ts            # AppBindings (used by http/ and runtime/)
│   ├── create-app.ts
│   ├── dependencies/          # Per-request env, runtime, auth, session, school app
│   └── middleware/
│
├── cron/                      # scheduled() handler + queue consumer
│
├── runtime/                   # Runtime profiles + shared wiring
│   ├── shared/
│   │   ├── env/               # schema, bindings, hyperdrive, local-loader
│   │   └── adapters/          # file storage, notifications, invitations, identity client
│   ├── in-memory/             # test profile
│   ├── local/                 # dev profile + registry + resolve-api-runtime
│   └── worker/                # Cloudflare profile + resolve-api-runtime (Wrangler alias)
│
└── lib/
    ├── authorization/         # Grants cache + serialization
    ├── documents/             # Report-card / logbook document payloads
    ├── school-api/            # Registry, schemas, dispatch, route builders
    │   ├── application.ts
    │   ├── dispatch/          # Command + entity dispatch to SchoolService
    │   ├── registry.ts
    │   ├── routes/            # buildCoreRoutes (commands, queries, entities)
    │   └── schemas/           # OpenAPI/Zod request + response schemas
    └── service-accounts/      # Service-account request schemas
```

## Conventions

- **`routes/`** — Hand-crafted OpenAPI routes only. No business logic beyond request/response wiring. Login lives on Central Identity, not this API.
- **`lib/school-api/routes/`** — Route factories that generate the bulk of `/core/*` endpoints from `registry.ts` (commands, queries, entities). Shared helpers live in `entity-handlers.ts` and `shared.ts`.
- **Actor-scoped reads** — A hand-written `GET` read uses `actorQueryHandler(route, (service, query) => service.method(query))` from `lib/school-api/routes/actor-query-handler.ts`. It owns `private, no-store`, the 401 for anonymous callers and error mapping, and fails type-checking if the result does not serialise to the route's 200 schema. Write a bespoke handler only for different transport behaviour (ETag revalidation, JSON bodies, identity-only entry).
- **File names** — Route modules use the `.routes.ts` suffix.
- **`routes/onboarding.routes.ts`** — Thin HTTP for school registration. Orchestration lives in `@edaya/service` (`capabilities/onboarding`). Template catalogs stay in `@edaya/fixtures/onboarding`.
- **`runtime/`** — Env parsing, database handles, Account composition, Hyperdrive resolution, and the Node process runtime registry.
- **`http/dependencies/`** — Request-scoped dependency injection: env → school runtime → auth → session actor. Worker runtimes are resolved per request and closed in `onRequestComplete`.
- **`cron/`** — Worker `scheduled()` heartbeat and queue consumer.
- **`app-router.ts`** — REST composition point: index, effective grants, onboarding, system routes, generated core routes. Identity `/auth/*` is not mounted here.

## Core route generation

`buildCoreRoutes()` in `lib/school-api/routes/index.ts` merges:

| Builder | Mount prefix | Source |
|---------|--------------|--------|
| `buildCommandRoutes()` | `/core/commands/*` | `registry.ts` command definitions |
| `buildQueryRoutes()` | `/core/queries/*` | `registry.ts` query definitions |
| `buildEntityRoutes()` | `/core/entities/*` | `registry.ts` entity configs |

All generated REST routes share `SCHOOL_API_BASE_PATH = "/core"` from `lib/school-api/routes/paths.ts`.

## Import paths

| Concern | Path |
|---------|------|
| Runtime (public) | `@/runtime` |
| Runtime resolver (middleware only) | `@/runtime/resolve-api-runtime` (Wrangler alias → `worker/resolve-api-runtime.ts`) |
| HTTP app | `@/http/create-app` |
| Dependency injection | `@/http/dependencies` |
| Request context types | `@/http/bindings` |
| Core registry | `@/lib/school-api/registry` |
| OpenAPI schemas | `@/lib/school-api/schemas/*` |
| Hand-written routes | `@/routes/*` |
| Core route builders | `@/lib/school-api/routes` |
| App router | `@/app-router` |

## Scripts

| Script | Command |
|--------|---------|
| `dev` | `bun --watch src/entries/local.ts` |
| `dev:worker` | `wrangler dev --env staging --env-file .dev.vars` |
| `check` | `tsc --noEmit` |
| `deploy:production:dry-run` | `wrangler deploy --env prod --dry-run` |
| `deploy:staging:dry-run` | `wrangler deploy --env staging --dry-run` |
| `deploy:production` | `wrangler deploy --env prod` |
| `deploy:staging` | `wrangler deploy --env staging` |

TypeScript client bindings are generated at the repo root from the exported OpenAPI document: `bun tooling/repo/openapi/generate-bindings.ts`. OpenAPI export: `bun tooling/repo/openapi/export.ts`.

Root shortcuts: `bun repo ops emergency-deploy production` → `@edaya/api deploy:production`; `bun repo ops emergency-deploy staging` → `deploy:staging`.
