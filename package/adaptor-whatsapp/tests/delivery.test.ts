import { expect, test } from "bun:test";
import { AccountInvitationKind, EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_VARIABLES } from "@edaya/core";
import { WhatsAppBusinessPhone, WhatsAppClient, WhatsAppInvitationPhone, WhatsAppOtpPhone } from "../src";
import type { BusinessTemplates } from "../src";

test("every event maps both locales and submits the approved variable order", async () => {
  const bodies: { template: { language: { code: string }; components: { type: string; sub_type?: string; index?: string; parameters: { type: string; text: string }[] }[] } }[] = [];
  const client = new WhatsAppClient({ token: "test", phoneId: "sender", version: "v1" }, async (_url, init) => {
    bodies.push(JSON.parse(String(init.body)));
    return Response.json({ messages: [{ id: "external" }] });
  });
  const templates = Object.fromEntries(EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => [key, Object.fromEntries(["en", "fr"].map(language => [language, { name: key.replaceAll(".", "_"), language, parameters: [...NOTIFICATION_TEMPLATE_VARIABLES[key]].reverse() }]))])) as unknown as BusinessTemplates;
  const business = new WhatsAppBusinessPhone(client, templates);
  const base = { destination: "+2250712345678", attemptId: "school:attempt", locale: "en" as const, subject: "School", body: "School content" };
  for (const eventKey of EVENT_NOTIFICATION_TEMPLATE_KEYS) {
    for (const locale of ["fr", "en"] as const) {
      const variables = Object.fromEntries(NOTIFICATION_TEMPLATE_VARIABLES[eventKey].map(k => [k, k]));
      const result = await business.sendBusinessPhone({ ...base, locale, eventKey, variables, deliveryId: "inbox" });
      expect(result.status).toBe("accepted");
      expect(bodies.at(-1)?.template.language.code).toBe(locale);
      expect(bodies.at(-1)?.template.components[0]?.parameters.map(p => p.text)).toEqual([...templates[eventKey][locale].parameters]);
    }
  }
  const otpTemplates = { en: { name: "otp", language: "en" }, fr: { name: "otp", language: "fr" } };
  const invitationTemplates = {
    en: { name: "invite", language: "en", parameters: ["inviteeName", "schoolName", "expiresAt"], buttonBaseUrl: "https://app.edayaplus.com/invite/" },
    fr: { name: "invite", language: "fr", parameters: ["inviteeName", "schoolName", "expiresAt"], buttonBaseUrl: "https://app.edayaplus.com/invite/" },
  };
  for (const locale of ["fr", "en"] as const) {
    await new WhatsAppOtpPhone(client, otpTemplates).sendOtpPhone({ ...base, locale, code: "123456", validityMinutes: 5 });
    expect(bodies.at(-1)?.template.components[1]?.parameters[0]?.text).toBe("123456");
    const invitationToken = "test-invitation-token-1234567890";
    await new WhatsAppInvitationPhone(client, invitationTemplates).sendInvitationPhone({ ...base, locale, invitationId: "i", schoolName: "School", inviteeName: "Recipient", actorKind: AccountInvitationKind.Guardian, invitationToken, inviteUrl: `https://app.edayaplus.com/invite/guardian/${invitationToken}`, expiresAt: "tomorrow" });
    expect(bodies.at(-1)?.template.components).toEqual([
      { type: "body", parameters: ["Recipient", "School", "tomorrow"].map(text => ({ type: "text", text })) },
      { type: "button", sub_type: "url", index: "0", parameters: [{ type: "text", text: `guardian/${invitationToken}` }] },
    ]);
  }
  expect(bodies).toHaveLength(30);
  templates["attendance.recorded"].en.parameters = ["unknown"];
  expect(() => new WhatsAppBusinessPhone(client, templates)).toThrow("attendance.recorded/en");
});
