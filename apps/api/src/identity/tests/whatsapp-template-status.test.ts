import type { AccountService } from "@edaya/account";
import type { WhatsAppTemplateStatusUpdate } from "../whatsapp-webhook";
import { createHmac } from "node:crypto";
import { expect, test } from "bun:test";
import { createWhatsAppWebhook } from "../whatsapp-webhook";
import { phoneTestEnv } from "./support/phone-env";

function signed(change: object, account = "5678") {
  const body = JSON.stringify({ object: "whatsapp_business_account", entry: [{ id: account, changes: [change] }] });
  const digest = createHmac("sha256", phoneTestEnv.WHATSAPP_APP_SECRET!).update(body).digest("hex");
  return new Request("http://localhost/auth/edaya/whatsapp/webhook", { method: "POST", headers: { "x-hub-signature-256": `sha256=${digest}` }, body });
}

test("signed template status updates reach School's template store, normalized", async () => {
  const updates: WhatsAppTemplateStatusUpdate[] = [];
  const webhook = createWhatsAppWebhook({} as AccountService, phoneTestEnv, undefined, async update => void updates.push(update));

  const change = (event: string, name = "report_card") => ({ field: "message_template_status_update", value: { event, message_template_name: name, message_template_language: "fr" } });
  expect((await webhook(signed(change("PAUSED")))).status).toBe(200);
  expect((await webhook(signed(change("APPROVED")))).status).toBe(200);
  // Another business account and an update without a template name are ignored.
  await webhook(signed(change("REJECTED"), "other"));
  await webhook(signed({ field: "message_template_status_update", value: { event: "REJECTED" } }));

  expect(updates).toEqual([
    { name: "report_card", language: "fr", status: "paused" },
    { name: "report_card", language: "fr", status: "approved" },
  ]);
});
