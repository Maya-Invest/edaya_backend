import { expect, it } from "bun:test";
import router from "@/app-router";

it("retires the legacy invitation accept URL", async () => {
  const response = await router.request("/public/invitations/obsolete/accept", { method: "POST" });
  expect(response.status).toBe(404);
});
