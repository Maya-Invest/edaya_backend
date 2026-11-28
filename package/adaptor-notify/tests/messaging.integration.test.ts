import type { SchoolDeliveryAdapters, WhatsAppTemplateVariant } from "@edaya/core";
import { readFileSync } from "node:fs";
import { expect, test } from "bun:test";
import { createNotifyMessagingPort } from "../src/messaging";
import { createWhatsAppTemplateStatusLookup, recordWhatsAppTemplateStatus, replaceWhatsAppTemplateCatalog } from "../src/whatsapp-templates";
import { createTestNotifyRuntime } from "./harness";

const variants: WhatsAppTemplateVariant[] = [
  { purpose: "business", key: "report_card.published", locale: "fr", name: "report_card", language: "fr" },
  { purpose: "business", key: "report_card.published", locale: "en", name: "report_card", language: "en" },
];
const accepted = async () => ({ status: "accepted" as const });
const adapters: SchoolDeliveryAdapters = {
  businessEmail: { sendBusinessEmail: accepted, previewBusinessEmail: async message => ({ available: true, content: { subject: message.subject } }) },
  businessPhone: { whatsapp: { supports: () => true, sendBusinessPhone: accepted, templateVariants: () => variants }, sms: { supports: () => true, sendBusinessPhone: accepted } },
  invitationPhone: {},
};

test("availability reports configuration, provider rejections and WhatsApp variant status", async () => {
  const fixture = await createTestNotifyRuntime();
  try {
    const { sql } = fixture.runtime;
    await sql.execute(readFileSync(new URL("../../adaptor-postgres/drizzle/0077_whatsapp_template_status.sql", import.meta.url), "utf8"));
    await sql.execute(`INSERT INTO notify.jobs (idempotency_key, delivery_id, tenant, job_kind, event_key, title, body) VALUES ('job', 'job', 'school', 'school', 'test', 'T', 'B')`);
    // SMS: two definitive rejections and nothing delivered in the last day.
    await sql.execute(`INSERT INTO notify.delivery_attempts (attempt_id, job_id, purpose, subject_id, channel, method, destination, status) VALUES
      ('a1', 'job', 'business', 's', 'sms', 'sms', '+1', 'rejected'), ('a2', 'job', 'business', 's', 'sms', 'sms', '+2', 'rejected'),
      ('a3', 'job', 'business', 's', 'email', 'email', 'x@example.test', 'rejected'), ('a4', 'job', 'business', 's', 'email', 'email', 'y@example.test', 'sent')`);
    const port = createNotifyMessagingPort(sql, adapters);

    const before = await port.availability();
    const row = (purpose: string, channel: string) => before.adapters.find(entry => entry.purpose === purpose && entry.channel === channel);
    expect(row("business", "email")).toEqual({ purpose: "business", channel: "email", configured: true, healthy: true, recentRejections: 1 });
    expect(row("business", "sms")).toEqual({ purpose: "business", channel: "sms", configured: true, healthy: false, reason: "PROVIDER_REJECTING", recentRejections: 2 });
    expect(row("business", "push")).toMatchObject({ configured: false, reason: "DISABLED_IN_CONFIGURATION" });
    expect(row("invitation", "whatsapp")).toMatchObject({ configured: false });
    expect(row("business", "whatsapp")).toMatchObject({ configured: true, healthy: false, reason: "WHATSAPP_STATUS_UNKNOWN" });

    await replaceWhatsAppTemplateCatalog(sql, [{ name: "report_card", language: "fr", status: "approved", bodyText: "{{1}}" }, { name: "report_card", language: "en", status: "approved" }]);
    expect((await port.availability()).adapters.find(entry => entry.channel === "whatsapp" && entry.purpose === "business")).toMatchObject({ healthy: true });

    // A webhook pause keeps the stored approved text and makes the purpose unhealthy.
    await recordWhatsAppTemplateStatus(sql, { name: "report_card", language: "fr", status: "paused" });
    const after = await port.availability();
    expect(after.adapters.find(entry => entry.channel === "whatsapp" && entry.purpose === "business")).toMatchObject({ healthy: false, reason: "WHATSAPP_VARIANT_UNAVAILABLE" });
    expect(after.whatsappVariants.map(variant => [variant.locale, variant.status])).toEqual([["fr", "paused"], ["en", "approved"]]);
    expect(await createWhatsAppTemplateStatusLookup(async () => sql)("report_card", "fr")).toEqual({ name: "report_card", language: "fr", status: "paused", bodyText: "{{1}}" });

    const message = { attemptId: "p", deliveryId: "p", destination: "x", locale: "fr" as const, eventKey: "report_card.published", variables: {}, subject: "Bulletin", body: "<p>B</p>" };
    expect(await port.preview({ purpose: "business", channel: "email", message })).toEqual({ available: true, content: { subject: "Bulletin" } });
    expect(await port.preview({ purpose: "business", channel: "push", message })).toEqual({ available: false, reason: "DISABLED_IN_CONFIGURATION" });
  }
  finally { await fixture.close(); }
});
