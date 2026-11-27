import { expect, it } from "bun:test";
import router from "@/app-router";

it("retires the legacy invitation preview URL", async () => {
  const response = await router.request("/public/invitations/obsolete", { method: "GET" });
  expect(response.status).toBe(404);
});
