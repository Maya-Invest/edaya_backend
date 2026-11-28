import type { NotificationLanguageChange } from "@edaya/account";
import { afterAll, expect, test } from "bun:test";
import { createIdentityApp } from "../app";
import { parseEnv } from "../env";
import { attachIdentityRuntime, createIdentityRuntime } from "../runtime";

const issuer = "http://localhost:9998";
const origin = "http://localhost:5173";
const env = parseEnv({ ALLOW_PUBLIC_ACCOUNT_REGISTRATION: true, NODE_ENV: "test", LOG_LEVEL: "silent", AUTH_DATABASE_URL: "pglite:memory", BETTER_AUTH_SECRET: "test-secret-placeholder-key-32chars", BETTER_AUTH_URL: issuer, FIRST_PARTY_API_ORIGINS: issuer, TRUSTED_ORIGINS: origin }, "test");
const delivered = new Map<string, string>();
const schoolCopy: NotificationLanguageChange[] = [];
let schoolAvailable = true;
const runtimePromise = createIdentityRuntime(env, {
  delivery: { async send(message) {
    delivered.set(message.destination, message.code);
  } },
  async notificationLanguageSync(change) {
    if (!schoolAvailable)
      throw new Error("school unavailable");
    schoolCopy.push(change);
  },
}).then((runtime) => {
  attachIdentityRuntime(env, runtime);
  return runtime;
});
const app = createIdentityApp();
afterAll(async () => (await runtimePromise).close());

async function request(path: string, body: object = {}, headers: Record<string, string> = {}) {
  await runtimePromise;
  return app.request(`${issuer}${path}`, { method: "POST", headers: { "content-type": "application/json", origin, ...headers }, body: JSON.stringify(body) }, env);
}

async function signIn() {
  const email = `${crypto.randomUUID()}@example.com`;
  const { challenge } = await (await request("/auth/edaya/otp/start", { kind: "email", value: email, channel: "email" })).json() as { challenge: string };
  const offer = await (await request("/auth/edaya/otp/verify", { challenge, code: delivered.get(email) })).json() as { proof: string };
  const completed = await request("/auth/edaya/registration/complete", { challenge, proof: offer.proof });
  const body = await completed.json() as { user: { id: string } };
  return { cookie: completed.headers.get("set-cookie")!.split(";")[0]!, accountId: body.user.id };
}

test("accounts read and choose their notification language, and School receives each change", async () => {
  const { cookie, accountId } = await signIn();

  const initial = await request("/auth/edaya/notification-language", {}, { cookie });
  expect(initial.status).toBe(200);
  expect(await initial.json() as unknown).toEqual({ locale: null });

  const selected = await request("/auth/edaya/notification-language/select", { locale: "en" }, { cookie });
  expect(await selected.json() as unknown).toEqual({ locale: "en" });
  expect(await (await request("/auth/edaya/notification-language", {}, { cookie })).json() as unknown).toEqual({ locale: "en" });
  expect(schoolCopy).toEqual([{ accountId, locale: "en", version: 1 }]);

  // School unavailable: the choice is still saved and the hourly cleanup retries the copy.
  schoolAvailable = false;
  expect(await (await request("/auth/edaya/notification-language/select", { locale: "fr" }, { cookie })).json() as unknown).toEqual({ locale: "fr" });
  expect(schoolCopy).toHaveLength(1);
  schoolAvailable = true;
  await (await runtimePromise).auth.purgeExpiredCredentials();
  expect(schoolCopy.at(-1)).toEqual({ accountId, locale: "fr", version: 2 });

  // Back to the school default.
  expect(await (await request("/auth/edaya/notification-language/select", { locale: null }, { cookie })).json() as unknown).toEqual({ locale: null });
  expect(schoolCopy.at(-1)).toEqual({ accountId, locale: null, version: 3 });
});

test("notification language requires a session and a supported value", async () => {
  expect((await request("/auth/edaya/notification-language")).status).toBe(401);
  const { cookie } = await signIn();
  expect((await request("/auth/edaya/notification-language/select", { locale: "de" }, { cookie })).status).toBe(400);
  expect((await request("/auth/edaya/notification-language/select", {}, { cookie })).status).toBe(400);
});
