import type { EmailSendInput } from "@edaya/core";
import { expect, test } from "bun:test";
import { AccountInvitationKind } from "@edaya/core";
import { CloudflareBusinessEmail, CloudflareInvitationEmail } from "../src";

test("email previews match what the adapter hands to the transport", async () => {
  const sent: EmailSendInput[] = [];
  const transport = { async send(input: EmailSendInput) {
    sent.push(input);
    return { providerMessageId: "mail-id" };
  } };
  const from = { email: "sender@example.test" };
  const inviteUrl = "https://app.example/invite/guardian/token";
  const invitation = { destination: "invite@example.test", attemptId: "a", invitationId: "i", locale: "en" as const, schoolName: "School", inviteeName: "Parent", actorKind: AccountInvitationKind.Guardian, invitationToken: "token", inviteUrl, expiresAt: "12 Dec 2026", subject: "You're invited to join School", body: "<p>Parent · School</p>" };
  const invitationEmail = new CloudflareInvitationEmail(transport, from);
  const preview = await invitationEmail.previewInvitationEmail(invitation);
  await invitationEmail.sendInvitationEmail(invitation);
  expect(preview).toEqual({ available: true, content: { subject: sent[0]!.subject, html: sent[0]!.html, text: sent[0]!.text, buttons: [{ label: "Accept invitation", url: inviteUrl }] } });

  const business = new CloudflareBusinessEmail(transport, from);
  const event = { destination: "parent@example.test", attemptId: "b", deliveryId: "d", locale: "fr" as const, eventKey: "report_card.published", variables: {}, subject: "Bulletin — Awa", body: "<p>Disponible</p>", plainText: "Disponible" };
  const businessPreview = await business.previewBusinessEmail(event);
  await business.sendBusinessEmail(event);
  expect(businessPreview).toEqual({ available: true, content: { subject: sent[1]!.subject, html: sent[1]!.html, text: sent[1]!.text } });
});
