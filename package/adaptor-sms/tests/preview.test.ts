import { expect, test } from "bun:test";
import { AccountInvitationKind } from "@edaya/core";
import { SmsBusinessPhone, SmsInvitationPhone } from "../src";

function router(sent: string[]) {
  return { supports: () => true, async send(message: { body: string }) {
    sent.push(message.body);
    return { status: "accepted" as const, providerId: "log", messageId: "m" };
  } };
}

test("SMS previews show the exact text the adapter sends, with its segment count", async () => {
  const sent: string[] = [];
  const invitation = new SmsInvitationPhone(router(sent) as never);
  const message = { attemptId: "a", invitationId: "i", destination: "+2250712345678", locale: "fr" as const, schoolName: "Lycée", inviteeName: "Awa", actorKind: AccountInvitationKind.Guardian, invitationToken: "t", inviteUrl: "https://app.example/invite/guardian/t", expiresAt: "12 déc. 2026", subject: "", body: "Awa" };
  const preview = await invitation.previewInvitationPhone(message);
  await invitation.sendInvitationPhone(message);
  expect(preview).toEqual({ available: true, content: { text: sent[0], sms: { encoding: "ucs2", length: sent[0]!.length, segments: 2 } } });
  expect(sent[0]).toContain("Ouvrez votre invitation EDaya");

  const business = new SmsBusinessPhone(router(sent) as never);
  const event = { attemptId: "a", deliveryId: "d", destination: "+2250712345678", locale: "en" as const, eventKey: "report_card.published", variables: {}, subject: "", body: "Report card ready" };
  expect(await business.previewBusinessPhone(event)).toEqual({ available: true, content: { text: "Report card ready", sms: { encoding: "gsm7", length: 17, segments: 1 } } });
});
