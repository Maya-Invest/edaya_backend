import { expect, test } from "bun:test";
import { AccountInvitationKind } from "@edaya/core";
import { createSmsRouter, SmsBusinessPhone, SmsInvitationPhone, SmsOtpPhone } from "../src";

test("all three SMS purposes share routing while clients select only SMS", async () => {
  const messages: string[] = [];
  const providers = Object.fromEntries(["first", "second"].map(id => [id, {
    async send(input: {
      body: string;
    }) {
      messages.push(input.body);
      return {
        status: "accepted" as const,
        messageId: id,
      };
    },
  }]));
  for (const provider of ["first", "second"]) {
    const router = createSmsRouter([{ prefix: "+225", provider }], providers);
    const base = { attemptId: "a", locale: "fr" as const, destination: "+2250712345678", subject: "subject", body: "school copy" };
    const invitationToken = "test-invitation-token-1234567890";
    const inviteUrl = `https://app.edayaplus.com/invite/guardian/${invitationToken}`;
    await new SmsOtpPhone(router).sendOtpPhone({ ...base, code: "123456", validityMinutes: 4 });
    await new SmsInvitationPhone(router).sendInvitationPhone({ ...base, invitationId: "i", invitationToken, inviteUrl, inviteeName: "Parent", schoolName: "School", actorKind: AccountInvitationKind.Guardian, expiresAt: "soon" });
    await new SmsBusinessPhone(router).sendBusinessPhone({ ...base, deliveryId: "n", eventKey: "attendance.recorded", variables: {} });
  }
  expect(messages).toHaveLength(6);
  expect(messages.slice(0, 3)).toEqual(messages.slice(3));
  expect(messages[0]).toContain("123456");
  expect(messages[1]).toContain("https://app.edayaplus.com/invite/guardian/test-invitation-token-1234567890");
});
