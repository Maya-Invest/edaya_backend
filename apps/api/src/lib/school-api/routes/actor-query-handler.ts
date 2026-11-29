import type { RouteConfig, z } from "@hono/zod-openapi";
import type { JSONParsed } from "hono/utils/types";
import type { AppRouteHandler } from "@/http/types";
import type { ApiSchoolApplication } from "@/lib/school-api/application";
import { routeErrorResponse, unauthorizedResponse } from "@/http/responses";

type ActorSchoolService = ReturnType<ApiSchoolApplication["forActor"]>;

type SchemaOutput<S> = S extends z.ZodTypeAny ? z.output<S> : never;

/** Validated query input of a route, or `undefined` when the route declares none. */
export type RouteQuery<R extends RouteConfig> = R["request"] extends { query: infer Q } ? SchemaOutput<Q> : undefined;

/** JSON body of a route's 200 response. */
export type RouteOkBody<R extends RouteConfig> = R["responses"] extends { 200: { content: { "application/json": { schema: infer S } } } } ? SchemaOutput<S> : never;

/** Compile-time proof that a read result serialises to the route's 200 body, as `c.json` would. */
type CheckedHandler<R extends RouteConfig, T> = [JSONParsed<T>] extends [JSONParsed<RouteOkBody<R>>]
  ? AppRouteHandler<R>
  : { error: "read result does not match the route's 200 response schema" };

/**
 * Handler for an authenticated, actor-scoped JSON read.
 *
 * It owns the shared transport behaviour: `private, no-store` caching, the
 * 401 for anonymous callers, and domain error mapping. The `read` result is
 * type-checked against the route's 200 response schema after JSON serialisation.
 */
export function actorQueryHandler<R extends RouteConfig, T>(
  _route: R,
  read: (service: ActorSchoolService, query: RouteQuery<R>) => Promise<T>,
): CheckedHandler<R, T> {
  const handler = async (c: Parameters<AppRouteHandler<R>>[0]) => {
    c.header("Cache-Control", "private, no-store");
    const actor = c.get("actor");
    if (!actor)
      return unauthorizedResponse(c);
    try {
      const query = (c.req.valid as (target: "query") => unknown)("query") as RouteQuery<R>;
      return c.json(await read(c.get("schoolApp").forActor(actor), query), 200);
    }
    catch (error) {
      return routeErrorResponse(c, error);
    }
  };
  return handler as unknown as CheckedHandler<R, T>;
}
