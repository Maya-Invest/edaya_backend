import { expect, test } from "bun:test";
import { AccountInvitationKind } from "@edaya/core";
import type { EmailSendInput } from "@edaya/core";
import { CloudflareBusinessEmail, CloudflareInvitationEmail, CloudflareOtpEmail } from "../src";

test("each email purpose formats its own content and addresses the supplied recipient", async () => {
  const sent: EmailSendInput[] = [];
  const transport = {
    async send(input: EmailSendInput) {
      sent.push(input);
      return {
        providerMessageId: "mail-id",
      };
    },
  };
  const from = { email: "sender@example.test" };
  const identity = { destination: "login@example.test", attemptId: "otp", code: "123456", validityMinutes: 5, locale: "en" as const };
  expect(await new CloudflareOtpEmail(transport, from).sendOtpEmail(identity)).toEqual({ status: "accepted", providerMessageId: "mail-id" });
  const invitationToken = "test-invitation-token-1234567890";
  const inviteUrl = `https://app.edayaplus.com/invite/guardian/${invitationToken}`;
  await new CloudflareInvitationEmail(transport, from).sendInvitationEmail({ destination: "invite@example.test", attemptId: "invite", invitationId: "i", locale: "fr", schoolName: "School", inviteeName: "Person", actorKind: AccountInvitationKind.Guardian, invitationToken, inviteUrl, expiresAt: "tomorrow", subject: "Invitation", body: "<p>Welcome</p>" });
  await new CloudflareBusinessEmail(transport, from).sendBusinessEmail({ destination: "other@example.test", attemptId: "outbox", locale: "fr", deliveryId: "n", eventKey: "announcement.published", variables: {}, subject: "School notice", body: "<p>Hello</p>", plainText: "Hello" });
  expect(sent.map(mail => [mail.to, mail.idempotencyKey])).toEqual([[identity.destination, "otp"], ["invite@example.test", "invite"], ["other@example.test", "outbox"]]);
  expect(sent[0]?.text).toContain("5 minutes");
  expect(sent[1]?.text).toContain(inviteUrl);
  expect(sent[2]?.text).toBe("Hello");
  expect(sent[1]?.html).toContain(`href="${inviteUrl}"`);
  await new CloudflareInvitationEmail(transport, from).sendInvitationEmail({ ...identity, invitationId: "id", destination: "phone-parent@example.test", schoolName: "School", inviteeName: "Parent", expiresAt: "tomorrow", actorKind: AccountInvitationKind.Guardian, invitationToken, inviteUrl, subject: "Invitation", body: "<p>Welcome</p>" });
  expect(sent[3]?.html).toContain(inviteUrl);
});
