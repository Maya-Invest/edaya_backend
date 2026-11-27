import type { SQL } from "drizzle-orm";
import { sql } from "drizzle-orm";
import type { IdentityRuntime } from "./runtime";
import type { DirectoryClient } from "./server";

function rows<T>(result: unknown): T[] {
  if (Array.isArray(result))
    return result as T[];
  if (result && typeof result === "object" && "rows" in result && Array.isArray(result.rows))
    return result.rows as T[];
  throw new Error("Unsupported Account query result");
}
/** Typed Account directory; no network, service binding or shared secret. */
export function createAccountDirectory(resolve: () => Promise<Pick<IdentityRuntime, "db">>): DirectoryClient {
  return {
    async lookupByContact(channel, value) {
      const runtime = await resolve();
      const db = runtime.db as { execute: (query: SQL) => Promise<unknown> };
      const normalized = channel === "email" ? value.trim().toLowerCase() : value.trim().replace(/[ ().-]/g, "");
      const [row] = rows<{ id: string }>(await db.execute(sql`SELECT account_id AS id FROM identity.identifier i JOIN identity.account a ON a.id=i.account_id AND a.status<>'pending_invitation' WHERE kind=${channel} AND value=${normalized} AND revoked_at IS NULL LIMIT 1`));
      return row ? { exists: true, id: row.id } : { exists: false };
    },
    async resolveBySubjectId(subjectId) {
      const runtime = await resolve();
      const db = runtime.db as { execute: (query: SQL) => Promise<unknown> };
      const contacts = rows<{ kind: "email" | "phone"; value: string; messaging_primary: boolean }>(await db.execute(sql`SELECT kind,value,messaging_primary FROM identity.identifier i JOIN identity.account a ON a.id=i.account_id AND a.status<>'pending_invitation' WHERE account_id=${subjectId} AND revoked_at IS NULL ORDER BY verified_at,i.id`));
      if (!contacts.length)
        return undefined;
      function primary(kind: "email" | "phone") {
        const verified = contacts.filter(contact => contact.kind === kind);
        return (verified.length === 1 ? verified[0] : verified.find(contact => contact.messaging_primary))?.value;
      }
      return { email: primary("email"), phone: primary("phone"), identifiers: contacts.map(({ kind, value }) => ({ kind, value })) };
    },
  };
}
