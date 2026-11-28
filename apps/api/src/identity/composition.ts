import type { Environment as ApiEnvironment } from "@/runtime/shared/env/schema";
import type { CreateIdentityRuntimeOptions, IdentityRuntime } from "./runtime";
import type { IdentityClient } from "./server";
import { parseEnv } from "./env";
import { attachedIdentityRuntime, createIdentityRuntime } from "./runtime";
import { createAccountDirectory } from "./directory";
import { verifyIdentityToken } from "./server";
import type { ApiSchoolApplication } from "@/lib/school-api/application";

/** One lazy Account connection owned by the enclosing API runtime. */
export function composeIdentity(env: ApiEnvironment, school: () => Promise<ApiSchoolApplication>, options: Pick<CreateIdentityRuntimeOptions, "delivery" | "smsRouter" | "schoolReceipt" | "whatsappTemplateStatus"> = {}) {
  let pending: Promise<IdentityRuntime> | undefined;
  const resolve = () => pending ??= Promise.resolve(attachedIdentityRuntime(env) ?? createIdentityRuntime(parseEnv({
    ...env,
    BETTER_AUTH_URL: env.API_ORIGIN,
    FIRST_PARTY_API_ORIGINS: env.API_ORIGIN,
    RUNTIME: env.RUNTIME === "in-memory" ? "test" : env.RUNTIME,
    BETTER_AUTH_SECRET: env.BETTER_AUTH_SECRET ?? (env.NODE_ENV === "production" ? undefined : "local-account-secret-at-least-32-characters"),
  }, env.RUNTIME === "worker" ? "worker" : "local"), {
    ...options,
    teacherEligible: async (scope, id) => {
      const teacher = await (await school()).repositories.teachers.findById(scope.teacherId);
      return !!teacher?.isActive && teacher.schoolId === scope.schoolId && teacher.subjectId === id;
    },
    privilegedPolicy: { async requiresTotp(accountId) {
      return env.REQUIRE_PRIVILEGED_TOTP === true && (await school()).accountRequiresPrivilegedTotp(accountId);
    } },
    // Identity and School use separate databases; School keeps a versioned read copy keyed by subject.
    notificationLanguageSync: async change => (await school()).setAccountNotificationLocale(change.accountId, change.locale, change.version),
  }));
  const client: IdentityClient = {
    directory: {
      ...createAccountDirectory(resolve),
      canSignInWithContact: async (kind, value) => (await resolve()).accounts.canSignInWithContact(kind, value),
    },
    async verifyAccessToken(token) {
      return verifyIdentityToken(token, { issuer: env.API_ORIGIN, audience: env.API_ORIGIN, jwks: (await resolve()).keys.jwks });
    },
  };
  return { resolve, client, async close() {
    if (pending)
      await (await pending).close();
  } };
}
